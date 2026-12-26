//! 手の道（Smithy の定義の外。backup・logs と、OTLP の受け口）。 0.4.x の server の `GET /v1/backup`・`GET /v1/logs` と同じ振る舞い。
//! - `GET /api/backup`: 動かしたまま、DB の揃ったバックアップを 1 つの SQLite の file で返す
//!   （`(umask 077 && curl -fsS -o ~/castlist-backups/castlist-backup-<日時>.db http://127.0.0.1:8802/api/backup)`。
//!   置き場と mode は docs の run.md の「DB のバックアップを取る」）。browser の中のページ（同じ site・同じ口も）からの要求は断り、`HEAD` では作らない
//!   （artifact-shelf・local-issues の server の crates/server/src/hand.rs と同じ守り）。
//! - `GET /api/logs`: 残した記録（終わり方の印と、時刻つきの行）を、古い順の字で返す。記録の置き場がある時だけ。
//! - `POST /v1/logs`: Claude Code の計測の出来事（OTLP/HTTP の JSON）を受ける（[`crate::otlp`]。3.2.0 から）。
//!
//! 誤りは、生成した層と同じ restJson1 の形（`Unavailable`・`InternalError`。[`crate::errors::reply`]）。
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tokio_util::io::ReaderStream;

use crate::db::Db;
use crate::errors::{Failure, reply};
use crate::guard::Head;
use crate::i18n::text;
use crate::runlog::RunLog;

/// backup と OTLP の受け口と、記録の置き場があれば logs の道。
pub fn routes(db: Arc<Db>, runlog: Option<RunLog>) -> Router {
    let routes = Router::new()
        .route("/api/backup", get(backup))
        .route("/v1/logs", post(crate::otlp::receive))
        .with_state(db);
    match runlog {
        Some(runlog) => routes.route("/api/logs", get(move || logs(runlog.clone()))),
        None => routes,
    }
}

/// バックアップの答えの header。
const BACKUP_HEADERS: [(header::HeaderName, &str); 2] = [
    (header::CONTENT_TYPE, "application/vnd.sqlite3"),
    (
        header::CONTENT_DISPOSITION,
        "attachment; filename=\"castlist.db\"",
    ),
];

/// browser の中のページからの要求か: `Origin` が付いた、か `Sec-Fetch-Site` が `none` でない値で付いた（t-w33t）。
/// browser は、ページから出した要求に `same-origin`・`same-site`・`cross-site` を付け、ページはこの header を替えられない。
/// 人が打った URL だけが `none`。`curl`・roster はどちらも付けないので、今どおり通る（`Sec-Fetch-Mode` は Node の `fetch` も
/// 付けるので見ない）。知らない値・空・いくつも並んだ時も、`none` だけでなければ断る（閉じる側に倒す）。
fn from_page(headers: &HeaderMap) -> bool {
    headers.contains_key(header::ORIGIN)
        || headers
            .get_all("sec-fetch-site")
            .iter()
            .any(|v| !v.as_bytes().eq_ignore_ascii_case(b"none"))
}

/// バックアップを DB の隣の一時の file に作って開き、名を消してから送る（開いた後は名が要らない。消しても、読み終えるまで
/// 中身は残る）。時間切れ（守りの層）は送り始めるまでを数え、送る間は数えない（大きな DB でも切らない）。
/// - GET でも DB をまるごと写す重い仕事なので、browser の中のページからの要求（[`from_page`]）は、作る前に 403 `Forbidden` で
///   断る（ほかの site のページや、127.0.0.1 の別の口・同じ口のページに `<img src=…/api/backup>` を繰り返し読ませて、CPU と
///   volume の書き込みを使わせない。中身はそのページから読めない）。守りの層は `GET`・`HEAD` の `Origin` を通すので、ここで見る。
/// - `HEAD` には、バックアップを作らずに header だけを返す。
async fn backup(
    State(db): State<Arc<Db>>,
    head: Option<axum::Extension<Head>>,
    headers: HeaderMap,
) -> Response {
    if from_page(&headers) {
        return reply(
            StatusCode::FORBIDDEN,
            "Forbidden",
            &text("backup-from-page"),
        );
    }
    if head.is_some() {
        return BACKUP_HEADERS.into_response();
    }
    let path = match db.backup().await {
        Ok(path) => path,
        Err(e) => return Failure::db("backup", e).reply(),
    };
    let file = tokio::fs::File::open(&path).await;
    let _ = tokio::fs::remove_file(&path).await;
    match file {
        Ok(file) => (BACKUP_HEADERS, Body::from_stream(ReaderStream::new(file))).into_response(),
        Err(e) => Failure::data("backup", &e).reply(),
    }
}

/// 印と記録を読む（塞ぐ読み方なので、tokio の糸の外で）。多くて 4 MiB と 64 KiB。
async fn logs(runlog: RunLog) -> Response {
    match tokio::task::spawn_blocking(move || runlog.read_all()).await {
        Ok(text) => ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text).into_response(),
        Err(e) => Failure::data("logs", &e).reply(),
    }
}
