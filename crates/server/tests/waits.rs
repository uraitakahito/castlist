//! PutWait（メンバーの待ち）と、ListSessions の include=wait の振る舞い（処理より先に書く。t-5f7p）。試験ごとに一時の DB を作り、
//! Router を通して要求を送り、DB の行を見る。受けた時刻を決めたい所だけ DB に直に置く。
mod common;

use axum::http::StatusCode;
use castlist::db::LOOKUPS;
use castlist::search::plans;
use common::{App, SE1, SE2, ai, at, error_type, event, scalar};
use serde_json::{Value, json};

/// 待ちを替えた時刻（UTC の 2026-11-24 の 10 時台）。
const T1: &str = "2026-11-24T10:05:00Z";

/// 待ちの本文（出し手は tpm・種類は work・手待ちでない・送り手の時刻は今）。
fn wait(by: &str, n: i64, text: Option<&str>) -> Value {
    let mut body = json!({
        "issuer": "tpm",
        "by": by,
        "n": n,
        "kind": "work",
        "hand": false,
        "changedAt": T1,
        "sentAt": at(0),
    });
    if let Some(text) = text {
        body["text"] = json!(text);
    }
    body
}

/// 本文の欄を替えた写し（値が Null なら欄を外す）。
fn with(body: &Value, changes: &[(&str, Value)]) -> Value {
    let mut body = body.clone();
    for (field, value) in changes {
        if value.is_null() {
            body.as_object_mut().unwrap().remove(*field);
        } else {
            body[*field] = value.clone();
        }
    }
    body
}

async fn put(app: &App, id: &str, body: &Value) -> (StatusCode, Value) {
    let (status, _, answer) = app.put(&format!("/api/waits/{id}"), body).await;
    (status, answer)
}

async fn created(app: &App, id: &str, body: &Value) -> Value {
    let (status, answer) = put(app, id, body).await;
    assert_eq!(status, StatusCode::CREATED, "{id}: {body} {answer}");
    answer
}

async fn invalid(app: &App, id: &str, body: &Value) -> String {
    let (status, headers, answer) = app.put(&format!("/api/waits/{id}"), body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body} {answer}");
    assert_eq!(error_type(&headers), "ValidationException", "{body}");
    answer["message"].as_str().unwrap_or_default().to_owned()
}

async fn conflict(app: &App, id: &str, body: &Value) -> String {
    let (status, headers, answer) = app.put(&format!("/api/waits/{id}"), body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body} {answer}");
    assert_eq!(error_type(&headers), "Conflict", "{body}");
    answer["message"].as_str().unwrap_or_default().to_owned()
}

fn id(answer: &Value) -> String {
    answer["session"]["id"].as_str().expect("id").to_owned()
}

/// ラベルで絞った一覧（include を付けるなら `&include=wait` などを足す）の行を、名で引く。
async fn listed(app: &App, extra: &str) -> Vec<Value> {
    let uri = format!("/api/sessions?label=project%3Acastlist{extra}");
    let (status, _, answer) = app.get(&uri).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {answer}");
    answer["sessions"].as_array().expect("sessions").clone()
}

fn row<'a>(rows: &'a [Value], session: &str) -> &'a Value {
    rows.iter()
        .find(|r| r["id"] == session)
        .unwrap_or_else(|| panic!("{session} が無い: {rows:?}"))
}

// --- PutWait ---

#[tokio::test]
async fn a_new_wait_is_201_and_the_stored_row_reads_back() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    let answer = created(&app, "a-1", &wait(SE1, 1, Some("作業中: 計画を書く"))).await;
    assert_eq!(answer["id"], "a-1");
    assert_eq!(answer["sessionId"], se1);
    assert_eq!(answer["issuer"], "tpm");
    assert_eq!(answer["n"], 1);
    assert_eq!(answer["kind"], "work");
    assert_eq!(answer["text"], "作業中: 計画を書く");
    assert_eq!(answer["hand"], false);
    assert_eq!(answer["changedAt"], T1);
    assert_eq!(answer["clockSkew"], false);
    assert!(answer["receivedAt"].is_string(), "{answer}");
    assert_eq!(app.count("waits").await, 1);
    // 種類だけの待ち（text の無い本文）は、行の text が NULL で、答えに欄が無い。
    let kind_only = with(
        &wait(SE1, 2, None),
        &[("kind", json!("pm")), ("hand", json!(true))],
    );
    let answer = created(&app, "a-2", &kind_only).await;
    assert!(answer.get("text").is_none(), "{answer}");
    assert_eq!(answer["hand"], true);
    let text: Option<String> = scalar(&app, "select text from waits where id = 'a-2'").await;
    assert_eq!(text, None);
    // ceo（6.5.0 から。HUMAN の答え待ち。pm は同じ意味の前の名で、どちらも受ける）。
    let ceo = with(
        &wait(SE1, 3, Some("回答待ち(CEO): 計画の承認")),
        &[("kind", json!("ceo"))],
    );
    let answer = created(&app, "a-3", &ceo).await;
    assert_eq!(answer["kind"], "ceo");
    let kind: String = scalar(&app, "select kind from waits where id = 'a-3'").await;
    assert_eq!(kind, "ceo");
}

/// 同じ id で同じ本文（送り手の時刻も同じ。roster は控えた本文をそのまま送り直す）なら 200（足さない）。違う本文なら 409。
#[tokio::test]
async fn the_same_id_is_200_for_the_same_body_and_409_for_another() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let body = wait(SE1, 1, Some("作業中"));
    created(&app, "a-1", &body).await;
    let (status, answer) = put(&app, "a-1", &body).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(app.count("waits").await, 1);
    for change in [
        ("n", json!(2)),
        ("kind", json!("pm")),
        ("text", json!("別の字")),
        ("text", Value::Null),
        ("hand", json!(true)),
        ("changedAt", json!("2026-11-24T10:06:00Z")),
        ("sentAt", json!(at(60))),
    ] {
        conflict(&app, "a-1", &with(&body, &[change])).await;
    }
    assert_eq!(app.count("waits").await, 1);
}

/// 同じ id かは、by を引くより先に見る。
#[tokio::test]
async fn the_same_id_is_checked_before_by_is_resolved() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    created(&app, "a-1", &wait(SE1, 1, Some("作業中"))).await;
    conflict(&app, "a-1", &wait("claude.session:none", 1, Some("作業中"))).await;
}

/// by は出し手の中の鍵だけで引き、引けなければ 400。行は足さない。
#[tokio::test]
async fn by_is_resolved_by_the_issuers_key_only_and_unknown_is_400() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let message = invalid(&app, "a-1", &wait("claude.session:none", 1, None)).await;
    assert!(message.contains("claude.session:none"), "{message}");
    invalid(
        &app,
        "a-2",
        &with(&wait(SE1, 1, None), &[("issuer", json!("other"))]),
    )
    .await;
    assert_eq!(app.count("waits").await, 0);
}

/// 同じセッションの同じ n が別の id で在れば 409（前の行はそのまま）。ほかのセッションの同じ n は受ける。
#[tokio::test]
async fn the_same_n_of_a_session_under_another_id_is_409() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    app.register(&ai("se", "s-2")).await;
    created(&app, "a-1", &wait(SE1, 7, Some("前"))).await;
    let message = conflict(&app, "a-2", &wait(SE1, 7, Some("後"))).await;
    assert!(message.contains('7'), "{message}");
    created(&app, "a-3", &wait(SE2, 7, Some("後"))).await;
    let text: String = scalar(&app, "select text from waits where id = 'a-1'").await;
    assert_eq!(text, "前");
    assert_eq!(app.count("waits").await, 2);
}

/// 値の形は定義が見る: 種類の字・n は 1 から・字は 1〜256 字で制御文字なし（字の数は Unicode の字で数える）。
#[tokio::test]
async fn values_out_of_shape_are_400() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let body = wait(SE1, 1, Some("作業中"));
    for (i, change) in [
        ("kind", json!("sleep")),
        ("n", json!(0)),
        ("text", json!("")),
        ("text", json!("改行\nの字")),
        ("text", json!("あ".repeat(257))),
        ("hand", Value::Null),
        ("changedAt", Value::Null),
    ]
    .into_iter()
    .enumerate()
    {
        invalid(&app, &format!("a-{i}"), &with(&body, &[change])).await;
    }
    assert_eq!(app.count("waits").await, 0);
    created(
        &app,
        "a-256",
        &with(&body, &[("text", json!("あ".repeat(256)))]),
    )
    .await;
    created(
        &app,
        "a-emoji",
        &with(&body, &[("n", json!(2)), ("text", json!("待ち 🙂"))]),
    )
    .await;
}

/// 替えた時刻は、先の時刻でも断らない（送り直しが長く遅れて届くため）。送り手の時刻が 5 分を越えてずれれば clockSkew。
#[tokio::test]
async fn a_changed_at_in_the_future_is_accepted_and_a_late_resend_is_marked_skewed() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    created(
        &app,
        "a-future",
        &with(
            &wait(SE1, 1, None),
            &[("changedAt", json!("2199-01-01T00:00:00Z"))],
        ),
    )
    .await;
    let late = created(
        &app,
        "a-late",
        &with(&wait(SE1, 2, None), &[("sentAt", json!(at(-3600)))]),
    )
    .await;
    assert_eq!(late["clockSkew"], true, "{late}");
}

/// 受けた時刻は、どの表の最新より前にならない（ほかの表と同じ時計）。待ちの表の最新も、ほかの表の時計に入る。
#[tokio::test]
async fn received_at_never_goes_backwards_across_the_tables() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    app.event_at(
        "e-future",
        &se1,
        "reported_in",
        "{}",
        "2099-01-01T00:00:00.000Z",
    )
    .await;
    created(&app, "a-1", &wait(SE1, 1, None)).await;
    let received: String = scalar(&app, "select received_at from waits where id = 'a-1'").await;
    assert!(
        received.as_str() >= "2099-01-01T00:00:00.000Z" && received.len() == 24,
        "{received}"
    );
    app.execute(&format!(
        "insert into waits(id, issuer, session_id, n, kind, text, hand, changed_at, sent_at, received_at, clock_skew, body_hash)
         values('a-far', 'tpm', '{se1}', 9, 'work', null, 0, '2026-11-24T10:00:00.000Z', '2199-01-01T00:00:00.000Z',
                '2199-01-01T00:00:00.000Z', 0, 'x')"
    ))
    .await;
    let (status, _, answer) = app.put("/api/events/e-1", &event(SE1, "reported_in")).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    let received: String = scalar(&app, "select received_at from events where id = 'e-1'").await;
    assert!(
        received.as_str() >= "2199-01-01T00:00:00.000Z",
        "{received}"
    );
}

/// 待ちの表は足すだけ（書き替え・消しを断る）。
#[tokio::test]
async fn the_waits_table_is_append_only() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    created(&app, "a-1", &wait(SE1, 1, Some("作業中"))).await;
    for sql in ["update waits set text = 'x'", "delete from waits"] {
        let e = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(app.db.write())
            .await
            .expect_err(sql);
        assert!(e.to_string().contains("append-only: waits"), "{sql}: {e}");
    }
}

// --- ListSessions の include=wait ---

/// include を付けなければ、行に待ちの欄が無い（前のバージョンの答えと同じ）。
#[tokio::test]
async fn without_include_the_rows_have_no_wait_fields() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    created(&app, "a-1", &wait(SE1, 1, Some("作業中"))).await;
    app.tool_event_at("s-1", 1, "2026-11-24T10:06:00.000Z", &castlist::db::now())
        .await;
    let rows = listed(&app, "").await;
    let r = row(&rows, &se1);
    assert!(r.get("wait").is_none(), "{r}");
    assert!(r.get("lastActiveAt").is_none(), "{r}");
}

/// include=wait の行は、n のいちばん大きい待ちを持つ（受けた順ではない）。送り直しで古い待ちが後から届いても前に戻らない。
#[tokio::test]
async fn include_wait_gives_the_wait_with_the_largest_n() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    let se2 = id(&app.register(&ai("se", "s-2")).await);
    created(
        &app,
        "a-2",
        &with(
            &wait(SE1, 2, Some("後の待ち")),
            &[("kind", json!("pm")), ("hand", json!(true))],
        ),
    )
    .await;
    created(&app, "a-1", &wait(SE1, 1, Some("前の待ち"))).await;
    created(&app, "a-9", &wait(SE2, 1, None)).await;
    let rows = listed(&app, "&include=wait").await;
    let w = &row(&rows, &se1)["wait"];
    assert_eq!(w["kind"], "pm", "{w}");
    assert_eq!(w["text"], "後の待ち", "{w}");
    assert_eq!(w["hand"], true, "{w}");
    assert_eq!(w["changedAt"], T1, "{w}");
    assert_eq!(w["skewed"], false, "{w}");
    // 種類だけの待ちは、text の欄が無い。
    let w2 = &row(&rows, &se2)["wait"];
    assert_eq!(w2["kind"], "work", "{w2}");
    assert!(w2.get("text").is_none(), "{w2}");
}

/// 待ちの無いセッションは wait の欄が無く、道具の呼びの無いセッションは lastActiveAt の欄が無い。
#[tokio::test]
async fn include_wait_leaves_out_the_fields_a_session_does_not_have() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    let rows = listed(&app, "&include=wait").await;
    let r = row(&rows, &se1);
    assert!(r.get("wait").is_none(), "{r}");
    assert!(r.get("lastActiveAt").is_none(), "{r}");
}

/// lastActiveAt は、鍵の claude.session の道具の呼び（kind が tool）の最後の at。API の呼び（request）は数えない。
#[tokio::test]
async fn last_active_at_is_the_latest_tool_call_and_ignores_requests() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    let se2 = id(&app.register(&ai("se", "s-2")).await);
    let now = castlist::db::now();
    app.tool_event_at("s-1", 1, "2026-11-24T10:06:00.000Z", &now)
        .await;
    app.tool_event_at("s-1", 2, "2026-11-24T10:07:30.500Z", &now)
        .await;
    app.tool_event_at("s-2", 1, "2026-11-24T09:00:00.000Z", &now)
        .await;
    app.execute(&format!(
        "insert into tool_events(claude_session_id, event_seq, at, kind, tool, from_code, success, duration_ms, input_bytes,
                                 result_bytes, model, query_source, effort, speed, received_at)
         values('s-1', 3, '2026-11-24T10:09:00.000Z', 'request', null, null, null, 900, null, null, 'claude-opus-5-5',
                'main', null, null, '{now}')"
    ))
    .await;
    let rows = listed(&app, "&include=wait").await;
    assert_eq!(row(&rows, &se1)["lastActiveAt"], "2026-11-24T10:07:30.5Z");
    assert_eq!(row(&rows, &se2)["lastActiveAt"], "2026-11-24T09:00:00Z");
}

/// 道具の呼びは、その会話の id を鍵として初めに持ったセッションだけに当てる（道具の呼びの frame と同じ）。別の出し手が同じ値を後から
/// 鍵にしたセッションには、lastActiveAt が付かない（review-10 の指摘 1）。
#[tokio::test]
async fn last_active_at_goes_only_to_the_first_session_that_took_the_key() {
    let app = App::start().await;
    let first = id(&app.register(&ai("se", "s-1")).await);
    let mut other = ai("se", "s-1");
    other["issuer"] = json!("other");
    let later = id(&app.register(&other).await);
    app.tool_event_at("s-1", 1, "2026-11-24T10:06:00.000Z", &castlist::db::now())
        .await;
    let rows = listed(&app, "&include=wait").await;
    assert_eq!(row(&rows, &first)["lastActiveAt"], "2026-11-24T10:06:00Z");
    assert!(row(&rows, &later).get("lastActiveAt").is_none(), "{rows:?}");
    // 後のセッションだけのページでも付かない（ページの中で初めの鍵を探さない）。
    let (status, _, answer) = app
        .get("/api/sessions?binding=claude.session%3As-1&include=wait")
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let only = answer["sessions"].as_array().expect("sessions");
    assert_eq!(only.len(), 1, "{answer}");
    assert_eq!(only[0]["id"], later, "{answer}");
    assert!(only[0].get("lastActiveAt").is_none(), "{answer}");
}

/// 替えた時刻が受けた時刻より 5 分を越えて後なら skewed（送り手の時計が進んでいる。止まっている時間は分からない）。5 分ちょうどは立てない。
#[tokio::test]
async fn a_wait_changed_more_than_5_minutes_after_it_was_received_is_skewed() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    let se2 = id(&app.register(&ai("se", "s-2")).await);
    let rows_at = |session: &str, n: i64, changed: &str, received: &str| {
        format!(
            "insert into waits(id, issuer, session_id, n, kind, text, hand, changed_at, sent_at, received_at, clock_skew, body_hash)
             values('a-{session}-{n}', 'tpm', '{session}', {n}, 'work', null, 0, '{changed}', '{received}', '{received}', 0, 'x')"
        )
    };
    app.execute(&rows_at(
        &se1,
        1,
        "2026-11-24T10:05:00.000Z",
        "2026-11-24T10:00:00.000Z",
    ))
    .await;
    app.execute(&rows_at(
        &se2,
        1,
        "2026-11-24T10:05:00.001Z",
        "2026-11-24T10:00:00.000Z",
    ))
    .await;
    let rows = listed(&app, "&include=wait").await;
    assert_eq!(row(&rows, &se1)["wait"]["skewed"], false);
    assert_eq!(row(&rows, &se2)["wait"]["skewed"], true);
}

/// 知らない include の名は 400。
#[tokio::test]
async fn an_unknown_include_is_400() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let (status, headers, answer) = app
        .get("/api/sessions?label=project%3Acastlist&include=labels")
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert_eq!(error_type(&headers), "ValidationException");
}

/// 系譜（GetSessionLineage）の点は、一覧の行と同じ形でも、待ちの欄を持たない（時系列の画面に待ちの字を出さない）。
#[tokio::test]
async fn the_lineage_nodes_have_no_wait_fields() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    created(&app, "a-1", &wait(SE1, 1, Some("作業中"))).await;
    app.tool_event_at("s-1", 1, "2026-11-24T10:06:00.000Z", &castlist::db::now())
        .await;
    let (status, _, answer) = app.get(&format!("/api/sessions/{se1}/lineage")).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let nodes = answer["nodes"].as_array().expect("nodes");
    assert!(!nodes.is_empty(), "{answer}");
    for node in nodes {
        assert!(node.get("wait").is_none(), "{node}");
        assert!(node.get("lastActiveAt").is_none(), "{node}");
    }
}

// --- 索引 ---

/// 書く口の SQL と、一覧のページに待ちと時刻を付ける SQL は、索引で引く（大きな表を端から読まない。ページの id の JSON だけは端から読む）。
#[tokio::test]
async fn the_wait_sql_uses_an_index_and_does_not_scan_a_big_table() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let mut sqls: Vec<(&str, String)> = LOOKUPS
        .iter()
        .filter(|(name, _)| name.starts_with("wait"))
        .map(|(name, sql)| (*name, (*sql).to_owned()))
        .collect();
    sqls.extend(
        plans()
            .into_iter()
            .filter(|(name, _)| ["session_waits", "session_last_active"].contains(name)),
    );
    let want = [
        ("wait", "sqlite_autoindex_waits_1"),
        ("wait_hash", "sqlite_autoindex_waits_1"),
        ("session_waits", "sqlite_autoindex_waits_2"),
        ("session_last_active", "sqlite_autoindex_tool_events_1"),
    ];
    let names: Vec<&str> = sqls.iter().map(|(name, _)| *name).collect();
    for (name, _) in want {
        assert!(names.contains(&name), "{name} が無い: {names:?}");
    }
    for (name, sql) in &sqls {
        let plan: Vec<(i64, i64, i64, String)> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!("explain query plan {sql}")))
                .fetch_all(app.db.read())
                .await
                .unwrap_or_else(|e| panic!("{name}: {e}\n{sql}"));
        let details: Vec<&str> = plan.iter().map(|row| row.3.as_str()).collect();
        let scans: Vec<&&str> = details
            .iter()
            .filter(|d| {
                d.strip_prefix("SCAN ")
                    .and_then(|rest| rest.split_whitespace().next())
                    .is_some_and(|target| target != "json_each")
            })
            .collect();
        assert!(scans.is_empty(), "{name} が端から読む: {details:?}\n{sql}");
        let index = want.iter().find(|(n, _)| n == name).map(|(_, i)| *i);
        if let Some(index) = index {
            assert!(
                details.iter().any(|d| d.contains(index)),
                "{name} が {index} を使わない: {details:?}"
            );
        }
    }
}
