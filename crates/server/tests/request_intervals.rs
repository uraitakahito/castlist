//! PutRequestInterval・GetRequestIntervalFrame（リクエストの間隔と cache）の振る舞い（処理より先に書く）。試験ごとに一時の DB を作り、Router を通して
//! 要求を送り、DB の行を見る。たくさんの行は DB に直に置く。
//!
//! frame の形は、heptascope の受け渡しの JSON Schema の写し（`tests/heptascope-1.schema.json`）で見る。写したのは heptascope の
//! tag `v0.35.0`（commit abba8bec57daf9cef480da162b941b206600c01f）の `docs/src/protocol/heptascope-1.schema.json`。
//! 7.0.0 で、heptascope 0.40.0 の形（列の欄 `agg` を `aggregate` に替え、前の名 `agg` を `false` で禁じた）に合わせた。
//! heptascope の受け渡しの版が上がったら写し直す（docs/src/development.md）。
mod common;

use axum::http::StatusCode;
use castlist::db::LOOKUPS;
use common::{App, SE1, SE2, ai, at, error_type, scalar};
use serde_json::{Value, json};

/// リクエストの時刻（UTC の 2026-11-24 の 10 時台）。
const T1: &str = "2026-11-24T10:05:00Z";
/// 上の時刻を含む 1 日の窓。
const DAY: &str = "from=2026-11-24T00:00:00Z&to=2026-11-25T00:00:00Z";
/// frame の答えの大きさの上限（3.5 MiB）。
const FRAME_MAX: usize = 3_670_016;

/// リクエストの間隔と cache の本文（出し手は tpm・本会話・外れ・送り手の時刻は今）。
fn gap(by: &str, at_: &str) -> Value {
    json!({
        "issuer": "tpm",
        "by": by,
        "at": at_,
        "model": "claude-opus-5-5",
        "intervalMs": 3_900_000,
        "contextTokens": 150_000,
        "cacheReadTokens": 0,
        "cacheWrite5mTokens": 0,
        "cacheWrite1hTokens": 150_000,
        "result": "miss",
        "afterCompaction": false,
        "writeCostMicroUsd": 1_875_000,
        "sentAt": at(0),
    })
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
    let (status, _, answer) = app.put(&format!("/api/request-intervals/{id}"), body).await;
    (status, answer)
}

async fn created(app: &App, id: &str, body: &Value) -> Value {
    let (status, answer) = put(app, id, body).await;
    assert_eq!(status, StatusCode::CREATED, "{id}: {body} {answer}");
    answer
}

/// 送って 400 の ValidationException であることを見て、message を返す。
async fn invalid(app: &App, id: &str, body: &Value) -> String {
    let (status, headers, answer) = app.put(&format!("/api/request-intervals/{id}"), body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body} {answer}");
    assert_eq!(error_type(&headers), "ValidationException", "{body}");
    answer["message"].as_str().unwrap_or_default().to_owned()
}

async fn conflict(app: &App, id: &str, body: &Value) {
    let (status, headers, answer) = app.put(&format!("/api/request-intervals/{id}"), body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body} {answer}");
    assert_eq!(error_type(&headers), "Conflict", "{body}");
    assert!(answer["message"].is_string(), "{answer}");
}

fn id(answer: &Value) -> String {
    answer["session"]["id"].as_str().expect("id").to_owned()
}

/// frame を読み、200 であることを見て、本文の byte と JSON を返す。
async fn read_frame(app: &App, query: &str) -> (usize, Value) {
    let uri = format!("/api/frames/request-intervals?{query}");
    let (status, headers, bytes) = app.send_bytes(common::get(&uri)).await;
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(status, StatusCode::OK, "{uri}: {text}");
    let content_type = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(
        content_type.starts_with("application/json"),
        "{content_type}"
    );
    let json: Value = serde_json::from_slice(&bytes).expect("JSON");
    (bytes.len(), json)
}

/// frame が heptascope の受け渡しの JSON Schema に合い、列の数と values の数・各列の長さが揃うことを見る
/// （揃いは JSON Schema に書けないので、ここで見る）。行の数を返す。
fn conforms(frame: &Value) -> usize {
    let schema: Value =
        serde_json::from_str(include_str!("heptascope-1.schema.json")).expect("Schema");
    let validator = jsonschema::options()
        .should_validate_formats(true)
        .build(&schema)
        .expect("Schema を読む");
    let errors: Vec<String> = validator
        .iter_errors(frame)
        .map(|e| format!("{} at {}", e, e.instance_path()))
        .collect();
    assert!(errors.is_empty(), "Schema に合わない: {errors:#?}");
    let fields = frame["fields"].as_array().expect("fields");
    let values = frame["values"].as_array().expect("values");
    assert_eq!(fields.len(), values.len(), "列の数と values の数");
    let rows = values[0].as_array().expect("列").len();
    for (field, column) in fields.iter().zip(values) {
        assert_eq!(
            column.as_array().expect("列").len(),
            rows,
            "{} の長さ",
            field["name"]
        );
    }
    rows
}

/// 名の列の値（行の順）。
fn column<'a>(frame: &'a Value, name: &str) -> &'a Vec<Value> {
    let index = frame["fields"]
        .as_array()
        .unwrap()
        .iter()
        .position(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("列 {name} が無い: {}", frame["fields"]));
    frame["values"][index].as_array().unwrap()
}

/// 名の列の記述。
fn field<'a>(frame: &'a Value, name: &str) -> &'a Value {
    frame["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("列 {name} が無い: {}", frame["fields"]))
}

// --- PutRequestInterval ---

#[tokio::test]
async fn a_new_gap_is_201_and_the_answer_has_the_stored_row() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    let (status, answer) = put(&app, "g-1", &gap(SE1, T1)).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    assert_eq!(answer["id"], "g-1");
    assert_eq!(answer["sessionId"], se1.as_str());
    assert_eq!(answer["issuer"], "tpm");
    assert_eq!(answer["at"], T1);
    assert_eq!(answer["model"], "claude-opus-5-5");
    assert!(
        answer.get("agent").is_none(),
        "本会話は agent が無い: {answer}"
    );
    assert_eq!(answer["intervalMs"], 3_900_000);
    assert_eq!(answer["contextTokens"], 150_000);
    assert_eq!(answer["cacheReadTokens"], 0);
    assert_eq!(answer["cacheWrite5mTokens"], 0);
    assert_eq!(answer["cacheWrite1hTokens"], 150_000);
    assert_eq!(answer["result"], "miss");
    assert_eq!(answer["afterCompaction"], false);
    assert_eq!(answer["writeCostMicroUsd"], 1_875_000);
    assert_eq!(answer["clockSkew"], false);
    assert!(
        answer["sentAt"].as_str().unwrap().ends_with('Z'),
        "{answer}"
    );
    assert!(
        answer["receivedAt"].as_str().unwrap().ends_with('Z'),
        "{answer}"
    );
    assert_eq!(app.count("request_intervals").await, 1);
    // DB には、UTC・ミリ秒まで・24 字で残す。本会話は NULL。
    let stored: String = scalar(&app, "select at from request_intervals where id = 'g-1'").await;
    assert_eq!(stored, "2026-11-24T10:05:00.000Z");
    let agent: Option<String> =
        scalar(&app, "select agent from request_intervals where id = 'g-1'").await;
    assert_eq!(agent, None);
    // subagent の行は agent を返す。
    let sub = with(
        &gap(SE1, T1),
        &[
            ("agent", json!("Explore")),
            ("result", json!("hit")),
            ("afterCompaction", json!(true)),
        ],
    );
    let answer = created(&app, "g-2", &sub).await;
    assert_eq!(answer["agent"], "Explore");
    assert_eq!(answer["result"], "hit");
    assert_eq!(answer["afterCompaction"], true);
}

#[tokio::test]
async fn the_same_id_and_the_same_body_again_is_200_and_the_row_stays_one() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let body = with(
        &gap(SE1, T1),
        &[
            ("agent", json!("Explore")),
            ("sentAt", json!("2099-01-01T00:00:00Z")),
        ],
    );
    let first = created(&app, "g-1", &body).await;
    let (status, again) = put(&app, "g-1", &body).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again, first);
    // 同じ時刻の違う書き方は、同じ本文。
    let same = with(
        &body,
        &[
            ("sentAt", json!("2099-01-01T00:00:00.000Z")),
            ("at", json!("2026-11-24T10:05:00.000Z")),
        ],
    );
    let (status, answer) = put(&app, "g-1", &same).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer, first);
    assert_eq!(app.count("request_intervals").await, 1);
}

#[tokio::test]
async fn the_same_id_with_a_different_body_is_409_and_the_old_row_stays() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    app.register(&ai("se", "s-2")).await;
    let body = with(
        &gap(SE1, T1),
        &[
            ("agent", json!("Explore")),
            ("sentAt", json!("2099-01-01T00:00:00Z")),
        ],
    );
    let first = created(&app, "g-1", &body).await;
    for (field, value) in [
        ("issuer", json!("other")),
        ("by", json!(SE2)),
        ("at", json!("2026-11-24T10:05:00.001Z")),
        ("model", json!("claude-sonnet-5")),
        ("agent", json!("Plan")),
        ("agent", Value::Null),
        ("intervalMs", json!(3_900_001)),
        ("contextTokens", json!(150_001)),
        ("cacheReadTokens", json!(1)),
        ("cacheWrite5mTokens", json!(1)),
        ("cacheWrite1hTokens", json!(150_001)),
        ("result", json!("hit")),
        ("afterCompaction", json!(true)),
        ("writeCostMicroUsd", json!(1_875_001)),
        ("sentAt", json!("2099-01-01T00:00:01Z")),
    ] {
        conflict(&app, "g-1", &with(&body, &[(field, value)])).await;
    }
    let interval_ms: i64 = scalar(
        &app,
        "select interval_ms from request_intervals where id = 'g-1'",
    )
    .await;
    assert_eq!(interval_ms, 3_900_000, "前の行はそのまま");
    assert_eq!(app.count("request_intervals").await, 1);
    let (status, again) = put(&app, "g-1", &body).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again, first);
}

/// 同じ id かは、by を引くより先に見る。by は出し手の中の鍵だけで引き、引けなければ 400。
#[tokio::test]
async fn an_unknown_session_is_400_and_the_same_id_is_checked_first() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let message = invalid(&app, "g-1", &gap("claude.session:none", T1)).await;
    assert!(message.contains("claude.session:none"), "{message}");
    invalid(
        &app,
        "g-2",
        &with(&gap(SE1, T1), &[("issuer", json!("other"))]),
    )
    .await;
    assert_eq!(app.count("request_intervals").await, 0);
    created(&app, "g-3", &gap(SE1, T1)).await;
    conflict(&app, "g-3", &gap("claude.session:none", T1)).await;
}

/// リクエストの時刻が、受けた時刻より 5 分を越えて後なら 400。5 分までは受ける。前の時刻は、どれだけ前でも受ける。
#[tokio::test]
async fn an_at_more_than_5_minutes_after_the_received_time_is_400() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let message = invalid(&app, "g-future", &gap(SE1, &at(330))).await;
    assert!(message.contains("at"), "{message}");
    assert!(message.contains('5'), "{message}");
    invalid(&app, "g-far", &gap(SE1, "2199-01-01T00:00:00Z")).await;
    assert_eq!(app.count("request_intervals").await, 0);
    created(&app, "g-soon", &gap(SE1, &at(240))).await;
    created(&app, "g-old", &gap(SE1, "2000-01-01T00:00:00Z")).await;
}

/// 送り手の時刻が受けた時刻と 5 分より離れていれば、時計のずれの印が立つ（PutUsage・PutWork と同じ）。
#[tokio::test]
async fn a_sent_at_far_from_the_received_time_marks_clock_skew() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let answer = created(
        &app,
        "g-1",
        &with(&gap(SE1, T1), &[("sentAt", json!(at(-600)))]),
    )
    .await;
    assert_eq!(answer["clockSkew"], true, "{answer}");
    let answer = created(&app, "g-2", &gap(SE1, T1)).await;
    assert_eq!(answer["clockSkew"], false, "{answer}");
}

/// 形の違う値は、定義が断る（400）。行は足さない。
#[tokio::test]
async fn values_of_the_wrong_shape_are_400() {
    let app = App::start().await;
    app.register(&ai("se", "s-1")).await;
    let body = gap(SE1, T1);
    for (field, value) in [
        ("result", json!("maybe")),
        ("result", Value::Null),
        ("intervalMs", json!(-1)),
        ("contextTokens", json!(-1)),
        ("writeCostMicroUsd", json!(-1)),
        ("afterCompaction", Value::Null),
        ("model", json!("Opus 5")),
        ("agent", json!("")),
    ] {
        invalid(&app, "g-1", &with(&body, &[(field, value)])).await;
    }
    // 読めない時刻は、本文を読む所（smithy-rs）が SerializationException の 400 にする。
    let bad_time = with(&body, &[("at", json!("noon"))]);
    let (status, headers, answer) = app.put("/api/request-intervals/g-1", &bad_time).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert_eq!(error_type(&headers), "SerializationException");
    assert_eq!(app.count("request_intervals").await, 0);
}

/// 表も、決まりの外の値を断る（足すだけ・外のキー・結果の字・真偽）。
#[tokio::test]
async fn the_table_is_append_only_and_refuses_values_out_of_the_rules() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    created(&app, "g-1", &gap(SE1, T1)).await;
    let now = at(0);
    let insert = |id: &str, session: &str, result: &str, after: i64| {
        format!(
            "insert into request_intervals(id, issuer, session_id, at, model, agent, interval_ms, context_tokens, cache_read_tokens,
                                    cache_write_5m_tokens, cache_write_1h_tokens, result, after_compaction,
                                    write_cost_micro_usd, sent_at, received_at, clock_skew, body_hash)
             values('{id}', 'tpm', '{session}', '{now}', 'm', null, 0, 0, 0, 0, 0, '{result}', {after}, 0,
                    '{now}', '{now}', 0, 'x')"
        )
    };
    for (what, sql) in [
        (
            "update",
            "update request_intervals set interval_ms = 1".to_owned(),
        ),
        ("delete", "delete from request_intervals".to_owned()),
        ("session", insert("g-2", "missing", "miss", 0)),
        ("result", insert("g-3", &se1, "maybe", 0)),
        ("after", insert("g-4", &se1, "hit", 2)),
        ("id", insert("g-1", &se1, "hit", 0)),
    ] {
        let refused = sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .execute(app.db.write())
            .await;
        assert!(refused.is_err(), "断らない: {what}: {sql}");
    }
    assert_eq!(app.count("request_intervals").await, 1);
}

// --- GetRequestIntervalFrame ---

/// 見本: ラベルの違う 2 人の行（本会話の外れ・subagent の当たり・圧縮の後）と、窓の外の 1 行。
/// 窓の 3 行と窓の外の 1 行。セッション a・b の名と id を返す。
async fn sample() -> (App, [String; 2], [String; 2]) {
    let app = App::start().await;
    let mut a = ai("se", "s-1");
    a["labels"] =
        json!({ "project": "castlist", "tpm.role": "software-engineer", "tpm.key": "AI-75" });
    let mut b = ai("tpm", "s-2");
    b["labels"] = json!({ "project": "castlist", "tpm.compact-window": "200000" });
    let a = app.register(&a).await;
    let b = app.register(&b).await;
    created(&app, "g-miss", &gap(SE1, "2026-11-24T10:00:00Z")).await;
    created(
        &app,
        "g-hit",
        &with(
            &gap(SE2, "2026-11-24T11:00:00Z"),
            &[
                ("agent", json!("Explore")),
                ("result", json!("hit")),
                ("intervalMs", json!(90_000)),
                ("cacheReadTokens", json!(40_000)),
                ("cacheWrite1hTokens", json!(2_000)),
                ("cacheWrite5mTokens", json!(500)),
                ("writeCostMicroUsd", json!(25_000)),
            ],
        ),
    )
    .await;
    created(
        &app,
        "g-compact",
        &with(
            &gap(SE1, "2026-11-24T12:00:00Z"),
            &[("afterCompaction", json!(true))],
        ),
    )
    .await;
    created(&app, "g-out", &gap(SE1, "2026-11-25T00:00:00Z")).await;
    let name = |r: &Value| r["session"]["name"].as_str().unwrap().to_owned();
    (app, [name(&a), name(&b)], [id(&a), id(&b)])
}

#[tokio::test]
async fn the_frame_conforms_to_the_heptascope_schema_and_has_the_columns() {
    let (app, [a, b], [a_id, b_id]) = sample().await;
    let (_, frame) = read_frame(&app, DAY).await;
    assert_eq!(conforms(&frame), 3, "{frame}");
    assert_eq!(frame["protocol"], "heptascope/1");
    assert_eq!(frame["source"]["name"], "request-intervals");
    assert_eq!(frame["source"]["title"]["ja"], "リクエストの間隔と cache");
    assert_eq!(frame["source"]["title"]["en"], "Cache gaps");
    // from・to は問いと同じ時刻（字はそろえてよい）。
    for (name, want) in [
        ("from", "2026-11-24T00:00:00"),
        ("to", "2026-11-25T00:00:00"),
    ] {
        assert!(
            frame[name].as_str().unwrap().starts_with(want),
            "{name}: {}",
            frame[name]
        );
    }
    // ページに分けない。切っていない。
    assert!(frame["next"].is_null(), "{frame}");
    assert_eq!(frame["truncated"], false);
    assert_eq!(
        frame["hints"]["defaults"]["scatter"],
        json!({ "x": "intervalMinutes", "y": "contextTokens", "color": "result" })
    );
    // 空間の割り当ては、どれもこの表に在る列を指す。
    let space = frame["hints"]["defaults"]["space"]
        .as_object()
        .expect("space");
    let slots: Vec<(&str, &str)> = space
        .iter()
        .map(|(slot, name)| (slot.as_str(), name.as_str().expect("列の名")))
        .collect();
    assert_eq!(
        slots,
        [
            ("color", "intervalMinutes"),
            ("size", "intervalMinutes"),
            ("x", "model"),
            ("y", "session"),
            ("z", "intervalMinutes"),
        ]
    );
    for (slot, name) in slots {
        assert!(
            frame["fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["name"] == name),
            "{slot}: 列 {name} が無い"
        );
    }
    // 使用量と仕事の表との結び（道具の呼びの frame と同じ形。鍵は列 sessionId の entity）。
    assert_eq!(
        frame["hints"]["joined"],
        json!([{
            "id": "request-intervals-usage-work",
            "label": { "ja": "セッションごとの使用量と仕事とリクエストの間隔", "en": "Usage, work and cache gaps by session" },
            "tables": [
                { "source": "castlist", "table": "usage" },
                { "source": "castlist", "table": "work" },
                { "source": "request-intervals" },
            ],
            "on": "session",
            "require": { "left": 0 },
        }])
    );
    // 列の並び: 時刻・セッション（名と id）・ラベルの鍵ごと（窓に出たセッションの鍵の和。鍵の順）・model・agent・結果・数の列。
    let names: Vec<&str> = frame["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "time",
            "session",
            "sessionId",
            "label_project",
            "label_tpm_compact_window",
            "label_tpm_key",
            "label_tpm_role",
            "model",
            "agent",
            "result",
            "intervalMinutes",
            "contextTokens",
            "writeTokens",
            "missCost",
            "requests",
            "misses",
            "missRatio",
        ]
    );
    assert_eq!(field(&frame, "time")["role"], "time");
    assert_eq!(field(&frame, "time")["type"], "datetime");
    assert_eq!(field(&frame, "label_tpm_role")["label"]["ja"], "tpm.role");
    assert_eq!(field(&frame, "label_tpm_role")["role"], "dimension");
    assert_eq!(field(&frame, "intervalMinutes")["log"], true);
    assert_eq!(field(&frame, "intervalMinutes")["unit"], "min");
    // log の軸の下の端は 0.01 分（0.6 秒。heptascope の既定の 1 では、1 分より短い間がみな 1 分に寄る）。
    assert_eq!(field(&frame, "intervalMinutes")["floor"], 0.01);
    // セッションの id の列は、hexascope（今の heptascope）の組み込みの castlist の表と同じ名と印（隠した、session の鍵の列。4.1.0 で actorId から替えた）。束ねの鍵にはしない。
    let session_id = field(&frame, "sessionId");
    assert_eq!(session_id["type"], "string");
    assert_eq!(session_id["role"], "dimension");
    assert_eq!(session_id["entity"], "session");
    assert_eq!(session_id["hidden"], true);
    assert!(session_id.get("key").is_none(), "{session_id}");
    // ほかの列には、floor・entity・hidden を書かない。
    for f in frame["fields"].as_array().unwrap() {
        if f["name"] != "sessionId" {
            assert!(
                f.get("entity").is_none() && f.get("hidden").is_none(),
                "{f}"
            );
        }
        if f["name"] != "intervalMinutes" {
            assert!(f.get("floor").is_none(), "{f}");
        }
    }
    assert_eq!(field(&frame, "missCost")["currency"], "USD");
    assert!(field(&frame, "missCost").get("unit").is_none());
    let ratio = field(&frame, "missRatio");
    assert_eq!(
        ratio["aggregate"],
        json!({ "ratio": ["misses", "requests"] })
    );
    // まとめ方の欄の名は aggregate（7.0.0 で agg から替えた。値は替えていない）。前の名の欄は、どの列にも無い。
    for (name, aggregate) in [
        ("intervalMinutes", json!("median")),
        ("contextTokens", json!("max")),
        ("writeTokens", json!("sum")),
        ("missCost", json!("sum")),
        ("requests", json!("sum")),
        ("misses", json!("sum")),
    ] {
        assert_eq!(field(&frame, name)["aggregate"], aggregate, "{name}");
    }
    for f in frame["fields"].as_array().unwrap() {
        assert!(f.get("agg").is_none(), "{f}");
    }
    assert!(
        ratio["description"]["ja"]
            .as_str()
            .unwrap()
            .contains("1 分以上空いたリクエストか外れのリクエストだけを数えた割合"),
        "{ratio}"
    );
    // 行はリクエストの時刻の順。窓は from を含み to を含まない。
    assert_eq!(
        column(&frame, "time"),
        &vec![
            json!("2026-11-24T10:00:00.000Z"),
            json!("2026-11-24T11:00:00.000Z"),
            json!("2026-11-24T12:00:00.000Z"),
        ]
    );
    assert_eq!(
        column(&frame, "session"),
        &vec![json!(a), json!(b), json!(a)]
    );
    assert_eq!(
        column(&frame, "sessionId"),
        &vec![json!(a_id), json!(b_id), json!(a_id)]
    );
    assert_eq!(
        column(&frame, "label_tpm_role"),
        &vec![
            json!("software-engineer"),
            Value::Null,
            json!("software-engineer")
        ]
    );
    assert_eq!(
        column(&frame, "label_tpm_compact_window"),
        &vec![Value::Null, json!("200000"), Value::Null]
    );
    assert_eq!(
        column(&frame, "agent"),
        &vec![json!("main"), json!("Explore"), json!("main")]
    );
    assert_eq!(
        column(&frame, "result"),
        &vec![json!("miss"), json!("hit"), json!("after-compaction")]
    );
    assert_eq!(
        column(&frame, "intervalMinutes"),
        &vec![json!(65.0), json!(1.5), json!(65.0)]
    );
    assert_eq!(
        column(&frame, "contextTokens"),
        &vec![json!(150_000), json!(150_000), json!(150_000)]
    );
    assert_eq!(
        column(&frame, "writeTokens"),
        &vec![json!(150_000), json!(2_500), json!(150_000)]
    );
    // 外れの額は外れの行だけ（当たりは 0）。圧縮の後の外れも外れ。
    assert_eq!(
        column(&frame, "missCost"),
        &vec![json!(1.875), json!(0.0), json!(1.875)]
    );
    assert_eq!(column(&frame, "requests"), &vec![json!(1); 3]);
    assert_eq!(
        column(&frame, "misses"),
        &vec![json!(1), json!(0), json!(1)]
    );
    assert_eq!(column(&frame, "missRatio"), &vec![Value::Null; 3]);
}

#[tokio::test]
async fn an_empty_window_is_an_empty_frame_that_conforms() {
    let app = App::start().await;
    let (_, frame) = read_frame(&app, DAY).await;
    assert_eq!(conforms(&frame), 0, "{frame}");
    assert_eq!(frame["truncated"], false);
}

#[tokio::test]
async fn from_and_to_are_required_and_the_window_is_31_days_at_most() {
    let app = App::start().await;
    for uri in [
        "/api/frames/request-intervals",
        "/api/frames/request-intervals?from=2026-11-24T00:00:00Z",
        "/api/frames/request-intervals?to=2026-11-25T00:00:00Z",
        "/api/frames/request-intervals?from=noon&to=2026-11-25T00:00:00Z",
    ] {
        let (status, _, answer) = app.get(uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {answer}");
    }
    read_frame(&app, "from=2026-11-01T00:00:00Z&to=2026-12-02T00:00:00Z").await;
    let (status, headers, answer) = app
        .get("/api/frames/request-intervals?from=2026-11-01T00:00:00Z&to=2026-12-02T00:00:00.001Z")
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert_eq!(error_type(&headers), "ValidationException");
    assert!(
        answer["message"]
            .as_str()
            .unwrap_or_default()
            .contains("31"),
        "{answer}"
    );
}

/// 答えが 3.5 MiB を越える所で古い方の行を切り、truncated と truncatedBy を立てる。残すのは新しい方の行で、時刻の順のまま。
#[tokio::test]
async fn a_frame_over_3_5_mib_drops_the_oldest_rows_and_says_truncated() {
    let app = App::start().await;
    let se1 = id(&app.register(&ai("se", "s-1")).await);
    // 1 秒ごとに 30,000 行（1 行 150 byte ほどなので、合わせて 4 MiB を越える）。
    let total = 30_000;
    app.execute(&format!(
        "with recursive n(i) as (select 0 union all select i + 1 from n where i < {last})
         insert into request_intervals(id, issuer, session_id, at, model, agent, interval_ms, context_tokens, cache_read_tokens,
                                cache_write_5m_tokens, cache_write_1h_tokens, result, after_compaction,
                                write_cost_micro_usd, sent_at, received_at, clock_skew, body_hash)
         select 'g-' || i, 'tpm', '{se1}',
                strftime('%Y-%m-%dT%H:%M:%fZ', '2026-11-24T00:00:00Z', '+' || i || ' seconds'),
                'claude-opus-5-5', 'general-purpose', 3900000 + i, 150000 + i, 0, 0, 150000 + i, 'miss', 0, 1875000 + i,
                '2026-11-24T00:00:00Z', '2026-11-24T00:00:00.000Z', 0, 'x'
         from n",
        last = total - 1
    ))
    .await;
    assert_eq!(app.count("request_intervals").await, total);
    let (size, frame) = read_frame(&app, DAY).await;
    assert!(size <= FRAME_MAX, "答えが {size} byte");
    let rows = conforms(&frame);
    assert!(rows > 0 && rows < total as usize, "{rows} 行");
    assert_eq!(frame["truncated"], true);
    assert_eq!(frame["truncatedBy"], "size");
    // 切ったのは古い方: 終わりの行は最新の行で、行は時刻の順。
    let times = column(&frame, "time");
    assert_eq!(times.last().unwrap(), "2026-11-24T08:19:59.000Z");
    assert!(
        times.windows(2).all(|w| w[0].as_str() < w[1].as_str()),
        "時刻の順でない"
    );
    // 余らせすぎない（上限の 9 割より大きい）。
    assert!(size > FRAME_MAX * 9 / 10, "答えが {size} byte しかない");
    // 窓を狭めれば切らずに読める。
    let (_, frame) = read_frame(&app, "from=2026-11-24T08:00:00Z&to=2026-11-24T09:00:00Z").await;
    assert_eq!(frame["truncated"], false);
    assert_eq!(conforms(&frame), 1200);
}

// --- 索引 ---

/// 書く口と frame の SQL は、索引で引く（大きな表を端から読まない）。
#[tokio::test]
async fn the_request_interval_sql_uses_an_index_and_does_not_scan_a_big_table() {
    let app = App::start().await;
    let want = [
        ("request_interval", "sqlite_autoindex_request_intervals_1"),
        (
            "request_interval_hash",
            "sqlite_autoindex_request_intervals_1",
        ),
        ("request_interval_window", "request_intervals_at"),
    ];
    for (name, index) in want {
        let sql = LOOKUPS
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("{name} が LOOKUPS に無い"))
            .1;
        let plan: Vec<(i64, i64, i64, String)> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!("explain query plan {sql}")))
                .fetch_all(app.db.read())
                .await
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        let details: Vec<&str> = plan.iter().map(|row| row.3.as_str()).collect();
        assert!(
            !details
                .iter()
                .any(|d| d.starts_with("SCAN request_intervals")
                    || d.starts_with("SCAN g ")
                    || *d == "SCAN g"),
            "{name} が端から読む: {details:?}"
        );
        assert!(
            details.iter().any(|d| d.contains(index)),
            "{name} が索引 {index} を使わない: {details:?}"
        );
    }
}
