//! セッションの名の操作（4.1.0。t-2gjz）が、古い名の操作と同じ答えを、新しい名の欄で返すこと。
//! 路の替わらない操作の query の新旧（actor と session・actorId と sessionId）が、同じに絞ること。
mod common;

use axum::http::StatusCode;
use common::sample::{SE2, ok, sample, seat};
use common::{App, at};
use serde_json::{Value, json};

/// 古い名の欄を新しい名にし、時刻で変わる asOf を落とす。
fn renamed(value: &Value) -> Value {
    match value {
        Value::Object(fields) => fields
            .iter()
            .filter(|(k, _)| k.as_str() != "asOf")
            .map(|(k, v)| {
                let k = match k.as_str() {
                    "actorId" => "sessionId",
                    "actorName" => "sessionName",
                    "actors" => "sessions",
                    "actor" => "session",
                    other => other,
                };
                (k.to_owned(), renamed(v))
            })
            .collect::<serde_json::Map<_, _>>()
            .into(),
        Value::Array(items) => items.iter().map(renamed).collect(),
        _ => value.clone(),
    }
}

fn without_as_of(value: &Value) -> Value {
    let mut v = value.clone();
    v.as_object_mut().expect("構造").remove("asOf");
    v
}

#[tokio::test]
async fn session_operations_answer_what_actor_operations_answer() {
    let s = sample().await;
    let (se2, se3) = (s.id("se.2"), s.id("se.3"));
    // 新旧の路に同じ時刻を渡す（答えの at はこの時刻を返すので、別々に今を取ると、ミリ秒がずれて食い違う）。
    let now = at(0);
    let pairs = [
        (format!("/api/actors/{se2}"), format!("/api/sessions/{se2}")),
        (
            "/api/actors?label=project:castlist&sort=entered".to_owned(),
            "/api/sessions?label=project:castlist&sort=entered".to_owned(),
        ),
        (
            format!("/api/actors/{se3}/lineage?direction=both"),
            format!("/api/sessions/{se3}/lineage?direction=both"),
        ),
        (
            format!("/api/actors/{se2}/settings"),
            format!("/api/sessions/{se2}/settings"),
        ),
        (
            format!("/api/actors/{se2}/settings/at?time={now}"),
            format!("/api/sessions/{se2}/settings/at?time={now}"),
        ),
    ];
    for (old, new) in &pairs {
        let (old_answer, new_answer) = (ok(&s.app, old).await, ok(&s.app, new).await);
        assert_eq!(renamed(&old_answer), renamed(&new_answer), "{new}");
        // 答えの頭の欄は新しい名だけ（入れ子の Event・Setting は、路の替わらない操作と同じ型で、新旧の欄を並べる）。
        let top = new_answer.as_object().expect("構造");
        assert!(
            top.keys().all(|k| !k.starts_with("actor")),
            "{new}: {new_answer:?}"
        );
    }

    let refs = json!({ "issuer": "tpm", "refs": [SE2, "claude.session:s-none"] });
    let (_, _, old_answer) = s.app.post("/api/resolve", &refs).await;
    let (status, _, new_answer) = s.app.post("/api/sessions/resolve", &refs).await;
    assert_eq!(status, StatusCode::OK, "{new_answer}");
    assert_eq!(renamed(&old_answer), renamed(&new_answer));
}

#[tokio::test]
async fn register_session_answers_a_session() {
    let app = App::start().await;
    let body = seat("se", "s-new", "software-engineer", "workspace:9");
    let (status, _, created) = app.post("/api/sessions", &body).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["created"], true, "{created}");
    assert_eq!(created["session"]["name"], "se.1", "{created}");
    assert!(created.get("actor").is_none(), "{created}");
    // 同じ問いを古い操作で送ると、同じセッションを返す（作らない）。
    let (_, _, again) = app.post("/api/actors", &body).await;
    assert_eq!(again["created"], false, "{again}");
    assert_eq!(again["actor"], created["session"]);
}

#[tokio::test]
async fn missing_session_is_404_on_both_names() {
    let app = App::start().await;
    let none = "00000000-0000-7000-8000-000000000000";
    for uri in [
        format!("/api/actors/{none}"),
        format!("/api/sessions/{none}"),
    ] {
        let (status, _, answer) = app.get(&uri).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}: {answer}");
    }
}

/// 路の替わらない操作の query は、古い名でも新しい名でも同じに絞る。両方あって値が違えば 400、同じなら通る。
#[tokio::test]
async fn old_and_new_query_names_filter_alike() {
    let s = sample().await;
    let (tpm, se2) = (s.id("tpm.1"), s.id("se.2"));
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
        let by_old = ok(&s.app, &format!("{base}{old}={tpm}")).await;
        let by_new = ok(&s.app, &format!("{base}{new}={tpm}")).await;
        assert_eq!(
            without_as_of(&by_old),
            without_as_of(&by_new),
            "{base}{new}"
        );
        let both = ok(&s.app, &format!("{base}{old}={tpm}&{new}={tpm}")).await;
        assert_eq!(
            without_as_of(&both),
            without_as_of(&by_new),
            "{base}: 同じ値"
        );
        let all = ok(&s.app, base.trim_end_matches(['&', '?'])).await;
        assert_ne!(
            without_as_of(&all),
            without_as_of(&by_new),
            "{base}: 絞っていない"
        );

        let uri = format!("{base}{old}={tpm}&{new}={se2}");
        let (status, _, answer) = s.app.get(&uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {answer}");
        assert!(
            answer.to_string().contains(old) && answer.to_string().contains(new),
            "{uri}: 2 つの名を言わない {answer}"
        );
    }
}
