//! 新しい castlist の server（AI-36）。
//!
//! 定義（model/）から作った骨（crates/castlist-sdk/）に処理（handler）を入れ、守りの層（[`guard`]）を前に掛ける。
//! 手の道（Smithy の定義の外）の backup・logs と OTLP の受け口（[`hand`]）は、同じ Router に並べる。画面は持たない（2.0.0 で外した。
//! 画面は、API を通して lightboard が出す）。
//! 起こす binary（src/main.rs）は、 0.4.x の server と同じく記録の file（[`runlog`]）を DB の隣の `logs/` に残す。
mod body;
pub mod db;
mod errors;
mod event;
mod frame_next;
pub mod frame_settings;
mod generated;
mod get_graph;
mod get_timeline;
pub mod graph;
mod guard;
mod hand;
pub mod i18n;
mod lineage;
mod link;
mod list_events;
mod list_sessions;
mod list_settings;
mod list_usage;
mod list_work;
mod otlp;
mod register;
mod removed_query;
mod request_interval;
mod request_interval_frame;
mod resolve;
mod rows;
pub mod runlog;
pub mod search;
mod session;
mod session_settings;
mod setting;
mod token;
mod tool_use_frame;
mod usage;
mod usage_frame;
pub mod value_notes;
mod wait;
mod work;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::middleware;
use castlist_sdk::error::GetHealthError;
use castlist_sdk::output::GetHealthOutput;
use castlist_sdk::{Castlist, CastlistConfig};
use tower_http::trace::{DefaultMakeSpan, DefaultOnResponse, TraceLayer};
use tracing::Level;

use crate::db::Db;
use crate::generated::Generated;

/// 1 つの問い合わせにかけてよい長さ。過ぎれば 503 `Unavailable` で返す（0.4.x の server と同じ）。
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// 本文の上限（axum の既定と同じ 2 MiB）。超えれば 413 `PayloadTooLarge` で返す。
pub const BODY_LIMIT: usize = 2 * 1024 * 1024;

/// 守りの層の設定。
#[derive(Clone)]
pub struct Config {
    /// 1 つの問い合わせにかけてよい長さ（既定は [`REQUEST_TIMEOUT`]。試験は短くする）。
    pub timeout: Duration,
    /// 記録の置き場。あれば、残した記録を読む道 `GET /api/logs` が付く。
    pub runlog: Option<runlog::RunLog>,
    /// 使用量・出来事・仕事の frame に足す設定（用語集・値からの link・解説）。既定は、どれも無い。
    pub frame: frame_settings::FrameSettings,
    /// 使用量の表の列 `agent` に添える値の解説（裏の task が書く）。既定は空。
    pub notes: value_notes::ValueNotes,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            timeout: REQUEST_TIMEOUT,
            runlog: None,
            frame: frame_settings::FrameSettings::default(),
            notes: value_notes::ValueNotes::default(),
        }
    }
}

/// 動かす Router（記録を読む道 `GET /api/logs` は無い。試験と、記録の置き場が無い時）。
pub fn app(db: Arc<Db>) -> Router {
    app_with(db, Config::default())
}

/// 動かす Router。DB は、どの handler も同じ物を使う。
pub fn app_with(db: Arc<Db>, config: Config) -> Router {
    let generated = Castlist::builder(CastlistConfig::builder().build())
        .get_health(get_health)
        .register_session({
            let db = db.clone();
            move |input| register::register_session(db.clone(), input)
        })
        .get_session({
            let db = db.clone();
            move |input| session::get_session(db.clone(), input)
        })
        .list_sessions({
            let db = db.clone();
            move |input| list_sessions::list_sessions(db.clone(), input)
        })
        .get_session_lineage({
            let db = db.clone();
            move |input| lineage::get_session_lineage(db.clone(), input)
        })
        .list_session_settings({
            let db = db.clone();
            move |input| session_settings::list_session_settings(db.clone(), input)
        })
        .get_session_setting_at({
            let db = db.clone();
            move |input| session_settings::get_session_setting_at(db.clone(), input)
        })
        .resolve_sessions({
            let db = db.clone();
            move |input| resolve::resolve_sessions(db.clone(), input)
        })
        .list_settings({
            let db = db.clone();
            move |input| list_settings::list_settings(db.clone(), input)
        })
        .list_events({
            let db = db.clone();
            move |input| list_events::list_events(db.clone(), input)
        })
        .put_event({
            let db = db.clone();
            move |input| event::put_event(db.clone(), input)
        })
        .put_link({
            let db = db.clone();
            move |input| link::put_link(db.clone(), input)
        })
        .get_graph({
            let db = db.clone();
            move |input| get_graph::get_graph(db.clone(), input)
        })
        .get_timeline({
            let db = db.clone();
            move |input| get_timeline::get_timeline(db.clone(), input)
        })
        .put_setting({
            let db = db.clone();
            move |input| setting::put_setting(db.clone(), input)
        })
        .put_usage({
            let db = db.clone();
            move |input| usage::put_usage(db.clone(), input)
        })
        .list_usage({
            let db = db.clone();
            move |input| list_usage::list_usage(db.clone(), input)
        })
        .put_work({
            let db = db.clone();
            move |input| work::put_work(db.clone(), input)
        })
        .list_work({
            let db = db.clone();
            move |input| list_work::list_work(db.clone(), input)
        })
        .put_wait({
            let db = db.clone();
            move |input| wait::put_wait(db.clone(), input)
        })
        .put_request_interval({
            let db = db.clone();
            move |input| request_interval::put_request_interval(db.clone(), input)
        })
        .get_request_interval_frame({
            let db = db.clone();
            move |input| request_interval_frame::get_request_interval_frame(db.clone(), input)
        })
        .get_tool_use_frame({
            let db = db.clone();
            move |input| tool_use_frame::get_tool_use_frame(db.clone(), input)
        })
        .get_usage_frame({
            let db = db.clone();
            let settings = Arc::new(config.frame);
            let notes = config.notes;
            move |input| {
                usage_frame::get_usage_frame(db.clone(), settings.clone(), notes.clone(), input)
            }
        })
        .build()
        .expect("どの操作にも handler がある");
    hand::routes(db, config.runlog)
        .fallback_service(Generated::new(generated))
        // 5.0.0 で消した前の名の引数を、生成した層が読み飛ばす前に断る（src/removed_query.rs）。言語の層より内に置く。
        .layer(middleware::from_fn(removed_query::refuse))
        .layer(middleware::from_fn(guard::limit))
        .layer(middleware::from_fn_with_state(
            config.timeout,
            guard::timeout,
        ))
        .layer(middleware::from_fn(guard::guard))
        // 頼みの言語を決める（守りの層が断る文も、その言語で返す。src/i18n.rs）。
        .layer(middleware::from_fn(i18n::scope))
        // 問い合わせごとの 1 行（記録の file にだけ書く。src/runlog.rs の init）。guard が断った物も残る。 0.4.x の server と同じ。
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(DefaultMakeSpan::new().level(Level::INFO))
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
        // 一番外に置く。guard が断った答えにも付く。
        .layer(middleware::from_fn(guard::stamp))
}

/// 使い方の 1 行（起こす binary が、引数を付けて起こされた時に stderr に出す）。頼みが無いので、環境の言語で出す
/// （[`i18n::from_env`]）。
pub fn usage() -> String {
    let lang = i18n::from_env(|name| std::env::var(name).ok());
    i18n::text_in(lang, "usage", &[])
}

async fn get_health(
    _input: castlist_sdk::input::GetHealthInput,
) -> Result<GetHealthOutput, GetHealthError> {
    Ok(GetHealthOutput {
        status: "ok".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        now: aws_smithy_types::DateTime::from(std::time::SystemTime::now()),
    })
}

/// DB の字の時刻（RFC 3339）を、答えの時刻にする。読めなければ、その訳。
fn datetime(s: &str) -> Result<aws_smithy_types::DateTime, String> {
    time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
        .ok()
        .and_then(|t| aws_smithy_types::DateTime::from_nanos(t.unix_timestamp_nanos()).ok())
        .ok_or_else(|| format!("unreadable time in the DB: {s}"))
}

/// 問いの時刻を、DB に残す字（UTC・ミリ秒まで・24 字。ミリ秒より下は切る）にする。字の順で比べられる。
fn stored_time(name: &str, t: &aws_smithy_types::DateTime) -> Result<String, String> {
    time::OffsetDateTime::from_unix_timestamp_nanos(t.as_nanos())
        .ok()
        .filter(|t| (0..=9999).contains(&t.year()))
        .map(db::stamp)
        .ok_or_else(|| i18n::text_with("time-range", &[("name", &name)]))
}

/// true だけを受ける絞り（付けなければ絞らない）。false は、絞らないのか逆に絞るのかが読めないので断る（その訳）。
fn only_true(name: &str, value: Option<bool>) -> Result<bool, String> {
    match value {
        None => Ok(false),
        Some(true) => Ok(true),
        Some(false) => Err(i18n::text_with("only-true", &[("name", &name)])),
    }
}

/// 送り手の時刻を、time の時刻にする。扱えなければ、その訳。
fn sent_time(t: &aws_smithy_types::DateTime) -> Result<time::OffsetDateTime, String> {
    time::OffsetDateTime::from_unix_timestamp_nanos(t.as_nanos())
        .map_err(|_| i18n::text("sent-at-out-of-range"))
}
