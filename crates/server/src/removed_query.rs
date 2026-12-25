//! 5.0.0 で消した前の名（「アクター」）の引数を断る（t-2gjz）。
//!
//! 定義から引数を消したので、生成した層は前の名を知らない引数として読み飛ばし、絞らない全件を返してしまう。
//! 前の名で絞ったつもりの呼び手が、誤りなく多すぎる答えを受けないよう、ここで 400 `ValidationException` で断り、
//! 新しい名を訳に書く（取り決め plan-5 の 2b。artifact-shelf・message-records（前の名 pagetray）も前の名を 400 で断る）。
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;

use crate::errors::reply;
use crate::i18n::text_with;

/// 路ごとの、消した前の名と、代わりの新しい名。
const REMOVED: &[(&str, &str, &str)] = &[
    ("/api/events", "actor", "session"),
    ("/api/usage", "actorId", "sessionId"),
    ("/api/work", "actorId", "sessionId"),
];

/// GET の問いに前の名の引数があれば 400 で断る。ほかは、そのまま次へ渡す。
pub async fn refuse(request: Request, next: Next) -> Response {
    if request.method() == Method::GET
        && let Some(query) = request.uri().query()
    {
        let path = request.uri().path();
        for (route, old, new) in REMOVED {
            if path == *route && form_urlencoded::parse(query.as_bytes()).any(|(k, _)| k == *old) {
                let message = text_with("query-name-removed", &[("old", old), ("new", new)]);
                return reply(StatusCode::BAD_REQUEST, "ValidationException", &message);
            }
        }
    }
    next.run(request).await
}
