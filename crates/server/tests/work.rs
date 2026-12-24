//! PutWork・ListWork（仕事の出来事）の振る舞い（処理より先に書く）。試験ごとに一時の DB を作り、Router を通して要求を送り、
//! DB の行を見る。受けた時刻を決めたい所だけ DB に直に置く。
mod common;

use axum::http::StatusCode;
use castlist::db::LOOKUPS;
use castlist::search::plans;
use common::sample::{member, ok};
use common::{App, SE1, SE2, ai, at, error_type, event, scalar};
use serde_json::{Value, json};

/// 起きた時刻（UTC の 2026-11-24 の 10 時台）。
const T1: &str = "2026-11-24T10:05:00Z";
/// 上の時刻を含む 1 日の窓。
const DAY: &str = "from=2026-11-24T00:00:00Z&to=2026-11-25T00:00:00Z";

/// 仕事の出来事の本文（出し手は tpm・課題は t-ytmq・送り手の時刻は今）。種類ごとの欄は付けない。
fn work(by: &str, kind: &str, occurred_at: &str) -> Value {
    json!({
        "issuer": "tpm",
        "by": by,
        "kind": kind,
        "occurredAt": occurred_at,
        "key": "t-ytmq",
        "sentAt": at(0),
    })
}

/// レビューの本文（答えは approve）。
fn review(by: &str, occurred_at: &str) -> Value {
    let mut body = work(by, "review", occurred_at);
    body["verdict"] = json!("approve");
    body
}

/// 件の本文（種類は reliability）。
fn incident(by: &str, occurred_at: &str) -> Value {
    let mut body = work(by, "incident", occurred_at);
    body["incidentType"] = json!("reliability");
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

/// 送り、状態と本文を返す。
async fn put(app: &App, id: &str, body: &Value) -> (StatusCode, Value) {
    let (status, _, answer) = app.put(&format!("/api/work/{id}"), body).await;
    (status, answer)
}

/// 送って 201 であることを見て、答えを返す。
async fn created(app: &App, id: &str, body: &Value) -> Value {
    let (status, answer) = put(app, id, body).await;
    assert_eq!(status, StatusCode::CREATED, "{id}: {body} {answer}");
    answer
}

/// 送って 400 の ValidationException であることを見て、message を返す。
async fn invalid(app: &App, id: &str, body: &Value) -> String {
    let (status, headers, answer) = app.put(&format!("/api/work/{id}"), body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body} {answer}");
    assert_eq!(error_type(&headers), "ValidationException", "{body}");
    answer["message"].as_str().unwrap_or_default().to_owned()
}

/// 送って 409 の Conflict であることを見る。
async fn conflict(app: &App, id: &str, body: &Value) {
    let (status, headers, answer) = app.put(&format!("/api/work/{id}"), body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body} {answer}");
    assert_eq!(error_type(&headers), "Conflict", "{body}");
    assert!(answer["message"].is_string(), "{answer}");
}

/// 読んで 400 の ValidationException であることを見て、message を返す。
async fn invalid_query(app: &App, uri: &str) -> String {
    let (status, headers, answer) = app.get(uri).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {answer}");
    assert_eq!(error_type(&headers), "ValidationException", "{uri}");
    answer["message"].as_str().unwrap_or_default().to_owned()
}

fn id(answer: &Value) -> String {
    answer["session"]["id"].as_str().expect("id").to_owned()
}

/// 答えの行の id（受けた順）。
fn ids(answer: &Value) -> Vec<&str> {
    answer["work"]
        .as_array()
        .unwrap_or_else(|| panic!("work が配列でない: {answer}"))
        .iter()
        .map(|row| row["id"].as_str().unwrap_or("?"))
        .collect()
}

// --- PutWork ---

#[tokio::test]
async fn a_new_review_is_201_and_the_stored_row_reads_back() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    let body = with(
        &review(SE1, T1),
        &[
            ("verdict", json!("concerns")),
            ("round", json!(2)),
            ("light", json!(true)),
            ("target", json!("https://github.com/o/r/pull/1")),
            ("targetKind", json!("pr")),
        ],
    );
    let (status, answer) = put(&app, "w-1", &body).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    assert_eq!(answer["id"], "w-1");
    assert_eq!(answer["sessionId"], se1.as_str());
    assert_eq!(answer["issuer"], "tpm");
    assert_eq!(answer["kind"], "review");
    assert_eq!(answer["occurredAt"], T1);
    assert_eq!(answer["key"], "t-ytmq");
    assert_eq!(answer["verdict"], "concerns");
    assert_eq!(answer["round"], 2);
    assert_eq!(answer["light"], true);
    assert_eq!(answer["target"], "https://github.com/o/r/pull/1");
    assert_eq!(answer["targetKind"], "pr");
    assert!(answer.get("incidentType").is_none(), "{answer}");
    assert!(answer.get("tags").is_none(), "{answer}");
    assert_eq!(answer["clockSkew"], false);
    assert!(
        answer["sentAt"].as_str().unwrap().ends_with('Z'),
        "{answer}"
    );
    assert!(
        answer["receivedAt"].as_str().unwrap().ends_with('Z'),
        "{answer}"
    );
    // 読む口の行は、書く口の答えと同じ形。
    let listed = ok(&app, &format!("/api/work?{DAY}")).await;
    assert_eq!(listed["work"], json!([answer]), "{listed}");
    assert_eq!(app.count("work").await, 1);
}

/// 種類ごとに、付けてよい欄だけを付けて足せる。付けなかった欄は、答えにも欄ごと無い。
#[tokio::test]
async fn each_kind_is_201_with_its_own_fields_and_absent_fields_stay_absent() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let done = created(&app, "w-done", &work(SE1, "done", T1)).await;
    for field in [
        "verdict",
        "round",
        "light",
        "target",
        "targetKind",
        "incidentType",
        "tags",
    ] {
        assert!(done.get(field).is_none(), "{field}: {done}");
    }
    let merged = created(
        &app,
        "w-merged",
        &with(
            &work(SE1, "merged", T1),
            &[("target", json!("https://github.com/o/r/pull/2"))],
        ),
    )
    .await;
    assert_eq!(merged["target"], "https://github.com/o/r/pull/2");
    assert!(merged.get("targetKind").is_none(), "{merged}");
    created(&app, "w-merged-bare", &work(SE1, "merged", T1)).await;
    let page = created(
        &app,
        "w-review-page",
        &with(
            &review(SE1, T1),
            &[
                ("verdict", json!("not-assessed")),
                ("target", json!("https://example.com/p")),
                ("targetKind", json!("page")),
                ("light", json!(false)),
            ],
        ),
    )
    .await;
    assert_eq!(page["verdict"], "not-assessed");
    assert_eq!(page["targetKind"], "page");
    assert_eq!(page["light"], false);
    assert!(page.get("round").is_none(), "{page}");
    let inc = created(
        &app,
        "w-incident",
        &with(
            &incident(SE1, T1),
            &[
                ("incidentType", json!("safety")),
                ("tags", json!(["guard", "ci"])),
            ],
        ),
    )
    .await;
    assert_eq!(inc["incidentType"], "safety");
    // 印の並びは、送られたまま。
    assert_eq!(inc["tags"], json!(["guard", "ci"]));
    let bare = created(&app, "w-incident-bare", &incident(SE1, T1)).await;
    assert!(bare.get("tags").is_none(), "{bare}");
    for verdict in ["approve", "concerns", "reject", "not-assessed"] {
        created(
            &app,
            &format!("w-v-{verdict}"),
            &with(&review(SE1, T1), &[("verdict", json!(verdict))]),
        )
        .await;
    }
    for kind in ["reliability", "safety", "efficiency"] {
        created(
            &app,
            &format!("w-i-{kind}"),
            &with(&incident(SE1, T1), &[("incidentType", json!(kind))]),
        )
        .await;
    }
    // 読む口の行も、書く口の答えと同じ形。
    let listed = ok(&app, &format!("/api/work?{DAY}")).await;
    for answer in [done, merged, page, inc, bare] {
        let row = listed["work"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == answer["id"]);
        assert_eq!(row, Some(&answer), "{listed}");
    }
}

#[tokio::test]
async fn the_same_id_and_the_same_body_again_is_200_and_the_row_stays_one() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let body = with(
        &incident(SE1, T1),
        &[
            ("tags", json!(["a", "b"])),
            ("sentAt", json!("2099-01-01T00:00:00Z")),
        ],
    );
    let (status, first) = put(&app, "w-1", &body).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let (status, again) = put(&app, "w-1", &body).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again, first);
    // 同じ時刻の違う書き方は、同じ本文。
    let same = with(
        &body,
        &[
            ("sentAt", json!("2099-01-01T00:00:00.000Z")),
            ("occurredAt", json!("2026-11-24T10:05:00.000Z")),
        ],
    );
    let (status, answer) = put(&app, "w-1", &same).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer, first);
    assert_eq!(app.count("work").await, 1);
}

#[tokio::test]
async fn the_same_id_with_a_different_body_is_409_and_the_old_row_stays() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    app.register(&ai("se", "s-2")).await;
    let body = with(
        &review(SE1, T1),
        &[
            ("round", json!(1)),
            ("light", json!(false)),
            ("target", json!("https://example.com/p")),
            ("targetKind", json!("page")),
            ("sentAt", json!("2099-01-01T00:00:00Z")),
        ],
    );
    let (_, first) = put(&app, "w-1", &body).await;
    for (field, value) in [
        ("issuer", json!("other")),
        ("by", json!(SE2)),
        ("occurredAt", json!("2026-11-24T10:05:01Z")),
        ("key", json!("t-other")),
        ("verdict", json!("reject")),
        ("round", json!(2)),
        ("round", Value::Null),
        ("light", json!(true)),
        ("light", Value::Null),
        ("target", json!("https://example.com/q")),
        ("targetKind", json!("pr")),
        ("targetKind", Value::Null),
        ("sentAt", json!("2099-01-01T00:00:01Z")),
    ] {
        conflict(&app, "w-1", &with(&body, &[(field, value)])).await;
    }
    // 種類を替えた本文も 409（種類の決まりは守った本文）。
    conflict(&app, "w-1", &work(SE1, "done", T1)).await;
    let verdict: String = scalar(&app, "select verdict from work where id = 'w-1'").await;
    assert_eq!(verdict, "approve", "前の行はそのまま");
    assert_eq!(app.count("work").await, 1);
    let (status, again) = put(&app, "w-1", &body).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again, first);
    // 印の中身と並びも、本文のうち。
    let tagged = with(&incident(SE1, T1), &[("tags", json!(["a", "b"]))]);
    created(&app, "w-2", &tagged).await;
    for tags in [json!(["b", "a"]), json!(["a"]), json!(["a", "b", "c"])] {
        conflict(&app, "w-2", &with(&tagged, &[("tags", tags)])).await;
    }
    conflict(
        &app,
        "w-2",
        &with(&tagged, &[("incidentType", json!("efficiency"))]),
    )
    .await;
}

/// 同じ id かは、by を引くより先に見る。
#[tokio::test]
async fn the_same_id_is_checked_before_by_is_resolved() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    created(&app, "w-1", &work(SE1, "done", T1)).await;
    conflict(&app, "w-1", &work("claude.session:none", "done", T1)).await;
}

/// PutUsage と同じ: by は出し手の中の鍵だけで引き、引けなければ 400。
#[tokio::test]
async fn by_is_resolved_by_the_issuers_key_only_and_unknown_is_400() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let message = invalid(&app, "w-1", &work("claude.session:none", "done", T1)).await;
    assert!(message.contains("claude.session:none"), "{message}");
    invalid(
        &app,
        "w-2",
        &with(&work(SE1, "done", T1), &[("issuer", json!("other"))]),
    )
    .await;
    assert_eq!(app.count("work").await, 0);
}

/// 種類ごとの欄の決まり: 要る欄が無い・付けない欄が在る、は 400（訳に欄の名）。行は足さない。
#[tokio::test]
async fn fields_that_do_not_fit_the_kind_are_400() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let cases: Vec<(&str, Value, &str)> = vec![
        // verdict は review に要り、ほかには付けない。
        (
            "review-no-verdict",
            with(&review(SE1, T1), &[("verdict", Value::Null)]),
            "verdict",
        ),
        (
            "done-verdict",
            with(&work(SE1, "done", T1), &[("verdict", json!("approve"))]),
            "verdict",
        ),
        (
            "incident-verdict",
            with(&incident(SE1, T1), &[("verdict", json!("approve"))]),
            "verdict",
        ),
        // round・light は review だけ。
        (
            "merged-round",
            with(&work(SE1, "merged", T1), &[("round", json!(1))]),
            "round",
        ),
        (
            "done-light",
            with(&work(SE1, "done", T1), &[("light", json!(false))]),
            "light",
        ),
        // target は review・merged だけ。targetKind は target と一緒にだけ。
        (
            "done-target",
            with(
                &work(SE1, "done", T1),
                &[("target", json!("https://example.com"))],
            ),
            "target",
        ),
        (
            "incident-target",
            with(
                &incident(SE1, T1),
                &[("target", json!("https://example.com"))],
            ),
            "target",
        ),
        (
            "review-target-kind-alone",
            with(&review(SE1, T1), &[("targetKind", json!("pr"))]),
            "targetKind",
        ),
        (
            "done-target-kind",
            with(&work(SE1, "done", T1), &[("targetKind", json!("page"))]),
            "targetKind",
        ),
        // incidentType は incident に要り、ほかには付けない。tags は incident だけ。
        (
            "incident-no-type",
            with(&incident(SE1, T1), &[("incidentType", Value::Null)]),
            "incidentType",
        ),
        (
            "review-incident-type",
            with(&review(SE1, T1), &[("incidentType", json!("safety"))]),
            "incidentType",
        ),
        (
            "merged-tags",
            with(&work(SE1, "merged", T1), &[("tags", json!(["x"]))]),
            "tags",
        ),
    ];
    for (wid, body, field) in &cases {
        let message = invalid(&app, wid, body).await;
        assert!(message.contains(field), "{wid}: {message}");
    }
    assert_eq!(app.count("work").await, 0);
    // 決まった字の外・範囲の外は、生成した層の 400。
    for (wid, body) in [
        ("bad-kind", work(SE1, "started", T1)),
        (
            "bad-verdict",
            with(&review(SE1, T1), &[("verdict", json!("ok"))]),
        ),
        (
            "bad-target-kind",
            with(
                &review(SE1, T1),
                &[
                    ("target", json!("https://example.com")),
                    ("targetKind", json!("url")),
                ],
            ),
        ),
        (
            "bad-incident-type",
            with(&incident(SE1, T1), &[("incidentType", json!("speed"))]),
        ),
        ("round-0", with(&review(SE1, T1), &[("round", json!(0))])),
        (
            "tags-empty",
            with(&incident(SE1, T1), &[("tags", json!([]))]),
        ),
        (
            "tags-blank",
            with(&incident(SE1, T1), &[("tags", json!([""]))]),
        ),
        (
            "key-empty",
            with(&work(SE1, "done", T1), &[("key", json!(""))]),
        ),
        (
            "no-key",
            with(&work(SE1, "done", T1), &[("key", Value::Null)]),
        ),
        (
            "no-occurred-at",
            with(&work(SE1, "done", T1), &[("occurredAt", Value::Null)]),
        ),
    ] {
        let (status, _, answer) = app.put(&format!("/api/work/{wid}"), &body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{wid}: {answer}");
    }
    assert_eq!(app.count("work").await, 0);
    // 種類の決まりは、同じ id かを見るより先に見る（決まりを破る本文は、id が在っても 400）。
    created(&app, "w-1", &work(SE1, "done", T1)).await;
    invalid(
        &app,
        "w-1",
        &with(&work(SE1, "done", T1), &[("verdict", json!("approve"))]),
    )
    .await;
}

/// 起きた時刻が、受けた時刻より 5 分を越えて後なら 400。5 分までは受ける（送り手の時計のずれ）。前の時刻は、どれだけ前でも受ける。
#[tokio::test]
async fn an_occurred_at_more_than_5_minutes_after_the_received_time_is_400() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let message = invalid(&app, "w-future", &work(SE1, "done", &at(330))).await;
    assert!(message.contains("occurredAt"), "{message}");
    assert!(message.contains('5'), "{message}");
    invalid(&app, "w-far", &work(SE1, "done", "2199-01-01T00:00:00Z")).await;
    assert_eq!(app.count("work").await, 0);
    created(&app, "w-soon", &work(SE1, "done", &at(240))).await;
    created(&app, "w-old", &work(SE1, "done", "2000-01-01T00:00:00Z")).await;
}

/// 受けた時刻は、どの表の最新より前にならない（ほかの表と同じ時計）。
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
    let answer = created(&app, "w-1", &work(SE1, "done", T1)).await;
    let received: String = scalar(&app, "select received_at from work where id = 'w-1'").await;
    assert!(
        received.as_str() >= "2099-01-01T00:00:00.000Z" && received.len() == 24,
        "{received}"
    );
    // 送り手の時刻（今）とは 5 分より離れているので、時計のずれの印が立つ。
    assert_eq!(answer["clockSkew"], true, "{answer}");
    // この表の最新が先の時刻なら、後の出来事も、それより前にならない。
    app.work_at(
        "w-far",
        &se1,
        "2026-11-24T10:00:00.000Z",
        "2199-01-01T00:00:00.000Z",
    )
    .await;
    let (status, _, answer) = app.put("/api/events/e-1", &event(SE1, "reported_in")).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    let received: String = scalar(&app, "select received_at from events where id = 'e-1'").await;
    assert!(
        received.as_str() >= "2199-01-01T00:00:00.000Z",
        "{received}"
    );
}

/// 500 の InternalError で、中の誤りの字（`leak` を含む物）を出さないことを見る。
fn internal_error(
    (status, headers, answer): (StatusCode, axum::http::HeaderMap, Value),
    leak: &str,
) {
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{answer}");
    assert_eq!(error_type(&headers), "InternalError");
    let message = answer["message"].as_str().unwrap_or_default();
    assert!(!message.is_empty(), "{answer}");
    assert!(!message.contains(leak), "中の誤りの字が出ている: {message}");
}

/// 答えの形に直せない行と、DB の誤り（混んでいる以外）は、500 の InternalError で、決まった字を返す。
#[tokio::test]
async fn a_row_that_cannot_be_converted_and_a_db_error_are_500_with_a_fixed_message() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    app.work_at("w-bad", &se1, "2026-11-24T10:00:00.000Z", "not-a-time")
        .await;
    internal_error(app.get(&format!("/api/work?{DAY}")).await, "not-a-time");
    app.execute("alter table work rename to work_gone").await;
    internal_error(
        app.put("/api/work/w-1", &work(SE1, "done", T1)).await,
        "work",
    );
    internal_error(app.get(&format!("/api/work?{DAY}")).await, "work");
}

// --- ListWork ---

/// 窓は起きた時刻（occurredAt）で切る: `from <= occurredAt < to`。
#[tokio::test]
async fn the_window_includes_from_and_excludes_to() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    for (wid, occurred_at) in [
        ("w-before", "2026-11-24T09:59:59.999Z"),
        ("w-from", "2026-11-24T10:00:00Z"),
        ("w-last", "2026-11-24T11:59:59.999Z"),
        ("w-to", "2026-11-24T12:00:00Z"),
    ] {
        created(&app, wid, &work(SE1, "done", occurred_at)).await;
    }
    let answer = ok(
        &app,
        "/api/work?from=2026-11-24T10:00:00Z&to=2026-11-24T12:00:00Z",
    )
    .await;
    assert_eq!(ids(&answer), ["w-from", "w-last"], "{answer}");
    assert!(answer.get("nextToken").is_none(), "{answer}");
    // 隣り合う窓は、重ならず、抜けも無い。
    let answer = ok(
        &app,
        "/api/work?from=2026-11-24T12:00:00Z&to=2026-11-24T13:00:00Z",
    )
    .await;
    assert_eq!(ids(&answer), ["w-to"], "{answer}");
    // 窓は、受けた時刻でも送り手の時刻でもなく、起きた時刻で切る（どの行も、今受けた）。
    let answer = ok(
        &app,
        &format!("/api/work?from={}&to={}", at(-3600), at(3600)),
    )
    .await;
    assert!(ids(&answer).is_empty(), "{answer}");
    // 空の窓は空の答え。
    let answer = ok(
        &app,
        "/api/work?from=2026-11-24T10:00:00Z&to=2026-11-24T10:00:00Z",
    )
    .await;
    assert!(ids(&answer).is_empty(), "{answer}");
    assert_eq!(answer["sessions"], json!([]), "{answer}");
}

#[tokio::test]
async fn from_and_to_are_required_and_the_window_is_31_days_at_most() {
    let app = App::start().await;
    for uri in [
        "/api/work",
        "/api/work?from=2026-11-24T00:00:00Z",
        "/api/work?to=2026-11-25T00:00:00Z",
    ] {
        invalid_query(&app, uri).await;
    }
    // ちょうど 31 日は受け、1 ミリ秒でも越えれば断る。
    ok(
        &app,
        "/api/work?from=2026-11-01T00:00:00Z&to=2026-12-02T00:00:00Z",
    )
    .await;
    let message = invalid_query(
        &app,
        "/api/work?from=2026-11-01T00:00:00Z&to=2026-12-02T00:00:00.001Z",
    )
    .await;
    assert!(message.contains("31"), "{message}");
    // 形の違う値。
    for uri in [
        format!("/api/work?{DAY}&maxResults=0"),
        format!("/api/work?{DAY}&maxResults=1001"),
        format!("/api/work?{DAY}&sessionId=se.1"),
        format!("/api/work?{DAY}&label=project"),
        format!("/api/work?{DAY}&kind=started"),
        "/api/work?from=noon&to=2026-11-25T00:00:00Z".to_owned(),
    ] {
        let (status, _, answer) = app.get(&uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {answer}");
    }
}

/// 見本: 3 つのセッション（a と b は software-engineer、c は auditor）の行。受けた順は a・b・a・c で、種類は review・done・merged・incident。
async fn members() -> (App, [String; 3]) {
    let app = App::start().await;
    let a = id(&app
        .register(&member("se", "s-a", "software-engineer", "workspace:1"))
        .await);
    let b = id(&app
        .register(&member("se", "s-b", "software-engineer", "workspace:2"))
        .await);
    let c = id(&app
        .register(&member("auditor", "s-c", "auditor", "workspace:3"))
        .await);
    for (wid, session, kind) in [
        ("w-a1", "s-a", "review"),
        ("w-b1", "s-b", "done"),
        ("w-a2", "s-a", "merged"),
        ("w-c1", "s-c", "incident"),
    ] {
        let by = format!("claude.session:{session}");
        let body = match kind {
            "review" => review(&by, T1),
            "incident" => incident(&by, T1),
            kind => work(&by, kind, T1),
        };
        created(&app, wid, &body).await;
    }
    (app, [a, b, c])
}

#[tokio::test]
async fn rows_are_narrowed_by_labels_the_session_and_the_kind() {
    let (app, [a, b, c]) = members().await;
    let all = ok(&app, &format!("/api/work?{DAY}")).await;
    assert_eq!(ids(&all), ["w-a1", "w-b1", "w-a2", "w-c1"], "{all}");
    // ラベルは ListSessions の label と同じ書き方（鍵:値）で、重ねれば、どれも持つセッションの行。
    let answer = ok(
        &app,
        &format!("/api/work?{DAY}&label=tpm.role:software-engineer"),
    )
    .await;
    assert_eq!(ids(&answer), ["w-a1", "w-b1", "w-a2"], "{answer}");
    let answer = ok(
        &app,
        &format!("/api/work?{DAY}&label=project:castlist&label=tpm.role:auditor"),
    )
    .await;
    assert_eq!(ids(&answer), ["w-c1"], "{answer}");
    assert_eq!(answer["work"][0]["sessionId"], c.as_str());
    let answer = ok(&app, &format!("/api/work?{DAY}&label=tpm.role:devops")).await;
    assert!(ids(&answer).is_empty(), "{answer}");
    // セッションの id。
    let answer = ok(&app, &format!("/api/work?{DAY}&sessionId={a}")).await;
    assert_eq!(ids(&answer), ["w-a1", "w-a2"], "{answer}");
    // 種類。
    for (kind, want) in [
        ("review", "w-a1"),
        ("done", "w-b1"),
        ("merged", "w-a2"),
        ("incident", "w-c1"),
    ] {
        let answer = ok(&app, &format!("/api/work?{DAY}&kind={kind}")).await;
        assert_eq!(ids(&answer), [want], "{kind}: {answer}");
    }
    // どれも付ければ AND。
    let answer = ok(
        &app,
        &format!("/api/work?{DAY}&sessionId={a}&kind=merged&label=tpm.role:software-engineer"),
    )
    .await;
    assert_eq!(ids(&answer), ["w-a2"], "{answer}");
    let answer = ok(&app, &format!("/api/work?{DAY}&sessionId={b}&kind=review")).await;
    assert!(ids(&answer).is_empty(), "{answer}");
    let answer = ok(
        &app,
        &format!("/api/work?{DAY}&sessionId={b}&label=tpm.role:auditor"),
    )
    .await;
    assert!(ids(&answer).is_empty(), "{answer}");
    // 形は正しいが、どのセッションでもない id は、空の答え。
    let answer = ok(
        &app,
        &format!("/api/work?{DAY}&sessionId=019abcde-0000-7000-8000-00000000ffff"),
    )
    .await;
    assert!(ids(&answer).is_empty(), "{answer}");
}

/// 答えの sessions は、そのページに出てきたセッションを 1 度ずつ（行に初めて出た順。id・名・ラベル）。
#[tokio::test]
async fn the_answer_has_each_session_of_the_page_once() {
    let (app, [a, b, c]) = members().await;
    let all = ok(&app, &format!("/api/work?{DAY}")).await;
    let labels =
        |role: &str| json!({ "project": "castlist", "tpm.key": "t-23zs", "tpm.role": role });
    assert_eq!(
        all["sessions"],
        json!([
            { "id": a, "name": "se.1", "labels": labels("software-engineer") },
            { "id": b, "name": "se.2", "labels": labels("software-engineer") },
            { "id": c, "name": "auditor.1", "labels": labels("auditor") },
        ]),
        "{all}"
    );
    // ページに出てこないセッションは入らない。
    let page = ok(&app, &format!("/api/work?{DAY}&maxResults=1")).await;
    assert_eq!(ids(&page), ["w-a1"]);
    assert_eq!(
        page["sessions"],
        json!([{ "id": a, "name": "se.1", "labels": labels("software-engineer") }]),
        "{page}"
    );
    let answer = ok(&app, &format!("/api/work?{DAY}&sessionId={a}")).await;
    assert_eq!(
        answer["sessions"].as_array().map(Vec::len),
        Some(1),
        "{answer}"
    );
}

#[tokio::test]
async fn max_results_and_next_token_walk_the_pages_in_the_order_received() {
    let (app, [a, ..]) = members().await;
    let path = format!("/api/work?{DAY}&maxResults=3");
    let first = ok(&app, &path).await;
    assert_eq!(ids(&first), ["w-a1", "w-b1", "w-a2"], "{first}");
    let token = first["nextToken"].as_str().expect("nextToken").to_owned();
    // 辿る間に足された行は、後ろに続く。
    created(&app, "w-late", &work("claude.session:s-b", "done", T1)).await;
    let second = ok(&app, &format!("{path}&nextToken={token}")).await;
    assert_eq!(ids(&second), ["w-c1", "w-late"], "{second}");
    assert!(second.get("nextToken").is_none(), "{second}");
    // ちょうど 1 ページで終わる時は、nextToken が無い。
    let exact = ok(&app, &format!("/api/work?{DAY}&maxResults=5")).await;
    assert_eq!(ids(&exact).len(), 5);
    assert!(exact.get("nextToken").is_none(), "{exact}");
    // 崩れた印と、ほかの検索の印は 400。
    app.usage_at("u-1", &a, "2026-11-24T10:00:00.000Z", &castlist::db::now())
        .await;
    app.usage_at("u-2", &a, "2026-11-24T10:00:00.000Z", &castlist::db::now())
        .await;
    let usage = ok(&app, &format!("/api/usage?{DAY}&maxResults=1")).await;
    let usage = usage["nextToken"].as_str().expect("nextToken");
    for uri in [
        format!("/api/work?{DAY}&nextToken={usage}"),
        format!("/api/work?{DAY}&nextToken=garbage"),
    ] {
        let message = invalid_query(&app, &uri).await;
        assert!(message.contains("nextToken"), "{uri}: {message}");
    }
    // 仕事の出来事の印を、ほかの検索に渡しても 400。
    let message = invalid_query(&app, &format!("/api/usage?{DAY}&nextToken={token}")).await;
    assert!(message.contains("nextToken"), "{message}");
    let message = invalid_query(&app, &format!("/api/events?nextToken={token}")).await;
    assert!(message.contains("nextToken"), "{message}");
}

#[tokio::test]
async fn the_next_token_of_work_names_the_work_search() {
    let (app, [a, ..]) = members().await;
    let first = ok(&app, &format!("/api/work?{DAY}&maxResults=1")).await;
    let token = first["nextToken"].as_str().expect("nextToken");
    let message = invalid_query(&app, &format!("/api/usage?{DAY}&nextToken={token}")).await;
    assert_eq!(
        message, "nextToken が読めない（使用量の検索の nextToken ではない）",
        "{message}"
    );
    for uid in ["u-1", "u-2"] {
        app.usage_at(uid, &a, "2026-11-24T10:00:00.000Z", &castlist::db::now())
            .await;
    }
    let usage = ok(&app, &format!("/api/usage?{DAY}&maxResults=1")).await;
    let usage = usage["nextToken"].as_str().expect("nextToken");
    let message = invalid_query(&app, &format!("/api/work?{DAY}&nextToken={usage}")).await;
    assert_eq!(
        message, "nextToken が読めない（仕事の出来事の検索の nextToken ではない）",
        "{message}"
    );
}

#[tokio::test]
async fn max_results_defaults_to_100() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    let now = castlist::db::now();
    for i in 0..101 {
        app.work_at(&format!("w-{i:03}"), &se1, "2026-11-24T10:00:00.000Z", &now)
            .await;
    }
    let answer = ok(&app, &format!("/api/work?{DAY}")).await;
    assert_eq!(ids(&answer).len(), 100, "{answer}");
    let token = answer["nextToken"].as_str().expect("nextToken");
    let rest = ok(&app, &format!("/api/work?{DAY}&nextToken={token}")).await;
    assert_eq!(ids(&rest), ["w-100"], "{rest}");
}

/// 軽い読みの接続（ListUsage と同じ側）が塞がっていれば 503、重い読みの接続が塞がっていても答える。
#[tokio::test]
async fn the_list_uses_the_light_read_connections() {
    let app = App::start().await;
    let uri = format!("/api/work?{DAY}");
    let mut heavy = Vec::new();
    for _ in 0..castlist::db::HEAVY_READS {
        heavy.push(app.db.heavy().acquire().await.expect("重い読みの接続"));
    }
    ok(&app, &uri).await;
    drop(heavy);
    let mut held = Vec::new();
    for _ in 0..castlist::db::READS {
        held.push(app.db.read().acquire().await.expect("読む接続"));
    }
    let (status, headers, answer) = app.get(&uri).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{answer}");
    assert_eq!(error_type(&headers), "Unavailable");
    drop(held);
    ok(&app, &uri).await;
}

// --- DB の決まり（足すだけ・外のキー・trigger の一覧は tests/db.rs、移行の file は tests/migrations.rs） ---

/// work の表の列（seq のほか）。
const COLUMNS: [&str; 17] = [
    "id",
    "issuer",
    "session_id",
    "kind",
    "occurred_at",
    "key",
    "verdict",
    "round",
    "light",
    "target",
    "target_kind",
    "incident_type",
    "tags",
    "sent_at",
    "received_at",
    "clock_skew",
    "body_hash",
];

/// 表の CHECK: 決まった字・範囲と、種類ごとの欄の決まり（API が見る物を、表も断る）。
#[tokio::test]
async fn the_table_refuses_values_and_fields_that_do_not_fit_the_kind() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    created(
        &app,
        "w-review",
        &with(
            &review(SE1, T1),
            &[
                ("round", json!(1)),
                ("light", json!(true)),
                ("target", json!("https://example.com")),
                ("targetKind", json!("pr")),
            ],
        ),
    )
    .await;
    created(
        &app,
        "w-incident",
        &with(&incident(SE1, T1), &[("tags", json!(["x"]))]),
    )
    .await;
    // `from` の行の写しを、列だけ替えて足す SQL（id は w-bad）。
    let insert = |from: &str, changes: &[(&str, &str)]| {
        let values: Vec<&str> = COLUMNS
            .iter()
            .map(|c| match changes.iter().find(|(name, _)| name == c) {
                Some((_, value)) => *value,
                None if *c == "id" => "'w-bad'",
                None => c,
            })
            .collect();
        format!(
            "insert into work({}) select {} from work where id = '{from}'",
            COLUMNS.join(", "),
            values.join(", ")
        )
    };
    for (from, changes) in [
        ("w-review", vec![("kind", "'started'")]),
        ("w-review", vec![("verdict", "'ok'")]),
        ("w-review", vec![("verdict", "null")]),
        ("w-review", vec![("round", "0")]),
        ("w-review", vec![("light", "2")]),
        ("w-review", vec![("target_kind", "'url'")]),
        ("w-review", vec![("target", "null")]),
        ("w-review", vec![("target", "''")]),
        ("w-review", vec![("key", "''")]),
        ("w-review", vec![("incident_type", "'safety'")]),
        ("w-review", vec![("tags", "'[\"x\"]'")]),
        ("w-review", vec![("clock_skew", "2")]),
        ("w-review", vec![("kind", "'done'")]),
        (
            "w-review",
            vec![("kind", "'merged'"), ("verdict", "null"), ("round", "null")],
        ),
        (
            "w-review",
            vec![
                ("kind", "'merged'"),
                ("verdict", "null"),
                ("round", "null"),
                ("light", "null"),
                ("target_kind", "null"),
                ("target", "null"),
                ("tags", "'[]'"),
            ],
        ),
        ("w-incident", vec![("incident_type", "'speed'")]),
        ("w-incident", vec![("incident_type", "null")]),
        ("w-incident", vec![("tags", "'{}'")]),
        ("w-incident", vec![("tags", "'not json'")]),
        ("w-incident", vec![("verdict", "'approve'")]),
        ("w-incident", vec![("target", "'https://example.com'")]),
    ] {
        let sql = insert(from, &changes);
        let refused = sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .execute(app.db.write())
            .await
            .expect_err(&format!("断らない: {changes:?}\n{sql}"));
        assert!(
            refused.to_string().contains("CHECK"),
            "{changes:?}: {refused}"
        );
    }
    // 同じ id は 2 度足せない。
    let refused = sqlx::query(sqlx::AssertSqlSafe(insert("w-review", &[("id", "id")])))
        .execute(app.db.write())
        .await
        .expect_err("同じ id を足せた");
    assert!(refused.to_string().contains("UNIQUE"), "{refused}");
    assert_eq!(app.count("work").await, 2);
}

// --- 索引 ---

/// 書く口と読む口の SQL は、索引で引く（大きな表を端から読まない）。
#[tokio::test]
async fn the_work_sql_uses_an_index_and_does_not_scan_a_big_table() {
    let (app, _) = members().await;
    let mut sqls: Vec<(&str, String)> = LOOKUPS
        .iter()
        .filter(|(name, _)| name.starts_with("work"))
        .map(|(name, sql)| (*name, (*sql).to_owned()))
        .collect();
    sqls.extend(
        plans()
            .into_iter()
            .filter(|(name, _)| name.starts_with("work")),
    );
    let names: Vec<&str> = sqls.iter().map(|(name, _)| *name).collect();
    // 名と、その SQL が使うはずの索引（無ければ、端から読まないことだけを見る）。
    let want = [
        ("work", Some("sqlite_autoindex_work_1")),
        ("work_hash", Some("sqlite_autoindex_work_1")),
        ("work_window", Some("work_occurred")),
        ("work_session", None),
        ("work_kind", Some("work_occurred")),
        // ラベルで絞る時も、窓の索引で引く（広いラベルのセッションの行を、初めから全部辿らない）。
        ("work_labels", Some("work_occurred")),
        ("work_all", None),
    ];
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
        // tests/db.rs と同じ: 端から読んでよいのは、小さな master と JSON の配列だけ。
        let scans: Vec<&&str> = details
            .iter()
            .filter(|d| {
                d.strip_prefix("SCAN ")
                    .and_then(|rest| rest.split_whitespace().next())
                    .is_some_and(|target| {
                        !["models", "efforts", "json_each", "CONSTANT"].contains(&target)
                    })
            })
            .collect();
        assert!(scans.is_empty(), "{name} が端から読む: {details:?}\n{sql}");
        if let Some((_, Some(index))) = want.iter().find(|(n, _)| n == name) {
            assert!(
                details.iter().any(|d| d.contains(index)),
                "{name} が索引 {index} を使わない: {details:?}\n{sql}"
            );
        }
    }
}
