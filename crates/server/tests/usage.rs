//! PutUsage・ListUsage（セッションごとのトークンの使用量）の振る舞い（処理より先に書く）。試験ごとに一時の DB を作り、
//! Router を通して要求を送り、DB の行を見る。受けた時刻を決めたい所だけ DB に直に置く。
mod common;

use axum::http::StatusCode;
use castlist::db::LOOKUPS;
use castlist::search::plans;
use common::sample::{member, ok};
use common::{App, SE1, SE2, ai, at, error_type, event, scalar};
use serde_json::{Value, json};

/// 区間の時（UTC の 2026-11-24 の 10 時）の内の時刻。
const T1: &str = "2026-11-24T10:05:00Z";
const T2: &str = "2026-11-24T10:55:00Z";
/// 上の時を含む 1 日の窓。
const DAY: &str = "from=2026-11-24T00:00:00Z&to=2026-11-25T00:00:00Z";

/// トークンの使用量の本文（出し手は tpm・送り手の時刻は今。main の API リクエストなので agent は無い）。
fn usage(by: &str, from_at: &str, to_at: &str) -> Value {
    json!({
        "issuer": "tpm",
        "by": by,
        "model": "claude-opus-5-5",
        "speed": "standard",
        "serviceTier": "standard",
        "fromAt": from_at,
        "toAt": to_at,
        "apiRequestCount": 3,
        "inputTokens": 30,
        "outputTokens": 1200,
        "cacheReadTokens": 90000,
        "cacheWrite5mTokens": 0,
        "cacheWrite1hTokens": 4000,
        "webSearchRequests": 2,
        "webFetchRequests": 5,
        "costMicroUsd": 250_000,
        "peakTotalInputTokens": 61000,
        "buckets": [
            { "bucket": 1, "apiRequestCount": 1, "costMicroUsd": 50000 },
            { "bucket": 2, "apiRequestCount": 2, "costMicroUsd": 200_000 },
        ],
        "sentAt": at(0),
    })
}

/// 額の内訳の 5 つの欄（和は usage() の costMicroUsd の 250,000）。
const PARTS: [(&str, i64); 5] = [
    ("inputCostMicroUsd", 150),
    ("outputCostMicroUsd", 30000),
    ("cacheReadCostMicroUsd", 45000),
    ("cacheWrite5mCostMicroUsd", 0),
    ("cacheWrite1hCostMicroUsd", 174_850),
];

/// 本文に、額の内訳の 5 つを足す。
fn with_parts(mut body: Value) -> Value {
    for (field, value) in PARTS {
        body[field] = json!(value);
    }
    body
}

/// 送り、状態と本文を返す。
async fn put(app: &App, id: &str, body: &Value) -> (StatusCode, Value) {
    let (status, _, answer) = app.put(&format!("/api/usage/{id}"), body).await;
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
    let (status, headers, answer) = app.put(&format!("/api/usage/{id}"), body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body} {answer}");
    assert_eq!(error_type(&headers), "ValidationException", "{body}");
    answer["message"].as_str().unwrap_or_default().to_owned()
}

/// 送って 409 の Conflict であることを見る。
async fn conflict(app: &App, id: &str, body: &Value) {
    let (status, headers, answer) = app.put(&format!("/api/usage/{id}"), body).await;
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
    answer["usage"]
        .as_array()
        .unwrap_or_else(|| panic!("usage が配列でない: {answer}"))
        .iter()
        .map(|row| row["id"].as_str().unwrap_or("?"))
        .collect()
}

// --- PutUsage ---

#[tokio::test]
async fn a_new_usage_is_201_and_the_stored_row_reads_back() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    let (status, answer) = put(&app, "u-1", &usage(SE1, T1, T2)).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    assert_eq!(answer["id"], "u-1");
    assert_eq!(answer["sessionId"], se1.as_str());
    assert_eq!(answer["model"], "claude-opus-5-5");
    assert!(
        answer.get("agent").is_none(),
        "main の API リクエストには agent が無い: {answer}"
    );
    assert_eq!(answer["speed"], "standard");
    assert_eq!(answer["serviceTier"], "standard");
    assert_eq!(answer["fromAt"], T1);
    assert_eq!(answer["toAt"], T2);
    assert_eq!(answer["apiRequestCount"], 3);
    assert_eq!(answer["inputTokens"], 30);
    assert_eq!(answer["outputTokens"], 1200);
    assert_eq!(answer["cacheReadTokens"], 90000);
    assert_eq!(answer["cacheWrite5mTokens"], 0);
    assert_eq!(answer["cacheWrite1hTokens"], 4000);
    assert_eq!(answer["webSearchRequests"], 2);
    assert_eq!(answer["webFetchRequests"], 5);
    assert_eq!(answer["costMicroUsd"], 250_000);
    assert_eq!(answer["peakTotalInputTokens"], 61000);
    // total input tokens の和は castlist が出す: input-tokens 30 ＋ cache-read 90,000 ＋ cache-write 0 ＋ 4,000。
    assert_eq!(answer["totalInputTokens"], 94030);
    assert_eq!(
        answer["buckets"],
        json!([
            { "bucket": 1, "apiRequestCount": 1, "costMicroUsd": 50000 },
            { "bucket": 2, "apiRequestCount": 2, "costMicroUsd": 200_000 },
        ])
    );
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
    let listed = ok(&app, &format!("/api/usage?{DAY}")).await;
    assert_eq!(listed["usage"], json!([answer]), "{listed}");
    assert_eq!(app.count("usage").await, 1);
}

#[tokio::test]
async fn the_agent_of_a_subagent_turn_is_kept_and_big_numbers_survive() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let mut body = usage(SE1, T1, T2);
    body["agent"] = json!("Explore");
    body["speed"] = json!("fast");
    body["serviceTier"] = json!("priority");
    // 32 bit に収まらない数（Long）。段は両端（0 と 40）。
    body["cacheReadTokens"] = json!(9_000_000_000_i64);
    body["costMicroUsd"] = json!(5_000_000_000_i64);
    body["webSearchRequests"] = json!(0);
    body["webFetchRequests"] = json!(6_000_000_000_i64);
    body["peakTotalInputTokens"] = json!(1_000_000);
    body["buckets"] = json!([
        { "bucket": 0, "apiRequestCount": 2, "costMicroUsd": 1 },
        { "bucket": 40, "apiRequestCount": 1, "costMicroUsd": 4_999_999_999_i64 },
    ]);
    let answer = created(&app, "u-1", &body).await;
    assert_eq!(answer["agent"], "Explore");
    assert_eq!(answer["speed"], "fast");
    assert_eq!(answer["serviceTier"], "priority");
    assert_eq!(answer["cacheReadTokens"], 9_000_000_000_i64);
    assert_eq!(answer["costMicroUsd"], 5_000_000_000_i64);
    assert_eq!(answer["webSearchRequests"], 0);
    assert_eq!(answer["webFetchRequests"], 6_000_000_000_i64);
    assert_eq!(answer["totalInputTokens"], 9_000_004_030_i64);
    assert_eq!(answer["buckets"], body["buckets"]);
    let listed = ok(&app, &format!("/api/usage?{DAY}")).await;
    assert_eq!(listed["usage"], json!([answer]), "{listed}");
}

#[tokio::test]
async fn the_same_id_and_the_same_body_again_is_200_and_the_row_stays_one() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let mut body = usage(SE1, T1, T2);
    body["sentAt"] = json!("2099-01-01T00:00:00Z");
    let (status, first) = put(&app, "u-1", &body).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let (status, again) = put(&app, "u-1", &body).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again, first);
    // 同じ時刻の違う書き方と、段の並びの違いは、同じ本文。
    let mut same = body.clone();
    same["sentAt"] = json!("2099-01-01T00:00:00.000Z");
    same["fromAt"] = json!("2026-11-24T10:05:00.000Z");
    same["buckets"] = json!([
        { "bucket": 2, "apiRequestCount": 2, "costMicroUsd": 200_000 },
        { "bucket": 1, "apiRequestCount": 1, "costMicroUsd": 50000 },
    ]);
    let (status, answer) = put(&app, "u-1", &same).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer, first);
    assert_eq!(app.count("usage").await, 1);
}

#[tokio::test]
async fn the_same_id_with_a_different_body_is_409_and_the_old_row_stays() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    app.register(&ai("se", "s-2")).await;
    let mut body = usage(SE1, T1, T2);
    body["sentAt"] = json!("2099-01-01T00:00:00Z");
    let (_, first) = put(&app, "u-1", &body).await;
    for (field, value) in [
        ("model", json!("claude-sonnet-5")),
        ("agent", json!("Explore")),
        ("speed", json!("fast")),
        ("serviceTier", json!("priority")),
        ("by", json!(SE2)),
        ("fromAt", json!("2026-11-24T10:05:01Z")),
        ("toAt", json!("2026-11-24T10:55:01Z")),
        ("inputTokens", json!(31)),
        ("outputTokens", json!(1201)),
        ("cacheReadTokens", json!(90001)),
        ("cacheWrite5mTokens", json!(1)),
        ("cacheWrite1hTokens", json!(4001)),
        ("webSearchRequests", json!(3)),
        ("webFetchRequests", json!(6)),
        ("peakTotalInputTokens", json!(61001)),
        (
            "buckets",
            json!([{ "bucket": 3, "apiRequestCount": 3, "costMicroUsd": 250_000 }]),
        ),
        ("sentAt", json!("2099-01-01T00:00:01Z")),
        ("issuer", json!("other")),
    ] {
        let mut other = body.clone();
        other[field] = value;
        conflict(&app, "u-1", &other).await;
    }
    let input: i64 = scalar(&app, "select input_tokens from usage where id = 'u-1'").await;
    assert_eq!(input, 30, "前の行はそのまま");
    assert_eq!(app.count("usage").await, 1);
    let (status, again) = put(&app, "u-1", &body).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again, first);
}

// --- 額の内訳 ---

#[tokio::test]
async fn cost_parts_are_stored_and_returned_and_rows_without_them_have_none() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let with = created(&app, "u-1", &with_parts(usage(SE1, T1, T2))).await;
    for (field, value) in PARTS {
        assert_eq!(with[field], value, "{field}: {with}");
    }
    let without = created(&app, "u-2", &usage(SE1, T1, T2)).await;
    for (field, _) in PARTS {
        assert!(without.get(field).is_none(), "{field}: {without}");
    }
    let stored: Vec<Option<i64>> = app
        .column("select cache_write_1h_cost_micro_usd from usage order by seq")
        .await;
    assert_eq!(stored, vec![Some(174_850), None]);
    let nulls: i64 = scalar(
        &app,
        "select count(*) from usage where id = 'u-2' and input_cost_micro_usd is null
           and output_cost_micro_usd is null and cache_read_cost_micro_usd is null
           and cache_write_5m_cost_micro_usd is null and cache_write_1h_cost_micro_usd is null",
    )
    .await;
    assert_eq!(nulls, 1);
    // 読む口も、同じ形（内訳の無い行は、欄ごと無い）。
    let listed = ok(&app, &format!("/api/usage?{DAY}")).await;
    assert_eq!(listed["usage"], json!([with, without]), "{listed}");
}

#[tokio::test]
async fn cost_parts_that_are_partial_or_do_not_sum_to_the_cost_are_400() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    // 5 つのうち 1 つでも欠ければ 400（訳に欠けた欄の名）。
    for (field, _) in PARTS {
        let mut body = with_parts(usage(SE1, T1, T2));
        body.as_object_mut().unwrap().remove(field);
        let message = invalid(&app, &format!("v-partial-{field}"), &body).await;
        assert!(message.contains(field), "{field}: {message}");
    }
    // 1 つだけでも 400。
    let mut body = usage(SE1, T1, T2);
    body["inputCostMicroUsd"] = json!(250_000);
    let message = invalid(&app, "v-only-one", &body).await;
    assert!(message.contains("cacheWrite1hCostMicroUsd"), "{message}");
    // 和が行の costMicroUsd と合わなければ 400。
    let mut body = with_parts(usage(SE1, T1, T2));
    body["inputCostMicroUsd"] = json!(151);
    let message = invalid(&app, "v-parts-sum", &body).await;
    assert!(message.contains("costMicroUsd"), "{message}");
    assert!(message.contains("250001"), "{message}");
    // 負の数は、生成した層の 400。
    let mut body = with_parts(usage(SE1, T1, T2));
    body["cacheWrite5mCostMicroUsd"] = json!(-1);
    body["inputCostMicroUsd"] = json!(151);
    invalid(&app, "v-parts-neg", &body).await;
    assert_eq!(app.count("usage").await, 0);
    // 決まりは、同じ id かを見るより先に見る。
    created(&app, "u-1", &usage(SE1, T1, T2)).await;
    let mut body = usage(SE1, T1, T2);
    body["outputCostMicroUsd"] = json!(0);
    invalid(&app, "u-1", &body).await;
}

#[tokio::test]
async fn the_same_id_compares_the_cost_parts_too() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let mut body = usage(SE1, T1, T2);
    body["sentAt"] = json!("2099-01-01T00:00:00Z");
    // 内訳の付いた行: 同じ本文は 200、内訳が違えば（和が同じでも）・内訳を外せば 409。
    let parts = with_parts(body.clone());
    let first = created(&app, "u-1", &parts).await;
    let (status, again) = put(&app, "u-1", &parts).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again, first);
    let mut moved = parts.clone();
    moved["inputCostMicroUsd"] = json!(149);
    moved["outputCostMicroUsd"] = json!(30001);
    conflict(&app, "u-1", &moved).await;
    conflict(&app, "u-1", &body).await;
    // 内訳の無い行: 前の形の本文（内訳の欄が無い）は 200、内訳を付ければ 409。
    let plain = created(&app, "u-2", &body).await;
    let (status, again) = put(&app, "u-2", &body).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again, plain);
    conflict(&app, "u-2", &parts).await;
    assert_eq!(app.count("usage").await, 2);
}

/// 内訳の無い本文の写しは、内訳の入る前（2.2.2 まで）の写しと 1 byte も違わない（前に受けた行の送り直しが 200 のまま）。
/// 値は、docs/src/api.md の「データ」の写しの形で、この本文から別に取った物。
#[tokio::test]
async fn the_hash_of_a_body_without_cost_parts_stays_as_before() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let mut body = usage(SE1, T1, T2);
    body["sentAt"] = json!("2026-11-24T11:00:00Z");
    created(&app, "u-1", &body).await;
    let hash: String = scalar(&app, "select body_hash from usage where id = 'u-1'").await;
    assert_eq!(
        hash,
        "c43ccd2a59ca41d857f17c1645450cc7783043eec8a7360fa4e06d3dccad12c5"
    );
}

/// 前の名（`turns`・`maxContext`・段の `turns`。3.0.0 で外した）だけの本文は、要る欄が無いので 400。新しい名の本文の写しは、
/// 2.5.0 までに前の名で受けた本文の写しと同じ（前に受けた行の送り直しは 200 のまま）。
#[tokio::test]
async fn a_body_with_only_the_old_names_is_400_and_the_new_names_keep_the_old_hash() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let mut body = usage(SE1, T1, T2);
    body["sentAt"] = json!("2026-11-24T11:00:00Z");
    let mut old = body.clone();
    let map = old.as_object_mut().expect("object");
    let count = map.remove("apiRequestCount").expect("apiRequestCount");
    let peak = map
        .remove("peakTotalInputTokens")
        .expect("peakTotalInputTokens");
    map.insert("turns".to_owned(), count);
    map.insert("maxContext".to_owned(), peak);
    for b in old["buckets"].as_array_mut().expect("buckets") {
        let b = b.as_object_mut().expect("bucket");
        let n = b.remove("apiRequestCount").expect("apiRequestCount");
        b.insert("turns".to_owned(), n);
    }
    let message = invalid(&app, "u-old", &old).await;
    assert!(message.contains("apiRequestCount"), "{message}");
    assert_eq!(app.count("usage").await, 0);
    created(&app, "u-1", &body).await;
    let hash: String = scalar(&app, "select body_hash from usage where id = 'u-1'").await;
    assert_eq!(
        hash,
        "c43ccd2a59ca41d857f17c1645450cc7783043eec8a7360fa4e06d3dccad12c5"
    );
    // DB の段の列は、新しい名の鍵（移行 0004 が前の行を書き替えた字と同じ形）。
    let buckets: String = scalar(&app, "select buckets from usage where id = 'u-1'").await;
    assert_eq!(
        buckets,
        r#"[{"apiRequestCount":1,"bucket":1,"costMicroUsd":50000},{"apiRequestCount":2,"bucket":2,"costMicroUsd":200000}]"#
    );
}

/// effort（AI-82）: 送られた行は、答えと一覧の行に返り、名は effort の一覧に 1 度だけ足す。送られない行には欄が無い。
#[tokio::test]
async fn the_effort_is_stored_and_returned_and_rows_without_it_have_none() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let efforts = app.count("efforts").await;
    let mut body = usage(SE1, T1, T2);
    body["effort"] = json!("xhigh-new");
    let answer = created(&app, "u-1", &body).await;
    assert_eq!(answer["effort"], "xhigh-new", "{answer}");
    created(&app, "u-2", &body).await;
    assert_eq!(app.count("efforts").await, efforts + 1, "2 度目は足さない");
    let plain = created(&app, "u-3", &usage(SE1, T1, T2)).await;
    assert!(plain.get("effort").is_none(), "{plain}");
    let list = ok(&app, &format!("/api/usage?{DAY}")).await;
    let efforts: Vec<Value> = list["usage"]
        .as_array()
        .expect("usage")
        .iter()
        .map(|row| row.get("effort").cloned().unwrap_or_default())
        .collect();
    assert_eq!(
        efforts,
        [json!("xhigh-new"), json!("xhigh-new"), Value::Null],
        "{list}"
    );
}

/// effort は、送られた時だけ同じ id の本文の比べに入る: effort の無い本文と effort の付いた本文は、どちらも同じ本文の送り直しは
/// 200、effort を足す・外す・替えると 409（前の行は替わらない）。
#[tokio::test]
async fn the_same_id_compares_the_effort_only_when_it_was_sent() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let mut body = usage(SE1, T1, T2);
    body["sentAt"] = json!("2026-11-24T11:00:00Z");
    let mut high = body.clone();
    high["effort"] = json!("high");
    let plain = created(&app, "u-1", &body).await;
    let (status, again) = put(&app, "u-1", &body).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again, plain);
    conflict(&app, "u-1", &high).await;
    let first = created(&app, "u-2", &high).await;
    let (status, again) = put(&app, "u-2", &high).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again, first);
    let mut low = high.clone();
    low["effort"] = json!("low");
    conflict(&app, "u-2", &low).await;
    conflict(&app, "u-2", &body).await;
    let stored: String = scalar(
        &app,
        "select e.name from usage u join efforts e on e.id = u.effort_id where u.id = 'u-2'",
    )
    .await;
    assert_eq!(stored, "high");
    assert_eq!(app.count("usage").await, 2);
    // effort の無い本文の写しは、effort の入る前と同じ（前に受けた行の送り直しが 200 のまま）。
    let hash: String = scalar(&app, "select body_hash from usage where id = 'u-1'").await;
    assert_eq!(
        hash,
        "c43ccd2a59ca41d857f17c1645450cc7783043eec8a7360fa4e06d3dccad12c5"
    );
}

/// 本文に、長い入力の割増の 3 つを足す（境は無ければ付けない）。
fn with_long(mut body: Value, count: i64, extra: i64, threshold: Option<i64>) -> Value {
    body["longRequestCount"] = json!(count);
    body["longExtraCostMicroUsd"] = json!(extra);
    if let Some(threshold) = threshold {
        body["longThresholdTokens"] = json!(threshold);
    }
    body
}

/// 長い入力の割増（t-6pqc）: 送られた行は、答えと一覧の行に 3 つ（境の無い model は 2 つ）が返る。送られない行には欄が無い。
#[tokio::test]
async fn the_long_input_surcharge_is_stored_and_returned_and_rows_without_it_have_none() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let long = created(
        &app,
        "u-1",
        &with_long(usage(SE1, T1, T2), 2, 150_000, Some(100_000)),
    )
    .await;
    assert_eq!(long["longRequestCount"], 2, "{long}");
    assert_eq!(long["longExtraCostMicroUsd"], 150_000, "{long}");
    assert_eq!(long["longThresholdTokens"], 100_000, "{long}");
    // 境の無い model の行は 0 と 0 で、境は無い。
    let none = created(&app, "u-2", &with_long(usage(SE1, T1, T2), 0, 0, None)).await;
    assert_eq!(none["longRequestCount"], 0, "{none}");
    assert_eq!(none["longExtraCostMicroUsd"], 0, "{none}");
    assert!(none.get("longThresholdTokens").is_none(), "{none}");
    // 境の在る model で、越えたリクエストが無い行は 0 と 0 と境。
    let under = created(
        &app,
        "u-3",
        &with_long(usage(SE1, T1, T2), 0, 0, Some(272_000)),
    )
    .await;
    assert_eq!(under["longThresholdTokens"], 272_000, "{under}");
    let plain = created(&app, "u-4", &usage(SE1, T1, T2)).await;
    for field in [
        "longRequestCount",
        "longExtraCostMicroUsd",
        "longThresholdTokens",
    ] {
        assert!(plain.get(field).is_none(), "{field}: {plain}");
    }
    let list = ok(&app, &format!("/api/usage?{DAY}")).await;
    let rows: Vec<[Value; 3]> = list["usage"]
        .as_array()
        .expect("usage")
        .iter()
        .map(|row| {
            [
                "longRequestCount",
                "longExtraCostMicroUsd",
                "longThresholdTokens",
            ]
            .map(|f| row.get(f).cloned().unwrap_or_default())
        })
        .collect();
    assert_eq!(
        rows,
        [
            [json!(2), json!(150_000), json!(100_000)],
            [json!(0), json!(0), Value::Null],
            [json!(0), json!(0), json!(272_000)],
            [Value::Null, Value::Null, Value::Null],
        ],
        "{list}"
    );
}

/// 長い入力の割増の決まり: 数と額は 2 つとも付けるか付けない・境は 2 つと一緒・数は行の数まで・額は行の額まで・数が 0 なら額も 0・
/// 数が 1 以上なら境が要る。外れたら 400 で、行は足さない。
#[tokio::test]
async fn long_input_surcharges_that_break_the_rules_are_400() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let mut only_count = usage(SE1, T1, T2);
    only_count["longRequestCount"] = json!(1);
    only_count["longThresholdTokens"] = json!(100_000);
    let mut only_extra = usage(SE1, T1, T2);
    only_extra["longExtraCostMicroUsd"] = json!(1);
    let mut only_threshold = usage(SE1, T1, T2);
    only_threshold["longThresholdTokens"] = json!(100_000);
    let mut zero_threshold = with_long(usage(SE1, T1, T2), 1, 1, None);
    zero_threshold["longThresholdTokens"] = json!(0);
    let mut negative = with_long(usage(SE1, T1, T2), 1, 1, Some(100_000));
    negative["longRequestCount"] = json!(-1);
    for (body, says) in [
        (only_count, "longExtraCostMicroUsd"),
        (only_extra, "longRequestCount"),
        (only_threshold, "longThresholdTokens"),
        (
            with_long(usage(SE1, T1, T2), 4, 1, Some(100_000)),
            "apiRequestCount",
        ),
        (
            with_long(usage(SE1, T1, T2), 1, 250_001, Some(100_000)),
            "costMicroUsd",
        ),
        (
            with_long(usage(SE1, T1, T2), 0, 1, Some(100_000)),
            "longExtraCostMicroUsd",
        ),
        (
            with_long(usage(SE1, T1, T2), 1, 1, None),
            "longThresholdTokens",
        ),
        (zero_threshold, "longThresholdTokens"),
        (negative, "longRequestCount"),
    ] {
        let message = invalid(&app, "u-1", &body).await;
        assert!(message.contains(says), "{says}: {message}");
    }
    assert_eq!(app.count("usage").await, 0);
    // 上限ちょうど（行の数・行の額）は受ける。
    created(
        &app,
        "u-1",
        &with_long(usage(SE1, T1, T2), 3, 250_000, Some(1)),
    )
    .await;
}

/// 長い入力の割増は、送られた時だけ同じ id の本文の比べに入る: 欄の無い本文の写しは前のバージョンと同じ（送り直しは 200）、
/// 欄を足す・外す・替えると 409（前の行は替わらない）。
#[tokio::test]
async fn the_same_id_compares_the_long_input_surcharge_only_when_it_was_sent() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let mut body = usage(SE1, T1, T2);
    body["sentAt"] = json!("2026-11-24T11:00:00Z");
    let long = with_long(body.clone(), 2, 150_000, Some(100_000));
    created(&app, "u-1", &body).await;
    let (status, _) = put(&app, "u-1", &body).await;
    assert_eq!(status, StatusCode::OK);
    conflict(&app, "u-1", &long).await;
    let first = created(&app, "u-2", &long).await;
    let (status, again) = put(&app, "u-2", &long).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again, first);
    conflict(&app, "u-2", &body).await;
    conflict(
        &app,
        "u-2",
        &with_long(body.clone(), 2, 150_001, Some(100_000)),
    )
    .await;
    conflict(&app, "u-2", &with_long(body.clone(), 0, 0, None)).await;
    conflict(
        &app,
        "u-2",
        &with_long(body.clone(), 2, 150_000, Some(272_000)),
    )
    .await;
    let stored: (i64, i64, i64) = sqlx::query_as(
        "select long_request_count, long_extra_cost_micro_usd, long_threshold_tokens from usage where id = 'u-2'",
    )
    .fetch_one(app.db.write())
    .await
    .expect("u-2");
    assert_eq!(stored, (2, 150_000, 100_000));
    assert_eq!(app.count("usage").await, 2);
    // 欄の無い本文の写しは、割増の入る前と同じ（前に受けた行の送り直しが 200 のまま。effort の試験と同じ値）。
    let hash: String = scalar(&app, "select body_hash from usage where id = 'u-1'").await;
    assert_eq!(
        hash,
        "c43ccd2a59ca41d857f17c1645450cc7783043eec8a7360fa4e06d3dccad12c5"
    );
}

/// 同じ id かは、by を引くより先に見る。
#[tokio::test]
async fn the_same_id_is_checked_before_by_is_resolved() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    created(&app, "u-1", &usage(SE1, T1, T2)).await;
    conflict(&app, "u-1", &usage("claude.session:none", T1, T2)).await;
}

/// PutSetting と同じ: by は出し手の中の鍵だけで引き、引けなければ 400。
#[tokio::test]
async fn by_is_resolved_by_the_issuers_key_only_and_unknown_is_400() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let message = invalid(&app, "u-1", &usage("claude.session:none", T1, T2)).await;
    assert!(message.contains("claude.session:none"), "{message}");
    let mut other = usage(SE1, T1, T2);
    other["issuer"] = json!("other");
    invalid(&app, "u-2", &other).await;
    assert_eq!(app.count("usage").await, 0);
    assert_eq!(
        scalar::<i64>(
            &app,
            "select count(*) from models where name = 'claude-opus-5-5'"
        )
        .await,
        0,
        "引けなければ名も足さない"
    );
}

#[tokio::test]
async fn an_unknown_model_name_is_added_to_the_list_once() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let models = app.count("models").await;
    for (i, by) in [SE1, SE1].into_iter().enumerate() {
        let mut body = usage(by, T1, T2);
        body["model"] = json!("claude-new-9");
        created(&app, &format!("u-{i}"), &body).await;
    }
    assert_eq!(app.count("models").await, models + 1, "2 度目は足さない");
    let pointed: i64 = scalar(
        &app,
        "select count(*) from usage u join models m on m.id = u.model_id and m.name = 'claude-new-9'",
    )
    .await;
    assert_eq!(pointed, 2);
}

/// 同じセッション・同じ時・同じ種類の行は、2 つ以上在りうる（送り手が、増えた分を新しい行で送る）。
/// PutSetting の「最新と同じなら足さない」は、ここには無い。
#[tokio::test]
async fn two_rows_of_the_same_session_hour_and_kind_are_both_kept_and_returned() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let mut body = usage(SE1, T1, T2);
    body["sentAt"] = json!("2099-01-01T00:00:00Z");
    let first = created(&app, "u-1", &body).await;
    // id のほかは、1 字も違わない本文。
    let second = created(&app, "u-2", &body).await;
    assert_eq!(second["id"], "u-2");
    assert_eq!(app.count("usage").await, 2);
    let listed = ok(&app, &format!("/api/usage?{DAY}")).await;
    assert_eq!(listed["usage"], json!([first, second]), "{listed}");
}

#[tokio::test]
async fn bodies_that_break_the_rules_of_a_row_are_400() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let with = |changes: &[(&str, Value)]| {
        let mut body = usage(SE1, T1, T2);
        for (field, value) in changes {
            body[*field] = value.clone();
        }
        body
    };
    // 区間: 同じ UTC の時の内で、始めが終わりより後でない。
    let message = invalid(
        &app,
        "v-hour",
        &with(&[("toAt", json!("2026-11-24T11:00:00Z"))]),
    )
    .await;
    assert!(message.contains("fromAt"), "{message}");
    invalid(
        &app,
        "v-day",
        &with(&[
            ("fromAt", json!("2026-11-23T10:05:00Z")),
            ("toAt", json!("2026-11-24T10:05:00Z")),
        ]),
    )
    .await;
    let message = invalid(
        &app,
        "v-order",
        &with(&[("fromAt", json!(T2)), ("toAt", json!(T1))]),
    )
    .await;
    assert!(message.contains("fromAt"), "{message}");
    // API リクエストの数は 1 以上。
    invalid(
        &app,
        "v-turns-0",
        &with(&[("apiRequestCount", json!(0)), ("buckets", json!([]))]),
    )
    .await;
    invalid(
        &app,
        "v-turns-0b",
        &with(&[
            ("apiRequestCount", json!(0)),
            ("costMicroUsd", json!(0)),
            (
                "buckets",
                json!([{ "bucket": 0, "apiRequestCount": 0, "costMicroUsd": 0 }]),
            ),
        ]),
    )
    .await;
    // 負の数。
    for field in [
        "apiRequestCount",
        "inputTokens",
        "outputTokens",
        "cacheReadTokens",
        "cacheWrite5mTokens",
        "cacheWrite1hTokens",
        "webSearchRequests",
        "webFetchRequests",
        "costMicroUsd",
        "peakTotalInputTokens",
    ] {
        invalid(
            &app,
            &format!("v-neg-{field}"),
            &with(&[(field, json!(-1))]),
        )
        .await;
    }
    for (i, bucket) in [
        json!({ "bucket": 1, "apiRequestCount": -1, "costMicroUsd": 250_000 }),
        json!({ "bucket": 1, "apiRequestCount": 3, "costMicroUsd": -1 }),
        // 段は 0〜40。
        json!({ "bucket": 41, "apiRequestCount": 3, "costMicroUsd": 250_000 }),
        json!({ "bucket": -1, "apiRequestCount": 3, "costMicroUsd": 250_000 }),
    ]
    .into_iter()
    .enumerate()
    {
        invalid(
            &app,
            &format!("v-bucket-{i}"),
            &with(&[("buckets", json!([bucket]))]),
        )
        .await;
    }
    // 同じ段は 1 度だけ。
    let message = invalid(
        &app,
        "v-twice",
        &with(&[(
            "buckets",
            json!([
                { "bucket": 1, "apiRequestCount": 1, "costMicroUsd": 50000 },
                { "bucket": 1, "apiRequestCount": 2, "costMicroUsd": 200_000 },
            ]),
        )]),
    )
    .await;
    assert!(message.contains("bucket"), "{message}");
    // 段の和が、行の数と合う。
    let message = invalid(&app, "v-sum-turns", &with(&[("apiRequestCount", json!(4))])).await;
    assert!(message.contains("apiRequestCount"), "{message}");
    let message = invalid(
        &app,
        "v-sum-cost",
        &with(&[("costMicroUsd", json!(250_001))]),
    )
    .await;
    assert!(message.contains("costMicroUsd"), "{message}");
    // 要る欄が無い・形の違う名。
    for field in [
        "model",
        "speed",
        "serviceTier",
        "fromAt",
        "toAt",
        "buckets",
        "webSearchRequests",
        "webFetchRequests",
    ] {
        let mut body = usage(SE1, T1, T2);
        body.as_object_mut().unwrap().remove(field);
        invalid(&app, &format!("v-missing-{field}"), &body).await;
    }
    invalid(&app, "v-model", &with(&[("model", json!("Opus 5"))])).await;
    invalid(&app, "v-agent", &with(&[("agent", json!(""))])).await;
    assert_eq!(app.count("usage").await, 0);
    // 境: 始めと終わりが同じ時刻・時の初めと終わりは受ける。
    created(
        &app,
        "v-ok-1",
        &with(&[("fromAt", json!(T1)), ("toAt", json!(T1))]),
    )
    .await;
    created(
        &app,
        "v-ok-2",
        &with(&[
            ("fromAt", json!("2026-11-24T10:00:00Z")),
            ("toAt", json!("2026-11-24T10:59:59.999Z")),
        ]),
    )
    .await;
}

/// 受けた時刻は、ほかの表の最新より前にならず、ほかの表も、この表の最新より前にならない。
#[tokio::test]
async fn received_at_never_goes_backwards_across_the_tables() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    app.event_at(
        "future",
        &se1,
        "reported_in",
        "{}",
        "2099-01-01T00:00:00.000Z",
    )
    .await;
    let answer = created(&app, "u-1", &usage(SE1, T1, T2)).await;
    let received: String = scalar(&app, "select received_at from usage where id = 'u-1'").await;
    assert!(
        received.as_str() >= "2099-01-01T00:00:00.000Z" && received.len() == 24,
        "{received}"
    );
    // 送り手の時刻（今）とは 5 分より離れているので、時計のずれの印が立つ。
    assert_eq!(answer["clockSkew"], true, "{answer}");
    // この表の最新が先の時刻なら、後の出来事も、それより前にならない。
    app.usage_at(
        "u-far",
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
    // 受けた時刻が時刻でない行を、直に置く。
    app.usage_at("u-bad", &se1, "2026-11-24T10:00:00.000Z", "not-a-time")
        .await;
    internal_error(app.get(&format!("/api/usage?{DAY}")).await, "not-a-time");
    app.execute("alter table usage rename to usage_gone").await;
    internal_error(
        app.put("/api/usage/u-1", &usage(SE1, T1, T2)).await,
        "usage",
    );
    internal_error(app.get(&format!("/api/usage?{DAY}")).await, "usage");
}

// --- ListUsage ---

/// 窓は区間の終わりの時刻（toAt）で切る: `from <= toAt < to`。
#[tokio::test]
async fn the_window_includes_from_and_excludes_to() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    for (uid, to_at) in [
        ("u-before", "2026-11-24T09:59:59.999Z"),
        ("u-from", "2026-11-24T10:00:00Z"),
        ("u-last", "2026-11-24T11:59:59.999Z"),
        ("u-to", "2026-11-24T12:00:00Z"),
    ] {
        created(&app, uid, &usage(SE1, to_at, to_at)).await;
    }
    let answer = ok(
        &app,
        "/api/usage?from=2026-11-24T10:00:00Z&to=2026-11-24T12:00:00Z",
    )
    .await;
    assert_eq!(ids(&answer), ["u-from", "u-last"], "{answer}");
    assert!(answer.get("nextToken").is_none(), "{answer}");
    // 隣り合う窓は、重ならず、抜けも無い。
    let answer = ok(
        &app,
        "/api/usage?from=2026-11-24T12:00:00Z&to=2026-11-24T13:00:00Z",
    )
    .await;
    assert_eq!(ids(&answer), ["u-to"], "{answer}");
    // 窓は、受けた時刻でも送り手の時刻でもなく、区間の終わりで切る（どの行も、今受けた）。
    let answer = ok(
        &app,
        &format!("/api/usage?from={}&to={}", at(-3600), at(3600)),
    )
    .await;
    assert!(ids(&answer).is_empty(), "{answer}");
    // 空の窓は空の答え。
    let answer = ok(
        &app,
        "/api/usage?from=2026-11-24T10:00:00Z&to=2026-11-24T10:00:00Z",
    )
    .await;
    assert!(ids(&answer).is_empty(), "{answer}");
    assert_eq!(answer["sessions"], json!([]), "{answer}");
}

#[tokio::test]
async fn from_and_to_are_required_and_the_window_is_31_days_at_most() {
    let app = App::start().await;
    for uri in [
        "/api/usage",
        "/api/usage?from=2026-11-24T00:00:00Z",
        "/api/usage?to=2026-11-25T00:00:00Z",
    ] {
        invalid_query(&app, uri).await;
    }
    // ちょうど 31 日は受け、1 ミリ秒でも越えれば断る。
    ok(
        &app,
        "/api/usage?from=2026-11-01T00:00:00Z&to=2026-12-02T00:00:00Z",
    )
    .await;
    let message = invalid_query(
        &app,
        "/api/usage?from=2026-11-01T00:00:00Z&to=2026-12-02T00:00:00.001Z",
    )
    .await;
    assert!(message.contains("31"), "{message}");
    // 形の違う値。
    for uri in [
        format!("/api/usage?{DAY}&maxResults=0"),
        format!("/api/usage?{DAY}&maxResults=1001"),
        format!("/api/usage?{DAY}&sessionId=se.1"),
        format!("/api/usage?{DAY}&label=project"),
        "/api/usage?from=noon&to=2026-11-25T00:00:00Z".to_owned(),
    ] {
        let (status, _, answer) = app.get(&uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {answer}");
    }
}

/// 見本: 3 つのセッション（a と b は software-engineer、c は auditor）が、同じ時に 2・1・1 行。受けた順は a・b・a・c。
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
    for (uid, session) in [
        ("u-a1", "s-a"),
        ("u-b1", "s-b"),
        ("u-a2", "s-a"),
        ("u-c1", "s-c"),
    ] {
        created(
            &app,
            uid,
            &usage(&format!("claude.session:{session}"), T1, T2),
        )
        .await;
    }
    (app, [a, b, c])
}

#[tokio::test]
async fn rows_are_narrowed_by_labels_and_by_the_session() {
    let (app, [a, b, c]) = members().await;
    let all = ok(&app, &format!("/api/usage?{DAY}")).await;
    assert_eq!(ids(&all), ["u-a1", "u-b1", "u-a2", "u-c1"], "{all}");
    // ラベルは ListSessions の label と同じ書き方（鍵:値）で、重ねれば、どれも持つセッションの行。
    let answer = ok(
        &app,
        &format!("/api/usage?{DAY}&label=tpm.role:software-engineer"),
    )
    .await;
    assert_eq!(ids(&answer), ["u-a1", "u-b1", "u-a2"], "{answer}");
    let answer = ok(
        &app,
        &format!("/api/usage?{DAY}&label=project:castlist&label=tpm.role:auditor"),
    )
    .await;
    assert_eq!(ids(&answer), ["u-c1"], "{answer}");
    assert_eq!(answer["usage"][0]["sessionId"], c.as_str());
    let answer = ok(&app, &format!("/api/usage?{DAY}&label=tpm.role:devops")).await;
    assert!(ids(&answer).is_empty(), "{answer}");
    // セッションの id。
    let answer = ok(&app, &format!("/api/usage?{DAY}&sessionId={a}")).await;
    assert_eq!(ids(&answer), ["u-a1", "u-a2"], "{answer}");
    // どちらも付ければ AND。
    let answer = ok(
        &app,
        &format!("/api/usage?{DAY}&sessionId={b}&label=tpm.role:software-engineer"),
    )
    .await;
    assert_eq!(ids(&answer), ["u-b1"], "{answer}");
    let answer = ok(
        &app,
        &format!("/api/usage?{DAY}&sessionId={b}&label=tpm.role:auditor"),
    )
    .await;
    assert!(ids(&answer).is_empty(), "{answer}");
    // 形は正しいが、どのセッションでもない id は、空の答え。
    let answer = ok(
        &app,
        &format!("/api/usage?{DAY}&sessionId=019abcde-0000-7000-8000-00000000ffff"),
    )
    .await;
    assert!(ids(&answer).is_empty(), "{answer}");
}

/// 答えの sessions は、そのページに出てきたセッションを 1 度ずつ（行に初めて出た順。id・名・ラベル）。
#[tokio::test]
async fn the_answer_has_each_session_of_the_page_once() {
    let (app, [a, b, c]) = members().await;
    let all = ok(&app, &format!("/api/usage?{DAY}")).await;
    let labels =
        |role: &str| json!({ "project": "castlist", "tpm.key": "t-23zs", "tpm.role": role });
    assert_eq!(
        all["sessions"],
        json!([
            { "id": a, "name": "se.1", "labels": labels("software-engineer"), "cli": "claude" },
            { "id": b, "name": "se.2", "labels": labels("software-engineer"), "cli": "claude" },
            { "id": c, "name": "auditor.1", "labels": labels("auditor"), "cli": "claude" },
        ]),
        "{all}"
    );
    // ページに出てこないセッションは入らない。
    let page = ok(&app, &format!("/api/usage?{DAY}&maxResults=1")).await;
    assert_eq!(ids(&page), ["u-a1"]);
    assert_eq!(
        page["sessions"],
        json!([{ "id": a, "name": "se.1", "labels": labels("software-engineer"), "cli": "claude" }]),
        "{page}"
    );
    let answer = ok(&app, &format!("/api/usage?{DAY}&sessionId={a}")).await;
    assert_eq!(
        answer["sessions"].as_array().map(Vec::len),
        Some(1),
        "{answer}"
    );
}

#[tokio::test]
async fn max_results_and_next_token_walk_the_pages_in_the_order_received() {
    let (app, _) = members().await;
    let path = format!("/api/usage?{DAY}&maxResults=3");
    let first = ok(&app, &path).await;
    assert_eq!(ids(&first), ["u-a1", "u-b1", "u-a2"], "{first}");
    let token = first["nextToken"].as_str().expect("nextToken").to_owned();
    // 辿る間に足された行は、後ろに続く。
    created(&app, "u-late", &usage("claude.session:s-b", T1, T2)).await;
    let second = ok(&app, &format!("{path}&nextToken={token}")).await;
    assert_eq!(ids(&second), ["u-c1", "u-late"], "{second}");
    assert!(second.get("nextToken").is_none(), "{second}");
    // ちょうど 1 ページで終わる時は、nextToken が無い。
    let exact = ok(&app, &format!("/api/usage?{DAY}&maxResults=5")).await;
    assert_eq!(ids(&exact).len(), 5);
    assert!(exact.get("nextToken").is_none(), "{exact}");
    // 崩れた印と、ほかの検索の印は 400。
    app.put("/api/events/e-1", &event("claude.session:s-a", "entered"))
        .await;
    app.put("/api/events/e-2", &event("claude.session:s-a", "exited"))
        .await;
    let events = ok(&app, "/api/events?maxResults=1").await;
    let events = events["nextToken"].as_str().expect("nextToken");
    for uri in [
        format!("/api/usage?{DAY}&nextToken={events}"),
        format!("/api/usage?{DAY}&nextToken=garbage"),
    ] {
        let message = invalid_query(&app, &uri).await;
        assert!(message.contains("nextToken"), "{uri}: {message}");
    }
    let message = invalid_query(&app, &format!("/api/events?nextToken={token}")).await;
    assert!(message.contains("nextToken"), "{message}");
}

#[tokio::test]
async fn max_results_defaults_to_100() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    let now = castlist::db::now();
    for i in 0..101 {
        app.usage_at(&format!("u-{i:03}"), &se1, "2026-11-24T10:00:00.000Z", &now)
            .await;
    }
    let answer = ok(&app, &format!("/api/usage?{DAY}")).await;
    assert_eq!(ids(&answer).len(), 100, "{answer}");
    let token = answer["nextToken"].as_str().expect("nextToken");
    let rest = ok(&app, &format!("/api/usage?{DAY}&nextToken={token}")).await;
    assert_eq!(ids(&rest), ["u-100"], "{rest}");
}

/// 軽い読みの接続（ListSettings・ListEvents と同じ側）が塞がっていれば 503、重い読みの接続が塞がっていても答える。
#[tokio::test]
async fn the_list_uses_the_light_read_connections() {
    let app = App::start().await;
    let uri = format!("/api/usage?{DAY}");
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

/// usage の表の列（seq のほか）。
const COLUMNS: [&str; 32] = [
    "id",
    "session_id",
    "model_id",
    "agent",
    "speed",
    "service_tier",
    "from_at",
    "to_at",
    "api_request_count",
    "input_tokens",
    "output_tokens",
    "cache_read_tokens",
    "cache_write_5m_tokens",
    "cache_write_1h_tokens",
    "web_search_requests",
    "web_fetch_requests",
    "cost_micro_usd",
    "input_cost_micro_usd",
    "output_cost_micro_usd",
    "cache_read_cost_micro_usd",
    "cache_write_5m_cost_micro_usd",
    "cache_write_1h_cost_micro_usd",
    "peak_total_input_tokens",
    "buckets",
    "sent_at",
    "received_at",
    "clock_skew",
    "body_hash",
    "effort_id",
    "long_request_count",
    "long_extra_cost_micro_usd",
    "long_threshold_tokens",
];

/// 表の CHECK: 数（額の内訳も）は 0 以上（API リクエストの数は 1 以上）、段の並びは JSON の配列。
#[tokio::test]
async fn the_table_refuses_negative_numbers_and_buckets_that_are_not_a_json_array() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    app.usage_at(
        "u-ok",
        &se1,
        "2026-11-24T10:00:00.000Z",
        &castlist::db::now(),
    )
    .await;
    // u-ok の行の写しを、1 つの列だけ替えて足す SQL（id は u-bad。`column` が id なら、id も替えた値にする）。
    let insert = |column: &str, value: &str| {
        let values: Vec<&str> = COLUMNS
            .iter()
            .map(|c| match *c {
                c if c == column => value,
                "id" => "'u-bad'",
                c => c,
            })
            .collect();
        format!(
            "insert into usage({}) select {} from usage where id = 'u-ok'",
            COLUMNS.join(", "),
            values.join(", ")
        )
    };
    for (column, value) in [
        ("api_request_count", "0"),
        ("api_request_count", "-1"),
        ("input_tokens", "-1"),
        ("output_tokens", "-1"),
        ("cache_read_tokens", "-1"),
        ("cache_write_5m_tokens", "-1"),
        ("cache_write_1h_tokens", "-1"),
        ("web_search_requests", "-1"),
        ("web_fetch_requests", "-1"),
        ("cost_micro_usd", "-1"),
        ("input_cost_micro_usd", "-1"),
        ("output_cost_micro_usd", "-1"),
        ("cache_read_cost_micro_usd", "-1"),
        ("cache_write_5m_cost_micro_usd", "-1"),
        ("cache_write_1h_cost_micro_usd", "-1"),
        ("peak_total_input_tokens", "-1"),
        ("buckets", "'{}'"),
        ("buckets", "'not json'"),
        ("agent", "''"),
        ("clock_skew", "2"),
        ("long_request_count", "-1"),
        ("long_request_count", "api_request_count + 1"),
        ("long_extra_cost_micro_usd", "-1"),
        ("long_extra_cost_micro_usd", "cost_micro_usd + 1"),
        ("long_threshold_tokens", "0"),
    ] {
        let sql = insert(column, value);
        let refused = sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .execute(app.db.write())
            .await
            .expect_err(&format!("断らない: {column} = {value}\n{sql}"));
        assert!(
            refused.to_string().contains("CHECK"),
            "{column} = {value}: {refused}"
        );
    }
    // 同じ id は 2 度足せない。
    let refused = sqlx::query(sqlx::AssertSqlSafe(insert("id", "id")))
        .execute(app.db.write())
        .await
        .expect_err("同じ id を足せた");
    assert!(refused.to_string().contains("UNIQUE"), "{refused}");
    assert_eq!(app.count("usage").await, 1);
}

// --- 索引 ---

/// 書く口と読む口の SQL は、索引で引く（大きな表を端から読まない）。
#[tokio::test]
async fn the_usage_sql_uses_an_index_and_does_not_scan_a_big_table() {
    let (app, _) = members().await;
    let mut sqls: Vec<(&str, String)> = LOOKUPS
        .iter()
        .filter(|(name, _)| name.starts_with("usage"))
        .map(|(name, sql)| (*name, (*sql).to_owned()))
        .collect();
    sqls.extend(
        plans()
            .into_iter()
            .filter(|(name, _)| name.starts_with("usage")),
    );
    let names: Vec<&str> = sqls.iter().map(|(name, _)| *name).collect();
    // 名と、その SQL が使うはずの索引（無ければ、端から読まないことだけを見る）。
    let want = [
        ("usage", Some("sqlite_autoindex_usage_1")),
        ("usage_hash", Some("sqlite_autoindex_usage_1")),
        ("usage_window", Some("usage_to")),
        ("usage_session", None),
        // ラベルで絞る時も、窓の索引で引く（広いラベルのセッションの行を、初めから全部辿らない）。
        ("usage_labels", Some("usage_to")),
        ("usage_all", None),
        ("usage_sessions", None),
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
