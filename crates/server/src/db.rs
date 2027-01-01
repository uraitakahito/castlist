//! 接続・移行・SQL。SQL は動く時に組む形（`query`・`query_as`）で書く。
//!
//! - 書く接続は 1 本だけ。番号（n）を数える所と、同じ物かを見る所が 1 列に並ぶ。
//! - 読む接続は 4 本（軽い読み）と 2 本（重い読み）で、読むだけ。WAL なので、書いている間も待たずに読める。
//! - commit では disk に書き切らない（`synchronous=NORMAL`）。書き切るのは、別の接続（書き切る接続）と WAL の file の
//!   fsync で、[`SYNC_EVERY`] ごとにする（[`keep_synced`]）。並んだ書き手の待ちが disk の速さで積もらない（AI-69）。
//! - どの表も足すだけ。この file の SQL は insert と select だけで、`ci/check-sql.sh` が見張る。
//!   「最新」は seq だけで決め、送り手の時刻（sent_at）では決めない。
use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::json;
use sqlx::migrate::Migrator;
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteRow, SqliteSynchronous,
};
use sqlx::{FromRow, Sqlite, SqlitePool, Transaction};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::body;
use crate::i18n::{text, text_with};

/// 書く接続を待つ長さ。過ぎれば「混んでいる」で返す。
pub const WRITE_WAIT: Duration = Duration::from_secs(2);
/// 読む接続（軽い読み・重い読み）を待つ長さ。過ぎれば「混んでいる」で返す。問い合わせの時間切れ（5 秒）より短くし、
/// 混んでいる時は「混んでいる」の 503 が、時間切れの 503 より先に答える。
pub const READ_WAIT: Duration = Duration::from_secs(3);
/// 軽い読みの接続の本数。
pub const READS: u32 = 4;
/// 重い読み（図の点と線・タイムライン）だけが使う、読むだけの接続の本数。軽い読みの接続とは別にして、
/// 重い読みが引き当てなどの軽い読みの接続を取らないようにする。
pub const HEAVY_READS: u32 = 2;
/// 書いた物を disk に書き切る（WAL の file の fsync と checkpoint）間合い。commit は書き切らないので、VM・host が急に
/// 落ちた時に失いうるのは、この長さほどの記録（DB は壊れない。castlist の process だけが落ちた時は何も失わない）。
pub const SYNC_EVERY: Duration = Duration::from_secs(1);
/// 送り手の時刻と castlist の時計が、これより離れていれば clock_skew を立てる（ちょうどなら立てない）。
pub const SKEW: time::Duration = time::Duration::minutes(5);

// --- 引き当てと見る SQL（試験が LOOKUPS で、索引を使うかを見る） ---

/// 鍵の付随する id から、セッションを引く。
const RESOLVE: &str =
    "select a.id, a.name, a.kind from bindings b join sessions a on a.id = b.session_id
     where b.issuer = ?1 and b.type = ?2 and b.value = ?3 and b.is_key = 1";
/// セッションを動かす CLI の名。列 `cli` が空（0010 より前に作った行・登録で送られなかった行）なら、
/// 鍵の付随する id の種類（`claude.session`・`codex.session`）から引く（DB の行は書き替えない）。
/// `$session` は sessions の表の別名（一覧（search.rs）でも同じ決まりを使う）。
/// 初めの鍵は、通し番号のいちばん小さい鍵（`min` は索引 `bindings_session_type` の範囲を読むだけで、並べ替えない。
/// 行ごとに引く frame の問いが、仮の並べ替えの表を作らないため）。
macro_rules! cli_sql {
    ($session:literal) => {
        concat!(
            "coalesce(",
            $session,
            ".cli, (select case k.type when 'claude.session' then 'claude' when 'codex.session' then 'codex' end
             from bindings k where k.seq = (select min(j.seq) from bindings j where j.session_id = ",
            $session,
            ".id and j.is_key = 1)))"
        )
    };
}
pub(crate) use cli_sql;
const SESSION: &str = concat!(
    "select a.id, a.name, a.kind, a.issuer, a.sent_at, a.received_at, a.clock_skew, ",
    cli_sql!("a"),
    " as cli, a.external_key from sessions a where a.id = ?1"
);
const LABELS: &str = "select key, value from labels where session_id = ?1 order by key";
const BINDINGS: &str = "select issuer, type, value, is_key, sent_at, received_at from bindings
     where session_id = ?1 order by seq";
const CURRENT_BINDINGS: &str = "select issuer, type, value, is_key, sent_at, received_at
     from session_current_bindings where session_id = ?1 order by type";
const EVENTS: &str =
    "select id, session_id, type, detail, sent_at, received_at, clock_skew from events
     where session_id = ?1 order by seq";
const SETTINGS: &str = "select s.id, s.session_id, m.name as model, f.name as effort, s.source, s.sent_at, s.received_at, s.clock_skew
     from settings s join models m on m.id = s.model_id join efforts f on f.id = s.effort_id
     where s.session_id = ?1 order by s.seq";
/// model と effort の最新（seq で）。
const CURRENT_SETTINGS: &str = "select s.id, s.session_id, m.name as model, f.name as effort, s.source, s.sent_at, s.received_at, s.clock_skew
     from settings s join models m on m.id = s.model_id join efforts f on f.id = s.effort_id
     where s.session_id = ?1 order by s.seq desc limit 1";
const LINKS_IN: &str =
    "select id, type, from_session, to_session, sent_at, received_at, clock_skew from links
     where to_session = ?1 order by seq";
const LINKS_OUT: &str =
    "select id, type, from_session, to_session, sent_at, received_at, clock_skew from links
     where from_session = ?1 order by seq";
/// 今の停止を決めた出来事（最後の居る出来事より後の、初めの退場。停止中の後の退場は数えない）が、
/// 推しの幕引き（`closed` で `detail.inferred` が JSON の true）か。居るままなら 0。
/// `$session` はセッションの id の列の式（一覧（search.rs）と図でも同じ決まりを使う）。
macro_rules! inferred_sql {
    ($session:literal) => {
        concat!(
            "coalesce((select e.type = 'closed' and coalesce(json_type(e.detail, '$.inferred') = 'true', 0) from events e
             where e.session_id = ",
            $session,
            " and e.type in ('cleared', 'exited', 'closed')
               and e.seq > coalesce((select i.seq from events i where i.session_id = ",
            $session,
            " and i.type in ('entered', 'reentered', 'forked') order by i.seq desc limit 1), 0)
             order by e.seq limit 1), 0)"
        )
    };
}
pub(crate) use inferred_sql;
const STATE: &str = concat!(
    "select presence, present, ",
    inferred_sql!("session_state.session_id"),
    " as inferred, entered_at, exited_at from session_state where session_id = ?1"
);

/// 送り手の id で、足した行を引く（答えの形）と、その本文の写しを引く。
const EVENT: &str = "select id, session_id, type, detail, sent_at, received_at, clock_skew from events where id = ?1";
const EVENT_HASH: &str = "select body_hash from events where id = ?1";
const LINK: &str = "select id, type, from_session, to_session, sent_at, received_at, clock_skew from links where id = ?1";
const LINK_HASH: &str = "select body_hash from links where id = ?1";
const SETTING: &str = "select s.id, s.session_id, m.name as model, f.name as effort, s.source, s.sent_at, s.received_at, s.clock_skew
     from settings s join models m on m.id = s.model_id join efforts f on f.id = s.effort_id
     where s.id = ?1";
const SETTING_HASH: &str = "select body_hash from settings where id = ?1";
/// そのセッションの最新（seq で）の model と effort の番号。
const LATEST_SETTING: &str =
    "select model_id, effort_id from settings where session_id = ?1 order by seq desc limit 1";

/// トークンの使用量の行（model は名に直し、受けた順も）。`$tail` は where から後ろ。読む口（search.rs）でも同じ列を使う。
macro_rules! usage_sql {
    ($tail:literal) => {
        concat!(
            "select u.seq, u.id, u.session_id, m.name as model, u.agent, u.speed, u.service_tier, u.from_at, u.to_at, u.api_request_count,
                    u.input_tokens, u.output_tokens, u.cache_read_tokens, u.cache_write_5m_tokens, u.cache_write_1h_tokens,
                    u.web_search_requests, u.web_fetch_requests, u.cost_micro_usd,
                    u.input_cost_micro_usd, u.output_cost_micro_usd, u.cache_read_cost_micro_usd,
                    u.cache_write_5m_cost_micro_usd, u.cache_write_1h_cost_micro_usd,
                    u.peak_total_input_tokens, u.buckets, u.sent_at, u.received_at, u.clock_skew, e.name as effort,
                    u.long_request_count, u.long_extra_cost_micro_usd, u.long_threshold_tokens
             from usage u join models m on m.id = u.model_id left join efforts e on e.id = u.effort_id",
            $tail
        )
    };
}
pub(crate) use usage_sql;
const USAGE: &str = usage_sql!(" where u.id = ?1");
const USAGE_HASH: &str = "select body_hash from usage where id = ?1";

/// 仕事の出来事の行（受けた順も）。`$tail` は where から後ろ。読む口（search.rs）でも同じ列を使う。
macro_rules! work_sql {
    ($tail:literal) => {
        concat!(
            "select w.seq, w.id, w.session_id, w.issuer, w.kind, w.occurred_at, w.key, w.verdict, w.round, w.light,
                    w.target, w.target_kind, w.incident_type, w.tags, w.sent_at, w.received_at, w.clock_skew
             from work w",
            $tail
        )
    };
}
pub(crate) use work_sql;
const WORK: &str = work_sql!(" where w.id = ?1");
const WORK_HASH: &str = "select body_hash from work where id = ?1";

/// 待ちの行（受けた順も。t-5f7p）。
const WAIT: &str = "select seq, id, session_id, issuer, n, kind, text, hand, changed_at, sent_at, received_at, clock_skew
     from waits where id = ?1";
const WAIT_HASH: &str = "select body_hash from waits where id = ?1";

/// リクエストの間隔と cache の行（受けた順も）。
const REQUEST_INTERVAL: &str = "select seq, id, session_id, issuer, at, model, agent, interval_ms, context_tokens, cache_read_tokens,
            cache_write_5m_tokens, cache_write_1h_tokens, result, after_compaction, write_cost_micro_usd,
            sent_at, received_at, clock_skew
     from request_intervals where id = ?1";
const REQUEST_INTERVAL_HASH: &str = "select body_hash from request_intervals where id = ?1";
/// GetRequestIntervalFrame のページ: リクエストの時刻の窓（`from <= at < to`）のリクエストの間隔と cache の行（セッションの名も）を、
/// 時刻と通し番号の順に。`?3`・`?4` は前のページの最後の行（初めのページは空の字と 0）、`?5` は行の数の上限。時刻の索引
/// （`(at, rowid)` の順。`seq` は rowid）の順に読むので、並べ直さない（計画は試験が見る）。
pub(crate) const REQUEST_INTERVAL_WINDOW: &str = "select g.seq, g.at, g.session_id, a.name as session_name, g.model, g.agent, g.interval_ms,
            g.context_tokens, g.cache_write_5m_tokens, g.cache_write_1h_tokens, g.result, g.after_compaction,
            g.write_cost_micro_usd
     from request_intervals g join sessions a on a.id = g.session_id
     where g.at >= ?1 and g.at < ?2 and (g.at, g.seq) > (?3, ?4) order by g.at, g.seq limit ?5";
/// GetRequestIntervalFrame の列: 窓に行の在るセッションのラベルの鍵（重なりを除いて鍵の順にするのは呼ぶ側。SQL で並べ直さない）。
/// どのページも、窓の全部から列を決める。
pub(crate) const REQUEST_INTERVAL_LABEL_KEYS: &str = "select l.key from labels l
     where l.session_id in (select g.session_id from request_intervals g where g.at >= ?1 and g.at < ?2)";
/// 出来事の時刻の窓（`from <= at < to`）の道具の呼びとリクエストを、「セッション × 1 時間」に束ねて、時とセッションの id の順に（frame）。
/// セッションは、会話の id を結び付き `claude.session` の鍵で初めに持ったセッション（出し手は問わない）。当たらない出来事は
/// session_id が null の行に束ねる（frame は捨て、`events` の数を注に出す）。先に「会話 × 1 時間」に束ねてからセッションを引く
/// （引く回数を、出来事の数でなく、会話と時間の組の数にする。hour_session_owner（SQL の名）は materialized で 1 度だけ作り、副問い合わせを 1 組 1 回にする）。
/// 行の時刻は、その時の始めと窓の始め（`?1`。同じ 24 字の形なので字で比べられる）の遅い方（行の時刻が窓に入る。heptascope の
/// 受け渡しの決まり。t-yuxs）。窓の始めが時の途中なら、初めの時の行だけが窓の始めの時刻になる。
pub(crate) const TOOL_USE_WINDOW: &str = "with hour_session as (
       select max(substr(t.at, 1, 13) || ':00:00.000Z', ?1) as hour, t.claude_session_id,
              count(*) filter (where t.kind = 'request' and t.query_source in ('main', 'subagent')) as requests,
              count(*) filter (where t.kind = 'request' and t.query_source not in ('main', 'subagent')) as other_requests,
              count(*) filter (where t.kind = 'tool') as tool_calls,
              count(*) filter (where t.kind = 'tool' and t.from_code = 1) as calls_from_code,
              count(*) filter (where t.kind = 'tool' and t.tool = 'REPL') as repl_runs,
              count(*) filter (where t.kind = 'tool' and t.success = 0) as failed_calls,
              coalesce(sum(t.result_bytes) filter (where t.kind = 'tool'), 0) as result_bytes,
              count(*) as events
       from tool_events t where t.at >= ?1 and t.at < ?2
       group by hour, t.claude_session_id),
     hour_session_owner as materialized (
       select hour_session.*,
              (select b.session_id from bindings b
               where b.type = 'claude.session' and b.value = hour_session.claude_session_id and b.is_key = 1
               order by b.seq limit 1) as session_id
       from hour_session)
     select hour, hour_session_owner.session_id, a.name as session_name,
            sum(requests) as requests, sum(other_requests) as other_requests, sum(tool_calls) as tool_calls,
            sum(calls_from_code) as calls_from_code, sum(repl_runs) as repl_runs, sum(failed_calls) as failed_calls,
            sum(result_bytes) as result_bytes, sum(events) as events
     from hour_session_owner left join sessions a on a.id = hour_session_owner.session_id
     group by hour, hour_session_owner.session_id
     order by hour, hour_session_owner.session_id";

/// GetUsageFrame のページ（使用量）。窓は終わりの時刻で、額の内訳のある行だけ。行は時刻と通し番号の順で、
/// `?3`・`?4` は前のページの最後の行（初めのページは空の字と 0）。時刻の索引の順に読むので、並べ直さない（計画は試験が見る）。
/// CLI は [`cli_sql!`]（列が空なら鍵の付随する id の種類から引く）、effort は区間の effort（6.1.0 より前に受けた行は無い）。
pub(crate) const USAGE_FRAME_USAGE: &str = concat!(
    "select u.seq, u.to_at, u.session_id, a.name as session_name, m.name as model, u.agent, ",
    cli_sql!("a"),
    " as cli, e.name as effort,
            u.api_request_count, u.input_tokens, u.output_tokens, u.cache_read_tokens,
            u.cache_write_5m_tokens, u.cache_write_1h_tokens, u.cost_micro_usd,
            u.input_cost_micro_usd, u.output_cost_micro_usd, u.cache_read_cost_micro_usd,
            u.cache_write_5m_cost_micro_usd, u.cache_write_1h_cost_micro_usd, u.peak_total_input_tokens
     from usage u
     join sessions a on a.id = u.session_id
     join models m on m.id = u.model_id
     left join efforts e on e.id = u.effort_id
     where u.to_at >= ?1 and u.to_at < ?2 and (u.to_at, u.seq) > (?3, ?4)
       and u.input_cost_micro_usd is not null
     order by u.to_at, u.seq limit ?5"
);
/// GetUsageFrame の、表の全部の agent type のうち `<種類>:<名>` の形の物（解説を `:` の前の種類からも引くため。額の内訳のある行だけ）。
/// 窓で絞らない: 列の記述が窓で替わらないようにする（手がかり `appendOnly` の決まり。t-yuxs）。表を端から読むので、
/// 読むのは process の初めの 1 度だけ（[`Db::named_agents`]）。
pub(crate) const USAGE_FRAME_NAMED_AGENTS: &str = "select distinct u.agent from usage u
     where u.agent like '%:%' and u.input_cost_micro_usd is not null";
/// GetUsageFrame のページ（出来事）。窓は受けた時刻。
pub(crate) const USAGE_FRAME_EVENTS: &str =
    "select e.seq, e.received_at, e.session_id, a.name as session_name, e.type
     from events e
     join sessions a on a.id = e.session_id
     where e.received_at >= ?1 and e.received_at < ?2 and (e.received_at, e.seq) > (?3, ?4)
     order by e.received_at, e.seq limit ?5";
/// GetUsageFrame のページ（仕事）。窓は起きた時刻。
pub(crate) const USAGE_FRAME_WORK: &str =
    "select w.seq, w.occurred_at, w.session_id, a.name as session_name, w.key, w.kind, w.verdict,
            w.round, w.target_kind
     from work w
     join sessions a on a.id = w.session_id
     where w.occurred_at >= ?1 and w.occurred_at < ?2 and (w.occurred_at, w.seq) > (?3, ?4)
     order by w.occurred_at, w.seq limit ?5";

/// 引き当てと見る SQL（名と SQL）。試験が `explain query plan` で、大きな表を端から読まないかを見る。
pub const LOOKUPS: &[(&str, &str)] = &[
    ("resolve", RESOLVE),
    ("session", SESSION),
    ("labels", LABELS),
    ("bindings", BINDINGS),
    ("current_bindings", CURRENT_BINDINGS),
    ("events", EVENTS),
    ("settings", SETTINGS),
    ("current_settings", CURRENT_SETTINGS),
    ("links_in", LINKS_IN),
    ("links_out", LINKS_OUT),
    ("state", STATE),
    ("event", EVENT),
    ("event_hash", EVENT_HASH),
    ("link", LINK),
    ("link_hash", LINK_HASH),
    ("setting", SETTING),
    ("setting_hash", SETTING_HASH),
    ("latest_setting", LATEST_SETTING),
    ("usage", USAGE),
    ("usage_hash", USAGE_HASH),
    ("work", WORK),
    ("work_hash", WORK_HASH),
    ("wait", WAIT),
    ("wait_hash", WAIT_HASH),
    ("request_interval", REQUEST_INTERVAL),
    ("request_interval_hash", REQUEST_INTERVAL_HASH),
    ("request_interval_window", REQUEST_INTERVAL_WINDOW),
    ("request_interval_label_keys", REQUEST_INTERVAL_LABEL_KEYS),
    ("tool_use_window", TOOL_USE_WINDOW),
    ("usage_frame_usage", USAGE_FRAME_USAGE),
    ("usage_frame_events", USAGE_FRAME_EVENTS),
    ("usage_frame_work", USAGE_FRAME_WORK),
];

/// どの表の最新の received_at より前にならないよう、表ごとの最新（seq の大きい方）を見る。
const CLOCK: &str = "select max(t) from (
       select (select received_at from sessions order by seq desc limit 1) as t
       union all select (select received_at from labels order by seq desc limit 1)
       union all select (select received_at from bindings order by seq desc limit 1)
       union all select (select received_at from links order by seq desc limit 1)
       union all select (select received_at from events order by seq desc limit 1)
       union all select (select received_at from settings order by seq desc limit 1)
       union all select (select received_at from usage order by seq desc limit 1)
       union all select (select received_at from work order by seq desc limit 1)
       union all select (select received_at from request_intervals order by seq desc limit 1)
       union all select (select received_at from tool_events order by seq desc limit 1)
       union all select (select received_at from waits order by seq desc limit 1))";

pub struct Db {
    /// DB の file（バックアップの一時の file を、この隣に作る）。
    path: PathBuf,
    /// WAL の file（symlink を辿った DB の file の隣。SQLite も辿った先の隣に置く）。[`Db::sync`] が fsync する。
    wal: PathBuf,
    read: SqlitePool,
    /// 重い読みだけが使う、読むだけの接続（[`HEAVY_READS`] 本）。
    heavy: SqlitePool,
    write: SqlitePool,
    /// 書き切る接続（1 本・書ける）。[`Db::sync`] だけが使い、書く接続の列に並ばない。
    sync: SqlitePool,
    /// 使用量の表の `<種類>:<名>` の agent の集まり（[`Db::named_agents`]）。
    named_agents: Mutex<NamedAgents>,
}

/// 使用量の表の `<種類>:<名>` の agent の集まり。`all` は、初めに表を端から読むまで無い。読む間に足された物は `pending` に貯め、
/// 読み終えた時に合わせる（読み始めより前に commit した行は読んだ中に、後の行は `pending` か `all` に在る）。
#[derive(Default)]
struct NamedAgents {
    all: Option<BTreeSet<String>>,
    pending: BTreeSet<String>,
}

/// 付随する id 1 つ。
#[derive(Clone, Debug)]
pub struct Ref {
    pub kind: String,
    pub value: String,
}

impl Ref {
    /// 参照の字（`種類:値`）を、初めの `:` で分ける（種類は `:` を持たない。形は定義が見てある）。
    pub fn parse(s: &str) -> Self {
        let (kind, value) = s.split_once(':').unwrap_or_default();
        Ref {
            kind: kind.to_owned(),
            value: value.to_owned(),
        }
    }
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind, self.value)
    }
}

/// 登録の中身（形は定義が見てある）。
pub struct NewSession<'a> {
    pub issuer: &'a str,
    pub kind: &'a str,
    pub prefix: &'a str,
    pub labels: &'a [(String, String)],
    /// 初めの物が鍵。
    pub bindings: &'a [Ref],
    pub sent_at: OffsetDateTime,
    /// 頼んだ model と effort。
    pub settings: Option<(&'a str, &'a str)>,
    /// セッションを動かす CLI の名。新しく作った時だけ書く。
    pub cli: Option<&'a str>,
    /// 外へ書く課題の名（Jira・GitHub の Key）。新しく作った時だけ書く。
    pub external_key: Option<&'a str>,
}

/// 出来事の中身（形は定義が見てある）。
pub struct NewEvent<'a> {
    pub issuer: &'a str,
    pub by: &'a Ref,
    pub kind: &'a str,
    /// JSON の物。
    pub detail: &'a serde_json::Value,
    pub sent_at: OffsetDateTime,
}

/// 線の中身（形は定義が見てある）。
pub struct NewLink<'a> {
    pub issuer: &'a str,
    pub kind: &'a str,
    pub from: &'a Ref,
    pub to: &'a Ref,
    pub sent_at: OffsetDateTime,
}

/// model と effort の中身（形は定義が見てある）。
pub struct NewSetting<'a> {
    pub issuer: &'a str,
    pub by: &'a Ref,
    pub model: &'a str,
    pub effort: &'a str,
    pub source: &'a str,
    pub sent_at: OffsetDateTime,
}

/// total input tokens の段 1 つの、API リクエストの数と額。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bucket {
    pub bucket: i64,
    pub api_request_count: i64,
    pub cost_micro_usd: i64,
}

/// 額の内訳（100 万分の 1 ドル）。和は行の額と合う（handler が見てある）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CostParts {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write_5m: i64,
    pub cache_write_1h: i64,
}

/// 長い入力の割増（送り手が値段の表で数えた物。組と上限は handler が見てある）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LongInput {
    /// 割増の値段で数えた API リクエストの数。
    pub request_count: i64,
    /// 割増で余分になった額（100 万分の 1 ドル）。
    pub extra_cost_micro_usd: i64,
    /// その model の境。境の無い model なら無い。
    pub threshold_tokens: Option<i64>,
}

/// トークンの使用量の中身（形は定義が、区間と段と額の内訳の決まりは handler が見てある）。
pub struct NewUsage<'a> {
    pub issuer: &'a str,
    pub by: &'a Ref,
    pub model: &'a str,
    /// subagent の agent type。main の API リクエストなら無い。
    pub agent: Option<&'a str>,
    /// その区間の API リクエストの effort。送り手が送らなければ無い。
    pub effort: Option<&'a str>,
    pub speed: &'a str,
    pub service_tier: &'a str,
    /// 区間の始めと終わり（DB に残す字。UTC・ミリ秒まで・24 字）。
    pub from_at: &'a str,
    pub to_at: &'a str,
    pub api_request_count: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_5m_tokens: i64,
    pub cache_write_1h_tokens: i64,
    pub web_search_requests: i64,
    pub web_fetch_requests: i64,
    pub cost_micro_usd: i64,
    /// 額の内訳。送り手が送らなければ無い。
    pub cost_parts: Option<CostParts>,
    pub peak_total_input_tokens: i64,
    /// bucket の順。
    pub buckets: &'a [Bucket],
    pub sent_at: OffsetDateTime,
    /// 長い入力の割増。送り手が送らなければ無い。
    pub long: Option<LongInput>,
}

/// 仕事の出来事の中身（形は定義が、種類ごとの欄の決まりは handler が見てある）。
pub struct NewWork<'a> {
    pub issuer: &'a str,
    pub by: &'a Ref,
    pub kind: &'a str,
    /// 起きた時刻（DB に残す字。UTC・ミリ秒まで・24 字）。
    pub occurred_at: &'a str,
    pub key: &'a str,
    /// 種類ごとの欄。送られなければ無い。
    pub verdict: Option<&'a str>,
    pub round: Option<i32>,
    pub light: Option<bool>,
    pub target: Option<&'a str>,
    pub target_kind: Option<&'a str>,
    pub incident_type: Option<&'a str>,
    /// 送られた並び。
    pub tags: Option<&'a [String]>,
    pub sent_at: OffsetDateTime,
}

/// 待ちの中身（形は定義が見てある。t-5f7p）。
pub struct NewWait<'a> {
    pub issuer: &'a str,
    pub by: &'a Ref,
    /// セッションごとの通し番号（1 から）。
    pub n: i32,
    pub kind: &'a str,
    /// 種類だけの時は無い。
    pub text: Option<&'a str>,
    pub hand: bool,
    /// 替えた時刻（DB に残す字。UTC・ミリ秒まで・24 字）。
    pub changed_at: &'a str,
    pub sent_at: OffsetDateTime,
}

/// リクエストの間隔と cache の行の中身（形は定義が見てある）。
pub struct NewRequestInterval<'a> {
    pub issuer: &'a str,
    pub by: &'a Ref,
    /// リクエストの時刻（DB に残す字。UTC・ミリ秒まで・24 字）。
    pub at: &'a str,
    pub model: &'a str,
    /// subagent の種類の名。本会話なら無い。
    pub agent: Option<&'a str>,
    pub interval_ms: i64,
    pub context_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_5m_tokens: i64,
    pub cache_write_1h_tokens: i64,
    /// `hit` か `miss`。
    pub result: &'a str,
    pub after_compaction: bool,
    pub write_cost_micro_usd: i64,
    pub sent_at: OffsetDateTime,
}

/// 道具の呼びかリクエストの出来事 1 つ（受け口 `POST /v1/logs` が、許した属性を決まった形に直した物）。
/// `kind` が `tool` なら tool・from_code・success が在り、`request` なら model・query_source が在る（表の check も見る）。
#[derive(Debug, Clone, PartialEq)]
pub struct NewToolEvent {
    /// Claude Code の session id（セッションの id ではない）。
    pub claude_session_id: String,
    pub event_seq: i64,
    /// 出来事の時刻（DB に残す字。UTC・ミリ秒まで・24 字）。
    pub at: String,
    /// `tool` か `request`。
    pub kind: &'static str,
    pub tool: Option<String>,
    pub from_code: Option<bool>,
    pub success: Option<bool>,
    pub duration_ms: Option<i64>,
    pub input_bytes: Option<i64>,
    pub result_bytes: Option<i64>,
    pub model: Option<String>,
    pub query_source: Option<&'static str>,
    pub effort: Option<&'static str>,
    pub speed: Option<&'static str>,
}

/// 送り手の id で足した結果。
#[derive(Debug)]
pub enum Put<T> {
    /// 新しく足した。
    Created(T),
    /// 同じ物が既にあった（足していない）。
    Same(T),
}

/// セッションを指す時の短い形。
#[derive(Clone, Debug, FromRow, PartialEq, Eq)]
pub struct SessionRef {
    pub id: String,
    pub name: String,
    pub kind: String,
}

/// セッションの行。
#[derive(Clone, Debug, FromRow)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub issuer: String,
    pub sent_at: String,
    pub received_at: String,
    pub clock_skew: bool,
    /// セッションを動かす CLI の名（cli_sql! の補いの後も分からなければ無い）。図（graph.rs）の点は読まない。
    #[sqlx(default)]
    pub cli: Option<String>,
    /// 外へ書く課題の名（登録で送られなかった行は無い）。図（graph.rs）の点は読まない。
    #[sqlx(default)]
    pub external_key: Option<String>,
}

/// 付随する id の行。
#[derive(Clone, Debug, FromRow)]
pub struct Binding {
    pub issuer: String,
    #[sqlx(rename = "type")]
    pub kind: String,
    pub value: String,
    pub is_key: bool,
    pub sent_at: String,
    pub received_at: String,
}

/// 出来事の行。detail は JSON の物の字。
#[derive(Clone, Debug, FromRow)]
pub struct Event {
    pub id: String,
    pub session_id: String,
    #[sqlx(rename = "type")]
    pub kind: String,
    pub detail: String,
    pub sent_at: String,
    pub received_at: String,
    pub clock_skew: bool,
}

/// model と effort の行（名に直した物）。id は送り手の物で、登録の時に頼んだ物には無い。
#[derive(Clone, Debug, FromRow)]
pub struct Setting {
    pub id: Option<String>,
    pub session_id: String,
    pub model: String,
    pub effort: String,
    pub source: String,
    pub sent_at: String,
    pub received_at: String,
    pub clock_skew: bool,
}

/// トークンの使用量の行（model は名に直した物）。buckets は JSON の配列の字。
#[derive(Clone, Debug, FromRow)]
pub struct Usage {
    pub seq: i64,
    pub id: String,
    pub session_id: String,
    pub model: String,
    pub agent: Option<String>,
    pub speed: String,
    pub service_tier: String,
    pub from_at: String,
    pub to_at: String,
    pub api_request_count: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_5m_tokens: i64,
    pub cache_write_1h_tokens: i64,
    pub web_search_requests: i64,
    pub web_fetch_requests: i64,
    pub cost_micro_usd: i64,
    /// 額の内訳（5 つみな在るか、みな無い）。
    pub input_cost_micro_usd: Option<i64>,
    pub output_cost_micro_usd: Option<i64>,
    pub cache_read_cost_micro_usd: Option<i64>,
    pub cache_write_5m_cost_micro_usd: Option<i64>,
    pub cache_write_1h_cost_micro_usd: Option<i64>,
    pub peak_total_input_tokens: i64,
    pub buckets: String,
    pub sent_at: String,
    pub received_at: String,
    pub clock_skew: bool,
    /// その区間の effort。送り手が送らなかった行（0010 より前の行も）は無い。
    pub effort: Option<String>,
    /// 長い入力の割増の数・余分の額・境。送り手が送らなかった行（0012 より前の行も）は無い。
    pub long_request_count: Option<i64>,
    pub long_extra_cost_micro_usd: Option<i64>,
    pub long_threshold_tokens: Option<i64>,
}

/// 仕事の出来事の行。tags は JSON の配列の字。
#[derive(Clone, Debug, FromRow)]
pub struct Work {
    pub seq: i64,
    pub id: String,
    pub session_id: String,
    pub issuer: String,
    pub kind: String,
    pub occurred_at: String,
    pub key: String,
    pub verdict: Option<String>,
    pub round: Option<i64>,
    pub light: Option<bool>,
    pub target: Option<String>,
    pub target_kind: Option<String>,
    pub incident_type: Option<String>,
    pub tags: Option<String>,
    pub sent_at: String,
    pub received_at: String,
    pub clock_skew: bool,
}

/// 待ちの行。
#[derive(Clone, Debug, FromRow)]
pub struct Wait {
    pub seq: i64,
    pub id: String,
    pub session_id: String,
    pub issuer: String,
    pub n: i64,
    pub kind: String,
    pub text: Option<String>,
    pub hand: bool,
    pub changed_at: String,
    pub sent_at: String,
    pub received_at: String,
    pub clock_skew: bool,
}

/// リクエストの間隔と cache の行。
#[derive(Clone, Debug, FromRow)]
pub struct RequestInterval {
    pub seq: i64,
    pub id: String,
    pub session_id: String,
    pub issuer: String,
    pub at: String,
    pub model: String,
    pub agent: Option<String>,
    pub interval_ms: i64,
    pub context_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_5m_tokens: i64,
    pub cache_write_1h_tokens: i64,
    pub result: String,
    pub after_compaction: bool,
    pub write_cost_micro_usd: i64,
    pub sent_at: String,
    pub received_at: String,
    pub clock_skew: bool,
}

/// 線の行。
#[derive(Clone, Debug, FromRow)]
pub struct Link {
    pub id: String,
    #[sqlx(rename = "type")]
    pub kind: String,
    pub from_session: String,
    pub to_session: String,
    pub sent_at: String,
    pub received_at: String,
    pub clock_skew: bool,
}

/// 今の状態（view の session_state と、推しの停止か）。
#[derive(Clone, Debug, Default, FromRow)]
pub struct State {
    pub presence: Option<String>,
    pub present: bool,
    pub inferred: bool,
    pub entered_at: Option<String>,
    pub exited_at: Option<String>,
}

/// 1 つのセッションの全部。
#[derive(Clone, Debug)]
pub struct SessionDetail {
    pub session: Session,
    /// 鍵の順。
    pub labels: Vec<(String, String)>,
    pub bindings: Vec<Binding>,
    pub current_bindings: Vec<Binding>,
    pub events: Vec<Event>,
    pub settings: Vec<Setting>,
    pub current_settings: Option<Setting>,
    pub links_in: Vec<Link>,
    pub links_out: Vec<Link>,
    pub state: State,
}

/// 書けない訳。
#[derive(Debug)]
pub enum WriteError {
    /// 書く接続が空かない（混んでいる）。
    Busy,
    /// 定義の形では言えない、中身の誤り（指すセッションが無いなど）。
    Invalid(String),
    /// 同じ id で違う中身・2 度目の起こされるなど。
    Conflict(String),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for WriteError {
    fn from(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::PoolTimedOut => WriteError::Busy,
            e => WriteError::Db(e),
        }
    }
}

/// DB を開けない訳。
#[derive(Debug)]
pub enum OpenError {
    Db(sqlx::Error),
    Migrate(sqlx::migrate::MigrateError),
    /// 外のキーの崩れた行がある（表と rowid と、指す先の表）。
    ForeignKey(Vec<String>),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // この server の最も新しいバージョンより後の移行を当ててある DB は、後のバージョン（移行を足したバージョン）が書いた DB（後のバージョンから戻した時など）。
            // sqlx は、当てる前に当ててある移行を見て断るので、移行は 1 つも当てていない。
            OpenError::Migrate(sqlx::migrate::MigrateError::VersionMissing(v)) if *v > newest() => {
                write!(
                    f,
                    "この server より新しいバージョンの DB（この server の migrations に無い移行 {v} を当ててある）。\
                     開かずに止める。書いたバージョンの image で起こす"
                )
            }
            OpenError::Db(e) => write!(f, "DB を開けない: {e}"),
            OpenError::Migrate(e) => write!(f, "DB の移行に落ちた: {e}"),
            OpenError::ForeignKey(rows) => write!(
                f,
                "外のキーの崩れた行があるので開かない: {}",
                rows.join("・")
            ),
        }
    }
}

impl std::error::Error for OpenError {}

// --- 時刻 ---

/// castlist の時計の字（UTC・ミリ秒まで・いつも 24 字なので、字の順が時刻の順になる）。
pub fn stamp(t: OffsetDateTime) -> String {
    let t = t.to_offset(time::UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.year().clamp(0, 9999),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.millisecond()
    )
}

/// 今の castlist の時刻。
pub fn now() -> String {
    stamp(OffsetDateTime::now_utc())
}

/// 書く transaction の中で、受けた時刻を決める: 今と、どの表の最新の received_at の、遅い方。
async fn received_at(tx: &mut Transaction<'_, Sqlite>) -> Result<String, sqlx::Error> {
    let latest: Option<String> = sqlx::query_scalar(CLOCK).fetch_one(&mut **tx).await?;
    let now = now();
    Ok(match latest {
        Some(latest) if latest > now => latest,
        _ => now,
    })
}

/// 送り手の時刻が、受けた時刻から 5 分より離れているか。
fn skewed(sent: OffsetDateTime, received: &str) -> bool {
    OffsetDateTime::parse(received, &Rfc3339).is_ok_and(|r| (r - sent).abs() > SKEW)
}

/// 起きた時刻（DB に残す字）が、受けた時刻から 5 分より後か（ちょうどなら後でない）。
pub(crate) fn ahead(occurred: &str, received: &str) -> bool {
    OffsetDateTime::parse(received, &Rfc3339).is_ok_and(|r| occurred > stamp(r + SKEW).as_str())
}

/// 送り手の時刻の字（RFC 3339・UTC。秒の下は要る桁だけ）。年が 4 桁に収まらなければ読めない時刻。
fn sent_text(t: OffsetDateTime) -> Result<String, WriteError> {
    t.to_offset(time::UtcOffset::UTC)
        .format(&Rfc3339)
        .map_err(|_| WriteError::Invalid(text_with("time-range", &[("name", &"sentAt")])))
}

// --- 開く ---

/// この server の移行（crates/server/migrations/）。
static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// この server の移行の、最も新しいバージョン。
fn newest() -> i64 {
    MIGRATOR.iter().map(|m| m.version).max().unwrap_or(0)
}

impl Db {
    /// 開き、移行し、外のキーの崩れが無いかを見る。崩れがあれば開かない。
    /// 後のバージョンが書いた DB（この server に無い移行を当ててある）は、移行を当てずに断る。
    pub async fn open(path: &Path) -> Result<Self, OpenError> {
        // どの接続にも: 外のキーを効かせ、置き換え（REPLACE）が行を消す時も trigger を動かす。
        // 一時の物は memory に置く（動かす image には /tmp が無い）。
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5))
            .pragma("recursive_triggers", "ON")
            .pragma("temp_store", "MEMORY")
            // commit ごとに disk へ書き切ると、書く接続（1 本）に並んだ書き手の待ちが「書き切る長さ × 並んだ数」になり、
            // disk が遅い時に 2 秒（WRITE_WAIT）を越えて 503 になった（AI-69。CI の 50 同時の試験）。
            // NORMAL でも WAL は壊れない。書き切るのは keep_synced が SYNC_EVERY ごとにする。
            .synchronous(SqliteSynchronous::Normal);
        let write = SqlitePoolOptions::new()
            .max_connections(1)
            .acquire_timeout(WRITE_WAIT)
            .connect_with(options.clone())
            .await
            .map_err(OpenError::Db)?;
        MIGRATOR.run(&write).await.map_err(OpenError::Migrate)?;
        let broken: Vec<(String, Option<i64>, String)> =
            sqlx::query_as("select \"table\", rowid, parent from pragma_foreign_key_check")
                .fetch_all(&write)
                .await
                .map_err(OpenError::Db)?;
        if !broken.is_empty() {
            write.close().await;
            return Err(OpenError::ForeignKey(
                broken
                    .into_iter()
                    .map(|(table, rowid, parent)| {
                        let rowid = rowid.map_or("-".to_owned(), |r| r.to_string());
                        format!("{table} の rowid {rowid}（{parent} を指す）")
                    })
                    .collect(),
            ));
        }
        let sync = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options.clone())
            .await
            .map_err(OpenError::Db)?;
        // DB の file は、上の接続が作ってある。
        let mut wal = tokio::fs::canonicalize(path)
            .await
            .map_err(|e| OpenError::Db(sqlx::Error::Io(e)))?
            .into_os_string();
        wal.push("-wal");
        let heavy = SqlitePoolOptions::new()
            .max_connections(HEAVY_READS)
            .acquire_timeout(READ_WAIT)
            .connect_with(options.clone().read_only(true))
            .await
            .map_err(OpenError::Db)?;
        let read = SqlitePoolOptions::new()
            .max_connections(READS)
            .acquire_timeout(READ_WAIT)
            .connect_with(options.read_only(true))
            .await
            .map_err(OpenError::Db)?;
        Ok(Self {
            path: path.to_owned(),
            wal: PathBuf::from(wal),
            read,
            heavy,
            write,
            sync,
            named_agents: Mutex::default(),
        })
    }

    /// 使用量の表の、額の内訳のある行の `<種類>:<名>` の形の agent（名の順）。表を端から読むのは初めの 1 度だけで、後は
    /// [`Db::put_usage`] が足した行の agent を足す（頼みのたびに表を読まない。行は消えないので、集まりは減らない。t-yuxs）。
    pub(crate) async fn named_agents(&self) -> Result<Vec<String>, sqlx::Error> {
        let known = |n: &NamedAgents| n.all.as_ref().map(|all| all.iter().cloned().collect());
        if let Some(all) = known(&self.named_agents.lock().expect("named_agents")) {
            return Ok(all);
        }
        let found: Vec<String> = sqlx::query_scalar(USAGE_FRAME_NAMED_AGENTS)
            .fetch_all(&self.heavy)
            .await?;
        let mut named = self.named_agents.lock().expect("named_agents");
        if named.all.is_none() {
            let mut all: BTreeSet<String> = found.into_iter().collect();
            all.append(&mut named.pending);
            named.all = Some(all);
        }
        Ok(known(&named).unwrap_or_default())
    }

    /// 軽い読みの接続（[`READS`] 本・読むだけ）。
    pub fn read(&self) -> &SqlitePool {
        &self.read
    }

    /// 重い読みだけが使う接続（[`HEAVY_READS`] 本・読むだけ）。
    pub fn heavy(&self) -> &SqlitePool {
        &self.heavy
    }

    /// 書く接続（1 本だけ）。
    pub fn write(&self) -> &SqlitePool {
        &self.write
    }

    /// [`Db::sync`] が fsync する WAL の file。
    pub fn wal_path(&self) -> &Path {
        &self.wal
    }

    /// 書き切る接続（1 本）。
    pub fn sync_pool(&self) -> &SqlitePool {
        &self.sync
    }

    /// ここまでに commit した物を disk に書き切る。
    ///
    /// 1. DB の本体へ写す（checkpoint。PASSIVE なので、書き手も読み手も待たせない）。長い読み（backup の
    ///    `VACUUM INTO`・重い読み）が開いている間は、写せない回がある。写せない回は、SQLite は WAL も書き切らない。
    /// 2. そこで、写せたかに依らず、WAL の file を fsync する。commit した物は、読み手がいても [`SYNC_EVERY`] の内に disk に残る。
    pub async fn sync(&self) -> Result<(), sqlx::Error> {
        sqlx::query("pragma wal_checkpoint(passive)")
            .execute(&self.sync)
            .await?;
        match tokio::fs::File::open(&self.wal).await {
            Ok(file) => file.sync_all().await.map_err(sqlx::Error::Io)?,
            // WAL の file が無い（まだ書いていない・閉じる時に消した）なら、書き切る物も無い。
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(sqlx::Error::Io(e)),
        }
        Ok(())
    }

    pub async fn close(&self) {
        self.read.close().await;
        self.heavy.close().await;
        self.write.close().await;
        self.sync.close().await;
    }

    /// 揃ったバックアップを、DB の隣の一時の file（`<DB>.backup-<pid>-<番号>`）に `VACUUM INTO` で作り、その path を返す。
    /// DB 全体を読むので、重い読みの接続で作る（軽い読みの接続を取らない）。消すのは呼んだ側。
    pub async fn backup(&self) -> Result<PathBuf, sqlx::Error> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let mut name = self.path.clone().into_os_string();
        name.push(format!(
            ".backup-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let out = PathBuf::from(name);
        // VACUUM INTO は、在る file には書かない。
        let _ = tokio::fs::remove_file(&out).await;
        sqlx::query("vacuum into ?1")
            .bind(out.to_string_lossy().into_owned())
            .execute(&self.heavy)
            .await?;
        Ok(out)
    }
}

/// [`SYNC_EVERY`] ごとに、commit した物を disk に書き切り続ける（server が起きている間。DB を閉じる前に、呼んだ側が止める）。
/// 書き切れなかった回は記録に残して続ける（次の回が、その分も書き切る）。初めの回は、起こしてすぐ。
pub async fn keep_synced(db: std::sync::Arc<Db>) {
    let mut every = tokio::time::interval(SYNC_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        if let Err(e) = db.sync().await {
            tracing::warn!("sync failed: {e}");
        }
    }
}

// --- 書く ---

#[derive(Clone, Copy)]
enum Master {
    Models,
    Efforts,
}

/// model・effort の名の番号。知らない名なら足す（同じ transaction の中で。2 度目は足さない）。
async fn master(
    tx: &mut Transaction<'_, Sqlite>,
    table: Master,
    name: &str,
    received: &str,
) -> Result<i64, sqlx::Error> {
    let (insert, select) = match table {
        Master::Models => (
            "insert into models(name, first_seen_at) values(?1, ?2) on conflict(name) do nothing",
            "select id from models where name = ?1",
        ),
        Master::Efforts => (
            "insert into efforts(name, first_seen_at) values(?1, ?2) on conflict(name) do nothing",
            "select id from efforts where name = ?1",
        ),
    };
    sqlx::query(insert)
        .bind(name)
        .bind(received)
        .execute(&mut **tx)
        .await?;
    sqlx::query_scalar(select)
        .bind(name)
        .fetch_one(&mut **tx)
        .await
}

async fn insert_binding(
    tx: &mut Transaction<'_, Sqlite>,
    session_id: &str,
    issuer: &str,
    binding: &Ref,
    is_key: bool,
    sent_at: &str,
    received: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into bindings(session_id, issuer, type, value, is_key, sent_at, received_at)
         values(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )
    .bind(session_id)
    .bind(issuer)
    .bind(&binding.kind)
    .bind(&binding.value)
    .bind(is_key)
    .bind(sent_at)
    .bind(received)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

impl Db {
    /// セッションを登録する。鍵の付随する id が出し手の中に既にあれば、そのセッションを返す（created = false）。
    /// その時は、変わった鍵でない付随する id と、変わった頼んだ model と effort だけを足す。
    pub async fn register(&self, new: &NewSession<'_>) -> Result<(SessionRef, bool), WriteError> {
        let (key, rest) = new
            .bindings
            .split_first()
            .ok_or_else(|| WriteError::Invalid(text("register-needs-binding")))?;
        let mut tx = self.write.begin().await?;
        let received = received_at(&mut tx).await?;
        let skew = i64::from(skewed(new.sent_at, &received));
        let sent_at = sent_text(new.sent_at)?;
        let found: Option<SessionRef> = sqlx::query_as(RESOLVE)
            .bind(new.issuer)
            .bind(&key.kind)
            .bind(&key.value)
            .fetch_optional(&mut *tx)
            .await?;
        let (session, created) = match found {
            Some(session) => (session, false),
            None => {
                // n は、同じ出し手と接頭辞のセッションの数 ＋ 1（数を持つ行は作らない）。
                let n: i64 = sqlx::query_scalar(
                    "select count(*) + 1 from sessions where issuer = ?1 and prefix = ?2",
                )
                .bind(new.issuer)
                .bind(new.prefix)
                .fetch_one(&mut *tx)
                .await?;
                let session = SessionRef {
                    id: uuid::Uuid::now_v7().to_string(),
                    name: format!("{}.{n}", new.prefix),
                    kind: new.kind.to_owned(),
                };
                sqlx::query(
                    "insert into sessions(id, issuer, kind, prefix, n, name, sent_at, received_at, clock_skew, cli, external_key)
                     values(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                )
                .bind(&session.id)
                .bind(new.issuer)
                .bind(new.kind)
                .bind(new.prefix)
                .bind(n)
                .bind(&session.name)
                .bind(&sent_at)
                .bind(&received)
                .bind(skew)
                .bind(new.cli)
                .bind(new.external_key)
                .execute(&mut *tx)
                .await?;
                // ラベルは新しく作る時だけ書く。
                for (key, value) in new.labels {
                    sqlx::query(
                        "insert into labels(session_id, key, value, received_at) values(?1, ?2, ?3, ?4)",
                    )
                    .bind(&session.id)
                    .bind(key)
                    .bind(value)
                    .bind(&received)
                    .execute(&mut *tx)
                    .await?;
                }
                insert_binding(
                    &mut tx,
                    &session.id,
                    new.issuer,
                    key,
                    true,
                    &sent_at,
                    &received,
                )
                .await?;
                (session, true)
            }
        };
        // 鍵でない付随する id は、そのセッションの同じ種類の最新と違う時だけ足す（新しく作った時も）。
        for binding in rest {
            let latest: Option<String> = sqlx::query_scalar(
                "select value from bindings where session_id = ?1 and type = ?2 order by seq desc limit 1",
            )
            .bind(&session.id)
            .bind(&binding.kind)
            .fetch_optional(&mut *tx)
            .await?;
            if latest.as_deref() != Some(binding.value.as_str()) {
                insert_binding(
                    &mut tx,
                    &session.id,
                    new.issuer,
                    binding,
                    false,
                    &sent_at,
                    &received,
                )
                .await?;
            }
        }
        // 頼んだ model と effort は、最新（source を問わない）と違う時だけ足す。
        if let Some((model, effort)) = new.settings {
            let model_id = master(&mut tx, Master::Models, model, &received).await?;
            let effort_id = master(&mut tx, Master::Efforts, effort, &received).await?;
            let latest: Option<(i64, i64)> = sqlx::query_as(LATEST_SETTING)
                .bind(&session.id)
                .fetch_optional(&mut *tx)
                .await?;
            if latest != Some((model_id, effort_id)) {
                sqlx::query(
                    "insert into settings(session_id, model_id, effort_id, source, sent_at, received_at, clock_skew)
                     values(?1, ?2, ?3, 'requested', ?4, ?5, ?6)",
                )
                .bind(&session.id)
                .bind(model_id)
                .bind(effort_id)
                .bind(&sent_at)
                .bind(&received)
                .bind(skew)
                .execute(&mut *tx)
                .await?;
            }
        }
        tx.commit().await?;
        Ok((session, created))
    }
}

// --- 送り手の id で足す ---

/// 同じ id の行の、本文の写し（行が無ければ None。写しの無い行は Some(None)）。
async fn stored_hash(
    tx: &mut Transaction<'_, Sqlite>,
    sql: &'static str,
    id: &str,
) -> Result<Option<Option<String>>, sqlx::Error> {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
}

/// 送り手の id で足す物の種類（同じ id で違う中身の時の文を、種類ごとに引く。言語で語順が違うので、文を分ける）。
#[derive(Clone, Copy)]
enum Stored {
    Event,
    Link,
    Setting,
    Usage,
    Work,
    RequestInterval,
    Wait,
}

impl Stored {
    /// 同じ id（`id`）の物が、違う中身で既にある時の文。
    fn conflict(self, id: &str) -> String {
        let id: &[(&'static str, &dyn std::fmt::Display)] = &[("id", &id)];
        match self {
            Stored::Event => text_with("conflict-event", id),
            Stored::Link => text_with("conflict-link", id),
            Stored::Setting => text_with("conflict-setting", id),
            Stored::Usage => text_with("conflict-usage", id),
            Stored::Work => text_with("conflict-work", id),
            Stored::RequestInterval => text_with("conflict-request-interval", id),
            Stored::Wait => text_with("conflict-wait", id),
        }
    }
}

/// 同じ id の行が既にある時: 本文の写しが同じなら Same（その行を返す）、違えば Conflict（行はそのまま）。
async fn same_or_conflict<T>(
    mut tx: Transaction<'_, Sqlite>,
    stored: Option<String>,
    sent: &str,
    select: &'static str,
    id: &str,
    what: Stored,
) -> Result<Put<T>, WriteError>
where
    T: for<'r> FromRow<'r, SqliteRow> + Send + Unpin,
{
    if stored.as_deref() != Some(sent) {
        return Err(WriteError::Conflict(what.conflict(id)));
    }
    let row = sqlx::query_as(select).bind(id).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(Put::Same(row))
}

/// 出し手の中の鍵の付随する id で、セッションを引く。引けなければ中身の誤り（`field` は本文の欄の名）。
async fn must_resolve(
    tx: &mut Transaction<'_, Sqlite>,
    issuer: &str,
    r: &Ref,
    field: &str,
) -> Result<SessionRef, WriteError> {
    sqlx::query_as(RESOLVE)
        .bind(issuer)
        .bind(&r.kind)
        .bind(&r.value)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| {
            WriteError::Invalid(text_with(
                "ref-not-found",
                &[("field", &field), ("ref", &r), ("issuer", &issuer)],
            ))
        })
}

impl Db {
    /// 出来事を足す。同じ id で同じ本文なら Same、違えば Conflict（by を引くより先に見る）。
    pub async fn put_event(&self, id: &str, new: &NewEvent<'_>) -> Result<Put<Event>, WriteError> {
        let sent_at = sent_text(new.sent_at)?;
        let detail = body::canonical(new.detail);
        let hash = body::hash(&json!({
            "issuer": new.issuer,
            "by": new.by.to_string(),
            "type": new.kind,
            "detail": new.detail,
            "sentAt": sent_at,
        }));
        let mut tx = self.write.begin().await?;
        if let Some(stored) = stored_hash(&mut tx, EVENT_HASH, id).await? {
            return same_or_conflict(tx, stored, &hash, EVENT, id, Stored::Event).await;
        }
        let session = must_resolve(&mut tx, new.issuer, new.by, "by").await?;
        let received = received_at(&mut tx).await?;
        sqlx::query(
            "insert into events(id, session_id, type, detail, sent_at, received_at, clock_skew, body_hash)
             values(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(id)
        .bind(&session.id)
        .bind(new.kind)
        .bind(&detail)
        .bind(&sent_at)
        .bind(&received)
        .bind(skewed(new.sent_at, &received))
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
        let event = sqlx::query_as(EVENT).bind(id).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(Put::Created(event))
    }

    /// 線を足す。同じ id の扱いは出来事と同じ。from と to が同じセッションなら中身の誤り（同じ id かを見た後）。
    /// 起こされる（launched）のは、1 つのセッションに 1 度だけ（2 度目は Conflict）。
    pub async fn put_link(&self, id: &str, new: &NewLink<'_>) -> Result<Put<Link>, WriteError> {
        let sent_at = sent_text(new.sent_at)?;
        let hash = body::hash(&json!({
            "issuer": new.issuer,
            "type": new.kind,
            "from": new.from.to_string(),
            "to": new.to.to_string(),
            "sentAt": sent_at,
        }));
        let mut tx = self.write.begin().await?;
        if let Some(stored) = stored_hash(&mut tx, LINK_HASH, id).await? {
            return same_or_conflict(tx, stored, &hash, LINK, id, Stored::Link).await;
        }
        let from = must_resolve(&mut tx, new.issuer, new.from, "from").await?;
        let to = must_resolve(&mut tx, new.issuer, new.to, "to").await?;
        if from.id == to.id {
            return Err(WriteError::Invalid(text_with(
                "link-same-session",
                &[("session", &from.name)],
            )));
        }
        let received = received_at(&mut tx).await?;
        let inserted = sqlx::query(
            "insert into links(id, type, from_session, to_session, sent_at, received_at, clock_skew, body_hash)
             values(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(id)
        .bind(new.kind)
        .bind(&from.id)
        .bind(&to.id)
        .bind(&sent_at)
        .bind(&received)
        .bind(skewed(new.sent_at, &received))
        .bind(&hash)
        .execute(&mut *tx)
        .await;
        match inserted {
            // id は上で見たので、重なるのは「起こされるのは 1 度だけ」の索引（links_launched）。
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                return Err(WriteError::Conflict(text_with(
                    "link-already-launched",
                    &[("session", &to.name)],
                )));
            }
            other => other?,
        };
        let link = sqlx::query_as(LINK).bind(id).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(Put::Created(link))
    }

    /// model と effort を足す。同じ id の扱いは出来事と同じ。新しい id でも、そのセッションの最新（seq で。source は比べない）と
    /// model と effort が同じなら、足さずに最新の行を Same で返す（その id は残らない）。知らない名は一覧に足す。
    pub async fn put_setting(
        &self,
        id: &str,
        new: &NewSetting<'_>,
    ) -> Result<Put<Setting>, WriteError> {
        let sent_at = sent_text(new.sent_at)?;
        let hash = body::hash(&json!({
            "issuer": new.issuer,
            "by": new.by.to_string(),
            "model": new.model,
            "effort": new.effort,
            "source": new.source,
            "sentAt": sent_at,
        }));
        let mut tx = self.write.begin().await?;
        if let Some(stored) = stored_hash(&mut tx, SETTING_HASH, id).await? {
            return same_or_conflict(tx, stored, &hash, SETTING, id, Stored::Setting).await;
        }
        let session = must_resolve(&mut tx, new.issuer, new.by, "by").await?;
        let received = received_at(&mut tx).await?;
        let model_id = master(&mut tx, Master::Models, new.model, &received).await?;
        let effort_id = master(&mut tx, Master::Efforts, new.effort, &received).await?;
        let latest: Option<(i64, i64)> = sqlx::query_as(LATEST_SETTING)
            .bind(&session.id)
            .fetch_optional(&mut *tx)
            .await?;
        if latest == Some((model_id, effort_id)) {
            let latest = sqlx::query_as(CURRENT_SETTINGS)
                .bind(&session.id)
                .fetch_one(&mut *tx)
                .await?;
            tx.commit().await?;
            return Ok(Put::Same(latest));
        }
        sqlx::query(
            "insert into settings(id, session_id, model_id, effort_id, source, sent_at, received_at, clock_skew, body_hash)
             values(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )
        .bind(id)
        .bind(&session.id)
        .bind(model_id)
        .bind(effort_id)
        .bind(new.source)
        .bind(&sent_at)
        .bind(&received)
        .bind(skewed(new.sent_at, &received))
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
        let setting = sqlx::query_as(SETTING).bind(id).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(Put::Created(setting))
    }

    /// トークンの使用量を 1 行足す。同じ id の扱いは出来事と同じ（同じかは、id と本文の写しだけで決める。
    /// model と effort の「最新と同じなら足さない」は無い: 同じ中身でも別の行でありうる）。知らない model と effort の名は一覧に足す。
    pub async fn put_usage(&self, id: &str, new: &NewUsage<'_>) -> Result<Put<Usage>, WriteError> {
        let sent_at = sent_text(new.sent_at)?;
        // 本文の写しの段は、前の名の鍵 `turns` のまま組む（3.0.0 で API の名を替えても、前に受けた行の写しと同じ字になり、
        // 送り直しが 200 のまま）。DB の `buckets` 列に書く段は、新しい名の鍵 `apiRequestCount` で別に組む（移行 0004 が
        // 前の行を書き替えた字と同じ形。t-m4kv）。2 つは同じ値で、鍵の名だけが違う。
        let buckets: serde_json::Value = new
            .buckets
            .iter()
            .map(|b| json!({ "bucket": b.bucket, "turns": b.api_request_count, "costMicroUsd": b.cost_micro_usd }))
            .collect();
        let stored_buckets: serde_json::Value = new
            .buckets
            .iter()
            .map(|b| json!({ "bucket": b.bucket, "apiRequestCount": b.api_request_count, "costMicroUsd": b.cost_micro_usd }))
            .collect();
        let mut body = json!({
            "issuer": new.issuer,
            "by": new.by.to_string(),
            "model": new.model,
            "speed": new.speed,
            "serviceTier": new.service_tier,
            "fromAt": new.from_at,
            "toAt": new.to_at,
            // 写しの鍵は前の名のまま（上の段と同じ訳）。
            "turns": new.api_request_count,
            "inputTokens": new.input_tokens,
            "outputTokens": new.output_tokens,
            "cacheReadTokens": new.cache_read_tokens,
            "cacheWrite5mTokens": new.cache_write_5m_tokens,
            "cacheWrite1hTokens": new.cache_write_1h_tokens,
            "webSearchRequests": new.web_search_requests,
            "webFetchRequests": new.web_fetch_requests,
            "costMicroUsd": new.cost_micro_usd,
            "maxContext": new.peak_total_input_tokens,
            "buckets": buckets,
            "sentAt": sent_at,
        });
        // main の API リクエストは、agent の欄ごと無い。
        if let Some(agent) = new.agent {
            body["agent"] = json!(agent);
        }
        // 額の内訳も、送られなければ欄ごと無い（内訳の入る前に受けた行と、同じ写しになる）。
        if let Some(p) = new.cost_parts {
            body["inputCostMicroUsd"] = json!(p.input);
            body["outputCostMicroUsd"] = json!(p.output);
            body["cacheReadCostMicroUsd"] = json!(p.cache_read);
            body["cacheWrite5mCostMicroUsd"] = json!(p.cache_write_5m);
            body["cacheWrite1hCostMicroUsd"] = json!(p.cache_write_1h);
        }
        // effort も、送られなければ欄ごと無い（effort の入る前に受けた行と、同じ写しになる。AI-82）。
        if let Some(effort) = new.effort {
            body["effort"] = json!(effort);
        }
        // 長い入力の割増も、送られなければ欄ごと無い（割増の入る前に受けた行と、同じ写しになる。t-6pqc）。
        if let Some(long) = new.long {
            body["longRequestCount"] = json!(long.request_count);
            body["longExtraCostMicroUsd"] = json!(long.extra_cost_micro_usd);
            if let Some(threshold) = long.threshold_tokens {
                body["longThresholdTokens"] = json!(threshold);
            }
        }
        let hash = body::hash(&body);
        let mut tx = self.write.begin().await?;
        if let Some(stored) = stored_hash(&mut tx, USAGE_HASH, id).await? {
            return same_or_conflict(tx, stored, &hash, USAGE, id, Stored::Usage).await;
        }
        let session = must_resolve(&mut tx, new.issuer, new.by, "by").await?;
        let received = received_at(&mut tx).await?;
        let model_id = master(&mut tx, Master::Models, new.model, &received).await?;
        let effort_id = match new.effort {
            Some(effort) => Some(master(&mut tx, Master::Efforts, effort, &received).await?),
            None => None,
        };
        sqlx::query(
            "insert into usage(id, session_id, model_id, agent, speed, service_tier, from_at, to_at, api_request_count,
                               input_tokens, output_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens,
                               web_search_requests, web_fetch_requests, cost_micro_usd,
                               input_cost_micro_usd, output_cost_micro_usd, cache_read_cost_micro_usd,
                               cache_write_5m_cost_micro_usd, cache_write_1h_cost_micro_usd,
                               peak_total_input_tokens, buckets, sent_at, received_at, clock_skew, body_hash, effort_id,
                               long_request_count, long_extra_cost_micro_usd, long_threshold_tokens)
             values(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22,
                    ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32)",
        )
        .bind(id)
        .bind(&session.id)
        .bind(model_id)
        .bind(new.agent)
        .bind(new.speed)
        .bind(new.service_tier)
        .bind(new.from_at)
        .bind(new.to_at)
        .bind(new.api_request_count)
        .bind(new.input_tokens)
        .bind(new.output_tokens)
        .bind(new.cache_read_tokens)
        .bind(new.cache_write_5m_tokens)
        .bind(new.cache_write_1h_tokens)
        .bind(new.web_search_requests)
        .bind(new.web_fetch_requests)
        .bind(new.cost_micro_usd)
        .bind(new.cost_parts.map(|p| p.input))
        .bind(new.cost_parts.map(|p| p.output))
        .bind(new.cost_parts.map(|p| p.cache_read))
        .bind(new.cost_parts.map(|p| p.cache_write_5m))
        .bind(new.cost_parts.map(|p| p.cache_write_1h))
        .bind(new.peak_total_input_tokens)
        .bind(body::canonical(&stored_buckets))
        .bind(&sent_at)
        .bind(&received)
        .bind(skewed(new.sent_at, &received))
        .bind(&hash)
        .bind(effort_id)
        .bind(new.long.map(|l| l.request_count))
        .bind(new.long.map(|l| l.extra_cost_micro_usd))
        .bind(new.long.and_then(|l| l.threshold_tokens))
        .execute(&mut *tx)
        .await?;
        let usage = sqlx::query_as(USAGE).bind(id).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        if let (Some(agent), Some(_)) = (new.agent, new.cost_parts)
            && agent.contains(':')
        {
            let mut named = self.named_agents.lock().expect("named_agents");
            match named.all.as_mut() {
                Some(all) => all.insert(agent.to_owned()),
                None => named.pending.insert(agent.to_owned()),
            };
        }
        Ok(Put::Created(usage))
    }

    /// 仕事の出来事を 1 行足す。同じ id の扱いは出来事と同じ。起きた時刻が、受けた時刻から 5 分より後なら中身の誤り
    /// （同じ id かと、by を見た後）。
    pub async fn put_work(&self, id: &str, new: &NewWork<'_>) -> Result<Put<Work>, WriteError> {
        let sent_at = sent_text(new.sent_at)?;
        let tags = new.tags.map(|t| body::canonical(&json!(t)));
        let mut body = json!({
            "issuer": new.issuer,
            "by": new.by.to_string(),
            "kind": new.kind,
            "occurredAt": new.occurred_at,
            "key": new.key,
            "sentAt": sent_at,
        });
        // 種類ごとの欄は、送られた時だけ入れる（送られなければ欄ごと無い）。
        for (name, value) in [
            ("verdict", new.verdict.map(|v| json!(v))),
            ("round", new.round.map(|v| json!(v))),
            ("light", new.light.map(|v| json!(v))),
            ("target", new.target.map(|v| json!(v))),
            ("targetKind", new.target_kind.map(|v| json!(v))),
            ("incidentType", new.incident_type.map(|v| json!(v))),
            ("tags", new.tags.map(|v| json!(v))),
        ] {
            if let Some(value) = value {
                body[name] = value;
            }
        }
        let hash = body::hash(&body);
        let mut tx = self.write.begin().await?;
        if let Some(stored) = stored_hash(&mut tx, WORK_HASH, id).await? {
            return same_or_conflict(tx, stored, &hash, WORK, id, Stored::Work).await;
        }
        let session = must_resolve(&mut tx, new.issuer, new.by, "by").await?;
        let received = received_at(&mut tx).await?;
        if ahead(new.occurred_at, &received) {
            return Err(WriteError::Invalid(text_with(
                "work-occurred-in-future",
                &[("occurredAt", &new.occurred_at), ("receivedAt", &received)],
            )));
        }
        sqlx::query(
            "insert into work(id, issuer, session_id, kind, occurred_at, key, verdict, round, light, target, target_kind,
                              incident_type, tags, sent_at, received_at, clock_skew, body_hash)
             values(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        )
        .bind(id)
        .bind(new.issuer)
        .bind(&session.id)
        .bind(new.kind)
        .bind(new.occurred_at)
        .bind(new.key)
        .bind(new.verdict)
        .bind(new.round)
        .bind(new.light)
        .bind(new.target)
        .bind(new.target_kind)
        .bind(new.incident_type)
        .bind(&tags)
        .bind(&sent_at)
        .bind(&received)
        .bind(skewed(new.sent_at, &received))
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
        let work = sqlx::query_as(WORK).bind(id).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(Put::Created(work))
    }

    /// 待ちを 1 行足す（t-5f7p）。同じ id の扱いは出来事と同じ。同じセッションの同じ n が別の id で在れば Conflict
    /// （同じ id かと、by を見た後）。替えた時刻は先でも受ける（送り直しは長く遅れて届く。先すぎる物は読む時に skewed）。
    pub async fn put_wait(&self, id: &str, new: &NewWait<'_>) -> Result<Put<Wait>, WriteError> {
        let sent_at = sent_text(new.sent_at)?;
        let mut body = json!({
            "issuer": new.issuer,
            "by": new.by.to_string(),
            "n": new.n,
            "kind": new.kind,
            "hand": new.hand,
            "changedAt": new.changed_at,
            "sentAt": sent_at,
        });
        // 字は、送られた時だけ入れる（種類だけの待ちは欄ごと無い）。
        if let Some(text) = new.text {
            body["text"] = json!(text);
        }
        let hash = body::hash(&body);
        let mut tx = self.write.begin().await?;
        if let Some(stored) = stored_hash(&mut tx, WAIT_HASH, id).await? {
            return same_or_conflict(tx, stored, &hash, WAIT, id, Stored::Wait).await;
        }
        let session = must_resolve(&mut tx, new.issuer, new.by, "by").await?;
        let received = received_at(&mut tx).await?;
        let inserted = sqlx::query(
            "insert into waits(id, issuer, session_id, n, kind, text, hand, changed_at, sent_at, received_at, clock_skew,
                               body_hash)
             values(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )
        .bind(id)
        .bind(new.issuer)
        .bind(&session.id)
        .bind(new.n)
        .bind(new.kind)
        .bind(new.text)
        .bind(new.hand)
        .bind(new.changed_at)
        .bind(&sent_at)
        .bind(&received)
        .bind(skewed(new.sent_at, &received))
        .bind(&hash)
        .execute(&mut *tx)
        .await;
        match inserted {
            // id は上で見てあるので、ここで当たる unique は (session_id, n)。
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                return Err(WriteError::Conflict(text_with(
                    "conflict-wait-n",
                    &[("n", &new.n), ("by", &new.by)],
                )));
            }
            other => {
                other?;
            }
        }
        let wait = sqlx::query_as(WAIT).bind(id).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(Put::Created(wait))
    }

    /// リクエストの間隔と cache の行を 1 行足す。同じ id の扱いは出来事と同じ。リクエストの時刻が、受けた時刻から 5 分より後なら中身の誤り
    /// （同じ id かと、by を見た後）。
    pub async fn put_request_interval(
        &self,
        id: &str,
        new: &NewRequestInterval<'_>,
    ) -> Result<Put<RequestInterval>, WriteError> {
        let sent_at = sent_text(new.sent_at)?;
        let mut body = json!({
            "issuer": new.issuer,
            "by": new.by.to_string(),
            "at": new.at,
            "model": new.model,
            // 写しの鍵は前の名（3.3 までに受けた行の送り直しも同じ写しになる。body.rs の頭の 1）。
            "gapMs": new.interval_ms,
            "contextTokens": new.context_tokens,
            "cacheReadTokens": new.cache_read_tokens,
            "cacheWrite5mTokens": new.cache_write_5m_tokens,
            "cacheWrite1hTokens": new.cache_write_1h_tokens,
            "result": new.result,
            "afterCompaction": new.after_compaction,
            "writeCostMicroUsd": new.write_cost_micro_usd,
            "sentAt": sent_at,
        });
        // agent は送られた時だけ入れる（本会話は欄ごと無い）。
        if let Some(agent) = new.agent {
            body["agent"] = json!(agent);
        }
        let hash = body::hash(&body);
        let mut tx = self.write.begin().await?;
        if let Some(stored) = stored_hash(&mut tx, REQUEST_INTERVAL_HASH, id).await? {
            return same_or_conflict(
                tx,
                stored,
                &hash,
                REQUEST_INTERVAL,
                id,
                Stored::RequestInterval,
            )
            .await;
        }
        let session = must_resolve(&mut tx, new.issuer, new.by, "by").await?;
        let received = received_at(&mut tx).await?;
        if ahead(new.at, &received) {
            return Err(WriteError::Invalid(text_with(
                "request-interval-at-in-future",
                &[("at", &new.at), ("receivedAt", &received)],
            )));
        }
        sqlx::query(
            "insert into request_intervals(id, issuer, session_id, at, model, agent, interval_ms, context_tokens, cache_read_tokens,
                                    cache_write_5m_tokens, cache_write_1h_tokens, result, after_compaction,
                                    write_cost_micro_usd, sent_at, received_at, clock_skew, body_hash)
             values(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        )
        .bind(id)
        .bind(new.issuer)
        .bind(&session.id)
        .bind(new.at)
        .bind(new.model)
        .bind(new.agent)
        .bind(new.interval_ms)
        .bind(new.context_tokens)
        .bind(new.cache_read_tokens)
        .bind(new.cache_write_5m_tokens)
        .bind(new.cache_write_1h_tokens)
        .bind(new.result)
        .bind(new.after_compaction)
        .bind(new.write_cost_micro_usd)
        .bind(&sent_at)
        .bind(&received)
        .bind(skewed(new.sent_at, &received))
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
        let row = sqlx::query_as(REQUEST_INTERVAL)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Put::Created(row))
    }
}

impl Db {
    /// 道具の呼びとリクエストの出来事を 1 つの transaction で足す。同じ出来事（会話・時刻・通し番号・種類）が在れば足さない。
    /// 受けた時刻より 5 分を越えて先の出来事は足さず、その数を返す（受け口が断った記録に数える）。
    pub async fn put_tool_events(&self, events: &[NewToolEvent]) -> Result<usize, WriteError> {
        if events.is_empty() {
            return Ok(0);
        }
        let mut tx = self.write.begin().await?;
        let received = received_at(&mut tx).await?;
        let mut ahead_count = 0;
        for event in events {
            if ahead(&event.at, &received) {
                ahead_count += 1;
                continue;
            }
            sqlx::query(
                "insert into tool_events(claude_session_id, event_seq, at, kind, tool, from_code, success, duration_ms,
                                                input_bytes, result_bytes, model, query_source, effort, speed, received_at)
                 values(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                 on conflict(claude_session_id, at, event_seq, kind) do nothing",
            )
            .bind(&event.claude_session_id)
            .bind(event.event_seq)
            .bind(&event.at)
            .bind(event.kind)
            .bind(&event.tool)
            .bind(event.from_code)
            .bind(event.success)
            .bind(event.duration_ms)
            .bind(event.input_bytes)
            .bind(event.result_bytes)
            .bind(&event.model)
            .bind(event.query_source)
            .bind(event.effort)
            .bind(event.speed)
            .bind(&received)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(ahead_count)
    }
}

// --- 読む ---

impl Db {
    /// 鍵の付随する id から、出し手の中のセッションを引く（引けなければ None）。答えは問いと同じ順。
    pub async fn resolve(
        &self,
        issuer: &str,
        refs: &[Ref],
    ) -> Result<Vec<Option<SessionRef>>, sqlx::Error> {
        let mut tx = self.read.begin().await?;
        let mut found = Vec::with_capacity(refs.len());
        for r in refs {
            found.push(
                sqlx::query_as(RESOLVE)
                    .bind(issuer)
                    .bind(&r.kind)
                    .bind(&r.value)
                    .fetch_optional(&mut *tx)
                    .await?,
            );
        }
        tx.commit().await?;
        Ok(found)
    }

    /// 1 つのセッションの全部（無ければ None）。1 つの読む transaction の中で、揃った写しを読む。
    pub async fn session(&self, id: &str) -> Result<Option<SessionDetail>, sqlx::Error> {
        let mut tx = self.read.begin().await?;
        let Some(session) = sqlx::query_as::<_, Session>(SESSION)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
        else {
            return Ok(None);
        };
        let detail = SessionDetail {
            labels: sqlx::query_as(LABELS).bind(id).fetch_all(&mut *tx).await?,
            bindings: sqlx::query_as(BINDINGS)
                .bind(id)
                .fetch_all(&mut *tx)
                .await?,
            current_bindings: sqlx::query_as(CURRENT_BINDINGS)
                .bind(id)
                .fetch_all(&mut *tx)
                .await?,
            events: sqlx::query_as(EVENTS).bind(id).fetch_all(&mut *tx).await?,
            settings: sqlx::query_as(SETTINGS)
                .bind(id)
                .fetch_all(&mut *tx)
                .await?,
            current_settings: sqlx::query_as(CURRENT_SETTINGS)
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?,
            links_in: sqlx::query_as(LINKS_IN)
                .bind(id)
                .fetch_all(&mut *tx)
                .await?,
            links_out: sqlx::query_as(LINKS_OUT)
                .bind(id)
                .fetch_all(&mut *tx)
                .await?,
            state: sqlx::query_as(STATE).bind(id).fetch_one(&mut *tx).await?,
            session,
        };
        tx.commit().await?;
        Ok(Some(detail))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> OffsetDateTime {
        OffsetDateTime::parse(s, &Rfc3339).unwrap()
    }

    #[test]
    fn stamp_is_utc_with_milliseconds_and_24_chars() {
        assert_eq!(
            stamp(t("2026-01-02T03:04:05.678901+09:00")),
            "2026-01-01T18:04:05.678Z"
        );
        assert_eq!(stamp(t("2026-01-02T03:04:05Z")), "2026-01-02T03:04:05.000Z");
    }

    #[test]
    fn sent_text_is_utc_with_only_the_needed_fraction() {
        assert_eq!(
            sent_text(t("2099-01-01T00:00:00Z")).unwrap(),
            "2099-01-01T00:00:00Z"
        );
        assert_eq!(
            sent_text(t("2099-01-01T08:59:59.999+09:00")).unwrap(),
            "2098-12-31T23:59:59.999Z"
        );
    }

    #[test]
    fn ahead_is_more_than_5_minutes_after_the_received_time() {
        let received = "2099-01-01T00:05:00.000Z";
        assert!(!ahead("2099-01-01T00:10:00.000Z", received));
        assert!(!ahead("2000-01-01T00:00:00.000Z", received));
        assert!(ahead("2099-01-01T00:10:00.001Z", received));
        assert!(!ahead("2099-01-01T00:10:00.001Z", "not-a-time"));
    }

    #[test]
    fn skew_is_more_than_5_minutes() {
        let received = "2099-01-01T00:05:00.000Z";
        assert!(!skewed(t("2099-01-01T00:00:00Z"), received));
        assert!(!skewed(t("2099-01-01T00:10:00Z"), received));
        assert!(skewed(t("2098-12-31T23:59:59.999Z"), received));
        assert!(skewed(t("2099-01-01T00:10:00.001Z"), received));
    }
}
