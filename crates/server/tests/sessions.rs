//! セッションの操作（5.0.0 で、前の名「アクター」の操作と欄と query を消した。t-2gjz）の答えの形。
//! 答えの欄は新しい名だけで、前の名の路は無く、路の替わらない操作は前の名の query を 400 で断る。
mod common;

use axum::http::StatusCode;
use common::sample::{SE2, member, ok, sample};
use common::{App, at};
use serde_json::{Value, json};

/// 前の名（actor で始まる鍵）の欄を、入れ子まで含めて集める。
fn old_keys(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (k, v) in fields {
                if k.to_ascii_lowercase().starts_with("actor") {
                    found.push(k.clone());
                }
                old_keys(v, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|v| old_keys(v, found)),
        _ => {}
    }
}

fn assert_new_names_only(uri: &str, answer: &Value) {
    let mut found = Vec::new();
    old_keys(answer, &mut found);
    assert!(found.is_empty(), "{uri}: 前の名の欄 {found:?}: {answer}");
}

fn without_as_of(value: &Value) -> Value {
    let mut v = value.clone();
    v.as_object_mut().expect("構造").remove("asOf");
    v
}

#[tokio::test]
async fn session_operations_answer_with_new_names_only() {
    let s = sample().await;
    let (se2, se3) = (s.id("se.2"), s.id("se.3"));
    let window = format!("from={}&to={}", at(-86_400), at(86_400));
    s.app.usage_at("u-1", se2, &at(0), &at(0)).await;
    s.app.work_at("w-1", se2, &at(0), &at(0)).await;
    let uris = [
        format!("/api/sessions/{se2}"),
        "/api/sessions?label=project:castlist&sort=entered".to_owned(),
        format!("/api/sessions/{se3}/lineage?direction=both"),
        format!("/api/sessions/{se2}/settings"),
        format!("/api/sessions/{se2}/settings/at?time={}", at(0)),
        "/api/events".to_owned(),
        "/api/settings".to_owned(),
        format!("/api/usage?{window}"),
        format!("/api/work?{window}"),
    ];
    for uri in &uris {
        let answer = ok(&s.app, uri).await;
        assert_new_names_only(uri, &answer);
    }
    let list = ok(&s.app, "/api/sessions?label=project:castlist").await;
    let row = &list["sessions"][0];
    let id = row["id"].as_str().expect("id");
    assert_eq!(row["url"], format!("/graph/network?session={id}"), "{row}");

    let refs = json!({ "issuer": "tpm", "refs": [SE2, "claude.session:s-none"] });
    let (status, _, answer) = s.app.post("/api/sessions/resolve", &refs).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_new_names_only("/api/sessions/resolve", &answer);
    assert_eq!(answer["results"][0]["session"]["id"], se2, "{answer}");
}

#[tokio::test]
async fn register_session_answers_a_session() {
    let app = App::start().await;
    let body = member("se", "s-new", "software-engineer", "workspace:9");
    let (status, _, created) = app.post("/api/sessions", &body).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["created"], true, "{created}");
    assert_eq!(created["session"]["name"], "se.1", "{created}");
    assert_new_names_only("/api/sessions", &created);
    // 同じ問いをもう 1 度送ると、同じセッションを返す（作らない）。
    let (status, _, again) = app.post("/api/sessions", &body).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["created"], false, "{again}");
    assert_eq!(again["session"], created["session"]);
}

/// 前の名の路（5.0.0 で消した操作）は、もう無い。
#[tokio::test]
async fn old_routes_are_gone() {
    let s = sample().await;
    let se2 = s.id("se.2");
    for uri in [
        "/api/actors".to_owned(),
        format!("/api/actors/{se2}"),
        format!("/api/actors/{se2}/lineage"),
        format!("/api/actors/{se2}/settings"),
        format!("/api/actors/{se2}/settings/at?time={}", at(0)),
    ] {
        let (status, _, answer) = s.app.get(&uri).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}: {answer}");
    }
    let refs = json!({ "issuer": "tpm", "refs": [SE2] });
    let body = member("se", "s-new", "software-engineer", "workspace:9");
    for (uri, body) in [("/api/resolve", &refs), ("/api/actors", &body)] {
        let (status, _, answer) = s.app.post(uri, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}: {answer}");
    }
}

#[tokio::test]
async fn missing_session_is_404() {
    let app = App::start().await;
    let uri = "/api/sessions/00000000-0000-7000-8000-000000000000";
    let (status, _, answer) = app.get(uri).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{uri}: {answer}");
}

/// 路の替わらない操作は、新しい名の query（session・sessionId）で絞り、前の名（actor・actorId）は 400 で断る
/// （読み飛ばすと、前の名で絞ったつもりの呼び手が、絞らない全件を誤りなく受け取るため）。
#[tokio::test]
async fn new_query_names_filter_and_old_names_are_refused() {
    let s = sample().await;
    let tpm = s.id("tpm.1");
    let window = format!("from={}&to={}", at(-86_400), at(86_400));
    let auditor = s.id("auditor.1");
    for (n, who) in [(1, tpm), (2, auditor)] {
        s.app.usage_at(&format!("u-{n}"), who, &at(0), &at(0)).await;
        s.app.work_at(&format!("w-{n}"), who, &at(0), &at(0)).await;
    }
    let cases = [
        ("/api/events?".to_owned(), "actor", "session"),
        (format!("/api/usage?{window}&"), "actorId", "sessionId"),
        (format!("/api/work?{window}&"), "actorId", "sessionId"),
    ];
    for (base, old, new) in &cases {
        let all = without_as_of(&ok(&s.app, base.trim_end_matches(['&', '?'])).await);
        let by_new = without_as_of(&ok(&s.app, &format!("{base}{new}={tpm}")).await);
        assert_ne!(all, by_new, "{base}{new}: 絞っていない");
        let uri = format!("{base}{old}={tpm}");
        let (status, headers, answer) = s.app.get(&uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {answer}");
        assert_eq!(headers["x-amzn-errortype"], "ValidationException", "{uri}");
        let message = answer["message"].as_str().expect("message");
        assert!(
            message.contains(old) && message.contains(new),
            "{uri}: {message}"
        );
    }
}
