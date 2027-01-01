//! GetUsageFrame（`GET /api/frames/usage`）: 使用量・出来事・仕事の表を、heptascope の受け渡しの形（`heptascope/1` の frame）で読む。
//! 答えは heptascope の JSON Schema（`tests/heptascope-1.schema.json`。出どころは `request_intervals.rs` の頭）に合うこと、
//! 列と値が hexascope（今の heptascope）の組み込みの翻訳（hexascope の `crates/core/src/bridge.rs`）と同じこと、ページ（`next`）を継ぐと
//! 窓の行がみな 1 度ずつ出ることを見る。

mod common;

use std::collections::BTreeMap;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use castlist::db::LOOKUPS;
use common::{App, ai, at, error_type, human};
use serde_json::{Value, json};

/// 1 ページの答えの大きさの上限（3.5 MiB。`src/request_interval_frame.rs` の `FRAME_MAX` と同じ）。
const FRAME_MAX: usize = 3_670_016;
/// ラベルの無い値の字（heptascope の翻訳と同じ）。
const NO_NAME: &str = "（無し）";

async fn read_frame(app: &App, query: &str) -> (usize, Value) {
    let uri = format!("/api/frames/usage?{query}");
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

/// Schema に合い、どの列も同じ長さであることを見て、行の数を返す。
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
    assert!(!fields.is_empty(), "列が無い");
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

fn names(frame: &Value) -> Vec<&str> {
    frame["fields"]
        .as_array()
        .expect("fields")
        .iter()
        .map(|f| f["name"].as_str().expect("name"))
        .collect()
}

fn column<'a>(frame: &'a Value, name: &str) -> &'a Vec<Value> {
    let index = names(frame)
        .iter()
        .position(|n| *n == name)
        .unwrap_or_else(|| panic!("列 {name} が無い"));
    frame["values"][index].as_array().expect("列")
}

fn field<'a>(frame: &'a Value, name: &str) -> &'a Value {
    frame["fields"]
        .as_array()
        .expect("fields")
        .iter()
        .find(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("列 {name} が無い"))
}

/// 行 `row` の値を、列の名から引ける形にする。
fn row(frame: &Value, row: usize) -> BTreeMap<String, Value> {
    names(frame)
        .into_iter()
        .map(|name| (name.to_owned(), column(frame, name)[row].clone()))
        .collect()
}

/// セッションを登録し、（id, 名）を返す。
async fn session(app: &App, prefix: &str, key: &str, labels: Value) -> (String, String) {
    let mut body = ai(prefix, key);
    body["labels"] = labels;
    let answer = app.register(&body).await;
    (
        answer["session"]["id"].as_str().expect("id").to_owned(),
        answer["session"]["name"].as_str().expect("name").to_owned(),
    )
}

/// 額の内訳のある使用量の行を 1 つ足す（数は決め打ち）。`agent` は SQL の字（`null` か `'名'`）。
async fn usage_row(app: &App, id: &str, session: &str, to_at: &str, agent: &str) {
    usage_row_with(app, id, session, to_at, agent, None).await;
}

/// [`usage_row`] に、区間の effort の名を添える（行は書き替えられないので、足す時に入れる）。
async fn usage_row_with(
    app: &App,
    id: &str,
    session: &str,
    to_at: &str,
    agent: &str,
    effort: Option<&str>,
) {
    let effort = effort.map_or_else(
        || "null".to_owned(),
        |name| format!("(select id from efforts where name = '{name}')"),
    );
    app.execute(&format!(
        "insert into models(name, first_seen_at) values('claude-opus-5-5', '{to_at}') on conflict(name) do nothing"
    ))
    .await;
    app.execute(&format!(
        "insert into usage(id, session_id, model_id, speed, service_tier, from_at, to_at, api_request_count,
           input_tokens, output_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens,
           web_search_requests, web_fetch_requests, cost_micro_usd, peak_total_input_tokens, buckets,
           sent_at, received_at, clock_skew, body_hash, agent, input_cost_micro_usd, output_cost_micro_usd,
           cache_read_cost_micro_usd, cache_write_5m_cost_micro_usd, cache_write_1h_cost_micro_usd, effort_id)
         values('{id}', '{session}', (select id from models where name = 'claude-opus-5-5'), 'standard', 'standard',
           '{to_at}', '{to_at}', 3, 100, 200, 300, 40, 60, 0, 0, 1500000, 450,
           '[{{\"apiRequestCount\":3,\"bucket\":0,\"costMicroUsd\":1500000}}]',
           '{to_at}', '{to_at}', 0, 'x', {agent}, 100000, 200000, 300000, 400000, 500000, {effort})"
    ))
    .await;
}

const FROM: &str = "2026-11-24T00:00:00Z";
const TO: &str = "2026-11-25T00:00:00Z";

fn window() -> String {
    format!("from={FROM}&to={TO}")
}

#[tokio::test]
async fn the_usage_table_is_the_default_and_carries_the_translated_rows() {
    let app = App::start().await;
    let (a, a_name) = session(
        &app,
        "se",
        "s-1",
        json!({ "project": "castlist", "tpm.role": "software-engineer", "tpm.key": "AI-75",
                "tpm.compact-window": "200000" }),
    )
    .await;
    let (b, b_name) = session(
        &app,
        "se",
        "s-2",
        json!({ "project": "castlist", "tpm.subject": "t-abc", "tpm.key": "AI-1" }),
    )
    .await;
    // 窓の始まりちょうどは入り、終わりちょうどは入らない。
    usage_row(&app, "u-1", &a, "2026-11-24T00:00:00.000Z", "null").await;
    usage_row(&app, "u-2", &b, "2026-11-24T10:03:00.000Z", "'reviewer'").await;
    usage_row(&app, "u-3", &b, "2026-11-25T00:00:00.000Z", "null").await;
    // 額の内訳の無い行（前のバージョンの送り手の行）は出さない。
    app.usage_at("u-4", &a, "2026-11-24T05:00:00.000Z", &at(0))
        .await;

    let (_, frame) = read_frame(&app, &window()).await;
    assert_eq!(conforms(&frame), 2, "{frame}");
    assert_eq!(frame["protocol"], "heptascope/1");
    assert_eq!(frame["table"], "usage");
    assert_eq!(
        frame["source"],
        json!({ "name": "castlist", "title": { "ja": "AI の記録", "en": "AI records" } })
    );
    assert_eq!(frame["truncated"], false);
    assert!(frame.get("next").is_none_or(Value::is_null), "{frame}");
    assert_eq!(
        names(&frame),
        [
            "time",
            "model",
            "role",
            "key",
            "compactWindow",
            "session",
            "sessionId",
            "agent",
            "cli",
            "effort",
            "cost",
            "costPerResponse",
            "cacheReadCost",
            "cacheWriteCost",
            "outputCost",
            "inputCost",
            "inputTokens",
            "outputTokens",
            "cacheReadTokens",
            "cacheWriteTokens",
            "apiRequestCount",
            "peakTotalInputTokens",
            "totalInputTokens",
            "totalInputTokensPerRequest",
        ]
    );

    let first = row(&frame, 0);
    let expected: BTreeMap<String, Value> = [
        ("time", json!("2026-11-24T00:00:00.000Z")),
        ("model", json!("claude-opus-5-5")),
        ("role", json!("software-engineer")),
        ("key", json!("AI-75")),
        ("compactWindow", json!("200000")),
        ("session", json!(a_name)),
        ("sessionId", json!(a)),
        ("agent", json!("main")),
        // 登録で CLI を送っていないセッションは、鍵の種類（claude.session）から引く。effort を送らない行は（無し）。
        ("cli", json!("claude")),
        ("effort", json!(NO_NAME)),
        ("cost", json!(1.5)),
        ("costPerResponse", Value::Null),
        ("cacheReadCost", json!(0.3)),
        ("cacheWriteCost", json!(0.9)),
        ("outputCost", json!(0.2)),
        ("inputCost", json!(0.1)),
        ("inputTokens", json!(100)),
        ("outputTokens", json!(200)),
        ("cacheReadTokens", json!(300)),
        ("cacheWriteTokens", json!(100)),
        ("apiRequestCount", json!(3)),
        ("peakTotalInputTokens", json!(450)),
        ("totalInputTokens", json!(500)),
        ("totalInputTokensPerRequest", Value::Null),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    assert_eq!(first, expected);

    // ラベル tpm.subject が tpm.key より先。無いラベルは（無し）。agent は送られた字。
    let second = row(&frame, 1);
    assert_eq!(second["time"], "2026-11-24T10:03:00.000Z");
    assert_eq!(second["role"], NO_NAME);
    assert_eq!(second["key"], "t-abc");
    assert_eq!(second["compactWindow"], NO_NAME);
    assert_eq!(second["session"], json!(b_name));
    assert_eq!(second["agent"], "reviewer");

    assert_eq!(second["cli"], "claude");

    // table=usage と書いても同じ。
    let (_, named) = read_frame(&app, &format!("{}&table=usage", window())).await;
    assert_eq!(named["values"], frame["values"]);
}

#[tokio::test]
async fn the_usage_table_carries_the_cli_and_the_effort_of_each_row() {
    let app = App::start().await;
    let mut body = ai("se", "x-1");
    body["bindings"] = json!([{ "type": "codex.session", "value": "x-1" }]);
    let codex = app.register(&body).await["session"]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    // 登録で送った CLI は、鍵の種類より先。
    let mut body = ai("se", "x-2");
    body["cli"] = json!("claude");
    body["bindings"] = json!([{ "type": "codex.session", "value": "x-2" }]);
    let named = app.register(&body).await["session"]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let unknown = app.register(&human("pm")).await["session"]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    usage_row_with(
        &app,
        "u-1",
        &codex,
        "2026-11-24T01:00:00.000Z",
        "null",
        Some("high"),
    )
    .await;
    usage_row_with(
        &app,
        "u-2",
        &named,
        "2026-11-24T02:00:00.000Z",
        "null",
        Some("max"),
    )
    .await;
    usage_row(&app, "u-3", &unknown, "2026-11-24T03:00:00.000Z", "null").await;

    let (_, frame) = read_frame(&app, &window()).await;
    assert_eq!(conforms(&frame), 3, "{frame}");
    // 鍵の種類から引く・登録で送った CLI・どちらも無い。effort は区間の名で、無い行は（無し）。
    assert_eq!(
        column(&frame, "cli"),
        &[json!("codex"), json!("claude"), json!(NO_NAME)]
    );
    assert_eq!(
        column(&frame, "effort"),
        &[json!("high"), json!("max"), json!(NO_NAME)]
    );
    // どちらも束ねの鍵（CLI か effort の違う行を、1 つの点に混ぜない）。
    for name in ["cli", "effort"] {
        let f = field(&frame, name);
        assert_eq!(f["role"], "dimension", "{name}");
        assert_eq!(f["key"], true, "{name}");
        assert!(f["description"]["ja"].is_string(), "{name}");
    }
}

#[tokio::test]
async fn the_usage_fields_say_how_to_show_and_add_up() {
    let app = App::start().await;
    let (_, frame) = read_frame(&app, &window()).await;
    assert_eq!(conforms(&frame), 0);

    assert_eq!(
        field(&frame, "time"),
        &json!({ "name": "time", "type": "datetime", "role": "time",
              "label": { "ja": "時刻", "en": "Time" }, "bucket": "PT10M" })
    );
    assert_eq!(
        field(&frame, "model"),
        &json!({ "name": "model", "type": "string", "role": "dimension", "key": true,
                 "label": { "ja": "モデル", "en": "Model" } })
    );
    assert_eq!(
        field(&frame, "sessionId"),
        &json!({ "name": "sessionId", "type": "string", "role": "dimension", "key": true,
                 "label": { "ja": "セッションの id", "en": "Session id" }, "entity": "session", "hidden": true })
    );
    assert_eq!(
        field(&frame, "compactWindow"),
        &json!({ "name": "compactWindow", "type": "string", "role": "dimension",
                 "label": { "ja": "圧縮の窓", "en": "Compact window" },
                 "description": {
                     "ja": "セッションのラベル tpm.compact-window の字（文脈を圧縮する窓の設定）。ラベルの無いセッションは（無し）",
                     "en": "The session's label tpm.compact-window (the window setting for context compaction). （無し） when the session has no such label" } })
    );
    assert_eq!(
        field(&frame, "cost"),
        &json!({ "name": "cost", "type": "number", "role": "measure", "currency": "USD",
                 "label": { "ja": "金額 (USD)", "en": "Cost (USD)" },
                 "log": true, "floor": 0.001, "decimals": { "min": 2, "max": 4 } })
    );
    assert_eq!(
        field(&frame, "costPerResponse"),
        &json!({ "name": "costPerResponse", "type": "number", "role": "measure", "currency": "USD",
                 "label": { "ja": "1 リクエストあたりの金額 (USD)", "en": "Cost/request (USD)" },
                 "log": true, "floor": 0.0001, "decimals": { "min": 3, "max": 4 },
                 "description": { "ja": "金額 ÷ リクエスト数", "en": "Cost ÷ requests" },
                 "aggregate": { "ratio": ["cost", "apiRequestCount"] } })
    );
    for (name, ja, en) in [
        (
            "cacheReadCost",
            "cache 読みの金額 (USD)",
            "Cache read cost (USD)",
        ),
        (
            "cacheWriteCost",
            "cache 書きの金額 (USD)",
            "Cache write cost (USD)",
        ),
        ("outputCost", "出力の金額 (USD)", "Output cost (USD)"),
        ("inputCost", "入力の金額 (USD)", "Input cost (USD)"),
    ] {
        assert_eq!(
            field(&frame, name),
            &json!({ "name": name, "type": "number", "role": "measure", "currency": "USD",
                     "label": { "ja": ja, "en": en }, "log": true, "floor": 0.000001, "decimals": { "min": 2, "max": 6 } })
        );
    }
    for (name, ja, en) in [
        ("inputTokens", "入力トークン", "Input tokens"),
        ("outputTokens", "出力トークン", "Output tokens"),
        ("cacheReadTokens", "cache 読みトークン", "Cache read tokens"),
        (
            "cacheWriteTokens",
            "cache 書きトークン",
            "Cache write tokens",
        ),
    ] {
        assert_eq!(
            field(&frame, name),
            &json!({ "name": name, "type": "integer", "role": "measure", "unit": "{token}", "log": true,
                     "label": { "ja": ja, "en": en } })
        );
    }
    assert_eq!(
        field(&frame, "apiRequestCount"),
        &json!({ "name": "apiRequestCount", "type": "integer", "role": "measure", "unit": "{request}",
                 "label": { "ja": "リクエスト数", "en": "Requests" }, "log": true,
                 "description": {
                     "ja": "API リクエストの数（model に送った頼みの数。人のプロンプトの数ではない）",
                     "en": "Number of API requests sent to the model (not the number of prompts)" } })
    );
    for (name, ja, en) in [
        ("role", "役割", "Role"),
        ("key", "課題", "Task"),
        ("session", "セッション", "Session"),
        ("agent", "agent type", "Agent type"),
        (
            "peakTotalInputTokens",
            "最大の total input tokens",
            "Max total input tokens",
        ),
        (
            "totalInputTokens",
            "total input tokens の和",
            "Sum of total input tokens",
        ),
        (
            "totalInputTokensPerRequest",
            "1 リクエストあたりの total input tokens",
            "Total input tokens per request",
        ),
    ] {
        assert_eq!(
            field(&frame, name)["label"],
            json!({ "ja": ja, "en": en }),
            "{name}"
        );
    }
    let peak = field(&frame, "peakTotalInputTokens");
    assert_eq!(peak["aggregate"], "max");
    assert_eq!(peak["unit"], "{token}");
    assert!(peak.get("log").is_none(), "{peak}");
    assert!(
        peak["description"]["en"].as_str().is_some_and(
            |s| s.starts_with("The largest total input tokens of a single API request")
        ),
        "{peak}"
    );
    let total = field(&frame, "totalInputTokens");
    assert_eq!(total["log"], true);
    assert!(total.get("aggregate").is_none(), "{total}");
    let per = field(&frame, "totalInputTokensPerRequest");
    assert_eq!(
        per["aggregate"],
        json!({ "ratio": ["totalInputTokens", "apiRequestCount"] })
    );
    assert_eq!(per["type"], "integer");
    // 用語と link と解説の手がかりは、設定があるときだけ（この試験の castlist には無い）。
    for f in frame["fields"].as_array().expect("fields") {
        assert!(f.get("term").is_none() && f.get("links").is_none(), "{f}");
    }
}

fn tables() -> Value {
    json!([
        { "name": "usage", "label": { "ja": "使用量", "en": "Usage" } },
        { "name": "events", "label": { "ja": "出来事", "en": "Events" } },
        { "name": "work", "label": { "ja": "仕事", "en": "Work" } },
    ])
}

fn join(id: &str, ja: &str, en: &str, other: &str) -> Value {
    json!({
        "id": id,
        "label": { "ja": ja, "en": en },
        "tables": [
            { "source": "castlist", "table": "usage" },
            { "source": "castlist", "table": other },
        ],
        "on": "session",
        "require": { "left": 0 },
    })
}

#[tokio::test]
async fn the_hints_name_the_tables_the_views_and_the_joins() {
    let app = App::start().await;
    let usage_events = join(
        "usage-events",
        "セッションごとの使用量と出来事の数",
        "Usage and event count by session",
        "events",
    );
    let usage_work = join(
        "usage-work",
        "セッションごとの使用量と仕事",
        "Usage and work by session",
        "work",
    );

    let (_, usage) = read_frame(&app, &window()).await;
    assert_eq!(
        usage["hints"],
        json!({
            "tables": tables(),
            "views": ["scatter", "space"],
            "defaults": {
                "scatter": { "x": "time", "y": "cost", "color": "model", "size": "outputTokens" },
                "space": { "x": "model", "y": "role", "z": "outputTokens", "color": "cost",
                           "size": "apiRequestCount" },
            },
            "primary": "cost",
            "joined": [usage_events, usage_work],
            "appendOnly": true,
        })
    );

    let (_, events) = read_frame(&app, &format!("{}&table=events", window())).await;
    assert_eq!(conforms(&events), 0);
    assert_eq!(events["table"], "events");
    assert_eq!(
        events["hints"],
        json!({
            "tables": tables(),
            "views": ["scatter", "space"],
            "defaults": {
                "scatter": { "x": "time", "y": "session", "color": "type", "size": "events" },
                "space": { "x": "type", "y": "session", "z": "events", "color": "type", "size": "events" },
            },
            "primary": "events",
            "joined": [usage_events],
            "appendOnly": true,
        })
    );

    let (_, work) = read_frame(&app, &format!("{}&table=work", window())).await;
    assert_eq!(conforms(&work), 0);
    assert_eq!(work["table"], "work");
    assert_eq!(
        work["hints"],
        json!({
            "tables": tables(),
            "views": ["scatter", "space"],
            "defaults": {
                "scatter": { "x": "time", "y": "session", "color": "kind", "size": "work" },
                "space": { "x": "kind", "y": "session", "z": "work", "color": "verdict", "size": "work" },
            },
            "primary": "work",
            "joined": [usage_work],
            "appendOnly": true,
        })
    );
}

#[tokio::test]
async fn the_events_table_has_one_row_per_event() {
    let app = App::start().await;
    let (a, a_name) = session(&app, "se", "s-1", json!({ "project": "castlist" })).await;
    // 登録の出来事（entered）は今の時刻なので、窓の外。
    app.event_at("e-1", &a, "compacted", "{}", "2026-11-24T00:00:00.000Z")
        .await;
    app.event_at("e-2", &a, "exited", "{}", "2026-11-24T23:59:59.999Z")
        .await;
    app.event_at("e-3", &a, "closed", "{}", "2026-11-25T00:00:00.000Z")
        .await;

    let (_, frame) = read_frame(&app, &format!("{}&table=events", window())).await;
    assert_eq!(conforms(&frame), 2, "{frame}");
    assert_eq!(
        frame["fields"],
        json!([
            { "name": "time", "type": "datetime", "role": "time",
              "label": { "ja": "時刻", "en": "Time" }, "bucket": "PT10M" },
            { "name": "session", "type": "string", "role": "dimension",
              "label": { "ja": "セッション", "en": "Session" } },
            { "name": "sessionId", "type": "string", "role": "dimension", "key": true,
              "label": { "ja": "セッションの id", "en": "Session id" }, "entity": "session", "hidden": true },
            { "name": "type", "type": "string", "role": "dimension", "key": true,
              "label": { "ja": "出来事の種類", "en": "Event type" },
              "description": {
                  "ja": "castlist が受けたセッションの出来事の種類（entered・compacted・cleared・exited・closed など）",
                  "en": "Kind of session event castlist received (entered, compacted, cleared, exited, closed, ...)" } },
            { "name": "events", "type": "integer", "role": "measure", "unit": "{event}",
              "label": { "ja": "出来事の数", "en": "Events" } },
        ])
    );
    assert_eq!(
        frame["values"],
        json!([
            ["2026-11-24T00:00:00.000Z", "2026-11-24T23:59:59.999Z"],
            [a_name, a_name],
            [a, a],
            ["compacted", "exited"],
            [1, 1],
        ])
    );
}

#[tokio::test]
async fn the_work_table_counts_kinds_and_verdicts() {
    let app = App::start().await;
    let (a, a_name) = session(
        &app,
        "se",
        "s-1",
        json!({ "project": "castlist", "tpm.compact-window": "200000" }),
    )
    .await;
    let (b, _) = session(&app, "st", "s-2", json!({ "project": "castlist" })).await;
    app.work_at("w-1", &a, "2026-11-24T01:00:00.000Z", &at(0))
        .await;
    for (id, kind, at, verdict, round, target_kind, incident) in [
        ("w-2", "review", "02", "'reject'", "2", "'pr'", "null"),
        ("w-3", "review", "03", "'concerns'", "null", "null", "null"),
        ("w-4", "merged", "04", "null", "null", "'pr'", "null"),
        ("w-5", "incident", "05", "null", "null", "null", "'safety'"),
    ] {
        let target = if target_kind == "null" { "null" } else { "'x'" };
        app.execute(&format!(
            "insert into work(id, issuer, session_id, kind, occurred_at, key, verdict, round, target, target_kind,
               incident_type, sent_at, received_at, clock_skew, body_hash)
             values('{id}', 'tpm', '{b}', '{kind}', '2026-11-24T{at}:00:00.000Z', 'AI-75', {verdict}, {round},
               {target}, {target_kind}, {incident}, '2026-11-24T{at}:00:00.000Z', '2026-11-24T{at}:00:00.000Z', 0, 'x')"
        ))
        .await;
    }
    // 窓の外。
    app.work_at("w-6", &a, "2026-11-25T00:00:00.000Z", &at(0))
        .await;

    let (_, frame) = read_frame(&app, &format!("{}&table=work", window())).await;
    assert_eq!(conforms(&frame), 5, "{frame}");
    assert_eq!(
        names(&frame),
        [
            "time",
            "session",
            "sessionId",
            "compactWindow",
            "key",
            "kind",
            "verdict",
            "targetKind",
            "work",
            "reviews",
            "rejects",
            "concerns",
            "dones",
            "merges",
            "incidents",
            "rounds",
            "rejectRate",
            "roundsPerReview",
        ]
    );
    assert_eq!(column(&frame, "time")[0], "2026-11-24T01:00:00.000Z");
    assert_eq!(column(&frame, "session")[0], json!(a_name));
    assert_eq!(column(&frame, "sessionId")[1], json!(b));
    let cells = |name: &str| Value::Array(column(&frame, name).clone());
    assert_eq!(
        cells("compactWindow"),
        json!(["200000", NO_NAME, NO_NAME, NO_NAME, NO_NAME])
    );
    assert_eq!(
        cells("key"),
        json!(["t-test", "AI-75", "AI-75", "AI-75", "AI-75"])
    );
    assert_eq!(
        cells("kind"),
        json!(["done", "review", "review", "merged", "incident"])
    );
    assert_eq!(
        cells("verdict"),
        json!([null, "reject", "concerns", null, null])
    );
    assert_eq!(cells("targetKind"), json!([null, "pr", null, "pr", null]));
    assert_eq!(cells("work"), json!([1, 1, 1, 1, 1]));
    assert_eq!(cells("reviews"), json!([0, 1, 1, 0, 0]));
    assert_eq!(cells("rejects"), json!([0, 1, 0, 0, 0]));
    assert_eq!(cells("concerns"), json!([0, 0, 1, 0, 0]));
    assert_eq!(cells("dones"), json!([1, 0, 0, 0, 0]));
    assert_eq!(cells("merges"), json!([0, 0, 0, 1, 0]));
    assert_eq!(cells("incidents"), json!([0, 0, 0, 0, 1]));
    assert_eq!(cells("rounds"), json!([0, 2, 0, 0, 0]));
    assert_eq!(cells("rejectRate"), json!([null, null, null, null, null]));
    assert_eq!(
        cells("roundsPerReview"),
        json!([null, null, null, null, null])
    );

    assert_eq!(
        field(&frame, "key"),
        &json!({ "name": "key", "type": "string", "role": "dimension",
                 "label": { "ja": "課題", "en": "Task" } })
    );
    assert_eq!(
        field(&frame, "kind"),
        &json!({ "name": "kind", "type": "string", "role": "dimension", "key": true,
                 "label": { "ja": "仕事の種類", "en": "Work kind" },
                 "description": {
                     "ja": "castlist が受けた仕事の出来事の種類（review・done・merged・incident）",
                     "en": "Kind of work event castlist received (review, done, merged, incident)" } })
    );
    assert_eq!(
        field(&frame, "verdict"),
        &json!({ "name": "verdict", "type": "string", "role": "dimension",
                 "label": { "ja": "レビューの答え", "en": "Verdict" },
                 "description": {
                     "ja": "レビューの答え（approve・concerns・reject・not-assessed）。レビューでない行は値が無い",
                     "en": "Review verdict (approve, concerns, reject, not-assessed). Empty for rows that are not reviews" } })
    );
    assert_eq!(
        field(&frame, "targetKind"),
        &json!({ "name": "targetKind", "type": "string", "role": "dimension",
                 "label": { "ja": "先の種類", "en": "Target kind" },
                 "description": {
                     "ja": "レビューや merge の先の種類（page・pr）。送られた時だけ",
                     "en": "Kind of the reviewed or merged target (page, pr). Only when sent" } })
    );
    for (name, unit, ja, en, ja_text, en_text) in [
        (
            "work",
            "{event}",
            "仕事の数",
            "Work",
            "仕事の出来事の数（どの種類も 1 つ）",
            "Number of work events (any kind)",
        ),
        (
            "reviews",
            "{review}",
            "レビューの数",
            "Reviews",
            "種類が review の行の数",
            "Number of rows of kind review",
        ),
        (
            "rejects",
            "{review}",
            "差し戻しの数",
            "Rejects",
            "答えが reject のレビューの数",
            "Number of reviews with verdict reject",
        ),
        (
            "concerns",
            "{review}",
            "懸念の数",
            "Concerns",
            "答えが concerns のレビューの数",
            "Number of reviews with verdict concerns",
        ),
        (
            "dones",
            "{event}",
            "終えた数",
            "Done",
            "種類が done の行の数",
            "Number of rows of kind done",
        ),
        (
            "merges",
            "{event}",
            "merge の数",
            "Merges",
            "種類が merged の行の数",
            "Number of rows of kind merged",
        ),
        (
            "incidents",
            "{incident}",
            "件の数",
            "Incidents",
            "種類が incident の行の数（台帳の件）",
            "Number of rows of kind incident (ledger incidents)",
        ),
        (
            "rounds",
            "{round}",
            "レビューの回の和",
            "Review rounds",
            "レビューの行の round（何回目のレビューか）の和。round の無いレビューは 0",
            "Sum of round (which review round) over review rows. 0 for reviews without round",
        ),
    ] {
        assert_eq!(
            field(&frame, name),
            &json!({ "name": name, "type": "integer", "role": "measure", "unit": unit,
                     "label": { "ja": ja, "en": en },
                     "description": { "ja": ja_text, "en": en_text } })
        );
    }
    assert_eq!(
        field(&frame, "rejectRate"),
        &json!({ "name": "rejectRate", "type": "number", "role": "measure", "decimals": 2,
                 "label": { "ja": "差し戻しの率", "en": "Reject rate" },
                 "description": {
                     "ja": "差し戻しの数 ÷ レビューの数（レビューが 0 なら無い）",
                     "en": "Rejects ÷ reviews (empty when there are no reviews)" },
                 "aggregate": { "ratio": ["rejects", "reviews"] } })
    );
    assert_eq!(
        field(&frame, "roundsPerReview"),
        &json!({ "name": "roundsPerReview", "type": "number", "role": "measure", "unit": "{round}",
                 "decimals": 2,
                 "label": { "ja": "レビュー 1 つあたりの回", "en": "Rounds per review" },
                 "description": {
                     "ja": "レビューの回の和 ÷ レビューの数（レビューが 0 なら無い）",
                     "en": "Review rounds ÷ reviews (empty when there are no reviews)" },
                 "aggregate": { "ratio": ["rounds", "reviews"] } })
    );
}

/// 表ごとの、行をまとめて足す SQL（`{last}` と `{session}` を埋める）。時刻は 500 行ごとに 1 秒進み、同じ時刻の行が並ぶ。
fn bulk(table: &str, session: &str, last: usize) -> String {
    let n =
        format!("with recursive n(i) as (select 0 union all select i + 1 from n where i < {last})");
    let time =
        "strftime('%Y-%m-%dT%H:%M:%fZ', '2026-11-24T00:00:00Z', '+' || (i / 500) || ' seconds')";
    match table {
        "events" => format!(
            "{n} insert into events(id, session_id, type, detail, sent_at, received_at, clock_skew, body_hash)
             select 'g-' || i, '{session}', 'compacted', '{{}}', {time}, {time}, 0, 'x' from n"
        ),
        "work" => format!(
            "{n} insert into work(id, issuer, session_id, kind, occurred_at, key, sent_at, received_at, clock_skew, body_hash)
             select 'g-' || i, 'tpm', '{session}', 'done', {time}, 't-test', {time}, {time}, 0, 'x' from n"
        ),
        _ => format!(
            "{n} insert into usage(id, session_id, model_id, speed, service_tier, from_at, to_at, api_request_count,
               input_tokens, output_tokens, cache_read_tokens, cache_write_5m_tokens, cache_write_1h_tokens,
               web_search_requests, web_fetch_requests, cost_micro_usd, peak_total_input_tokens, buckets,
               sent_at, received_at, clock_skew, body_hash, input_cost_micro_usd, output_cost_micro_usd,
               cache_read_cost_micro_usd, cache_write_5m_cost_micro_usd, cache_write_1h_cost_micro_usd)
             select 'g-' || i, '{session}', (select id from models where name = 'claude-opus-5-5'), 'standard', 'standard',
               {time}, {time}, 1, i, 2, 3, 4, 5, 0, 0, 15, 12,
               '[{{\"apiRequestCount\":1,\"bucket\":0,\"costMicroUsd\":15}}]',
               {time}, {time}, 0, 'x', 1, 2, 3, 4, 5 from n"
        ),
    }
}

/// ページを継ぐと、窓の行がみな 1 度ずつ出る。どのページも 3.5 MiB に収まり、切ったページは上限の近くまで詰まっている。
#[tokio::test]
async fn following_next_reads_every_row_of_the_window_once() {
    for (table, total) in [
        ("usage", 50_000_usize),
        ("events", 100_000),
        ("work", 60_000),
    ] {
        let app = App::start().await;
        let (a, _) = session(&app, "se", "s-1", json!({ "project": "castlist" })).await;
        app.execute(
            "insert into models(name, first_seen_at) values('claude-opus-5-5', '2026-11-24T00:00:00.000Z')
             on conflict(name) do nothing",
        )
        .await;
        app.execute(&bulk(table, &a, total - 1)).await;

        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        let mut order: Vec<String> = Vec::new();
        let mut first: Option<Value> = None;
        let mut next: Option<String> = None;
        let mut pages = 0;
        loop {
            let query = match &next {
                Some(n) => format!("{}&table={table}&next={n}", window()),
                None => format!("{}&table={table}", window()),
            };
            let (size, frame) = read_frame(&app, &query).await;
            pages += 1;
            assert!(pages <= 16, "{table}: ページが終わらない");
            assert!(size <= FRAME_MAX, "{table}: {size} bytes");
            let rows = conforms(&frame);
            assert!(rows > 0, "{table}: 空のページ");
            assert_eq!(frame["truncated"], false, "{table}");
            for time in column(&frame, "time") {
                let time = time.as_str().expect("time").to_owned();
                *seen.entry(time.clone()).or_default() += 1;
                order.push(time);
            }
            match &first {
                None => first = Some(frame.clone()),
                // 2 ページ目からも、列と手がかりは 1 ページ目と同じ。
                Some(first) => {
                    assert_eq!(frame["fields"], first["fields"], "{table}");
                    assert_eq!(frame["hints"], first["hints"], "{table}");
                }
            }
            next = frame["next"].as_str().map(str::to_owned);
            if next.is_none() {
                break;
            }
            assert!(
                size > FRAME_MAX * 9 / 10,
                "{table}: 切ったページが {size} bytes"
            );
        }
        assert!(pages >= 2, "{table}: {pages} ページ");
        assert_eq!(order.len(), total, "{table}");
        assert_eq!(seen.len(), total / 500, "{table}");
        assert!(seen.values().all(|n| *n == 500), "{table}");
        assert!(order.is_sorted(), "{table}: 時刻の順でない");
        if table == "usage" {
            // 同じ時刻の中は、足した順（通し番号の順）。inputTokens に足した順の数を入れてある。
            let (_, frame) = read_frame(&app, &window()).await;
            let tokens: Vec<i64> = column(&frame, "inputTokens")
                .iter()
                .map(|v| v.as_i64().expect("数"))
                .collect();
            assert!(tokens.is_sorted(), "通し番号の順でない");
        }
    }
}

async fn refused(app: &App, query: &str) -> String {
    let uri = format!("/api/frames/usage?{query}");
    let (status, headers, body) = app.get(&uri).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {body}");
    assert_eq!(error_type(&headers), "ValidationException", "{uri}");
    body["message"].as_str().expect("message").to_owned()
}

#[tokio::test]
async fn the_window_is_at_most_366_days() {
    let app = App::start().await;
    // 366 日ちょうどは通る。
    let (_, frame) = read_frame(&app, "from=2026-01-01T00:00:00Z&to=2027-01-02T00:00:00Z").await;
    assert_eq!(conforms(&frame), 0);
    for table in ["usage", "events", "work"] {
        let message = refused(
            &app,
            &format!("from=2026-01-01T00:00:00Z&to=2027-01-02T00:00:00.001Z&table={table}"),
        )
        .await;
        assert!(message.contains("366"), "{message}");
    }
    // from と to は要る。読めない時刻は断る。
    for query in [
        "to=2026-11-25T00:00:00Z",
        "from=2026-11-24T00:00:00Z",
        "from=yesterday&to=2026-11-25T00:00:00Z",
    ] {
        let (status, _, body) = app.get(&format!("/api/frames/usage?{query}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}: {body}");
    }
}

#[tokio::test]
async fn a_window_that_ends_before_it_starts_is_empty() {
    let app = App::start().await;
    let (a, _) = session(&app, "se", "s-1", json!({ "project": "castlist" })).await;
    usage_row(&app, "u-1", &a, "2026-11-24T00:00:00.000Z", "null").await;
    for table in ["usage", "events", "work"] {
        for (from, to) in [(TO, FROM), (FROM, FROM)] {
            let (_, frame) = read_frame(&app, &format!("from={from}&to={to}&table={table}")).await;
            assert_eq!(conforms(&frame), 0, "{table}: {frame}");
            assert!(frame.get("next").is_none_or(Value::is_null), "{frame}");
        }
    }
}

#[tokio::test]
async fn an_unknown_table_and_a_foreign_next_are_refused() {
    let app = App::start().await;
    let message = refused(&app, &format!("{}&table=comments", window())).await;
    assert!(
        message.contains("usage") && message.contains("events") && message.contains("work"),
        "{message}"
    );
    // 表の名は、字のとおりに比べる。
    refused(&app, &format!("{}&table=Usage", window())).await;
    refused(&app, &format!("{}&table=", window())).await;

    // 崩れた next。
    for next in ["zz", "6672616d65", ""] {
        let message = refused(&app, &format!("{}&next={next}", window())).await;
        assert!(message.contains("next"), "{message}");
    }

    // ほかの表の next と、ほかの検索の nextToken。
    let (a, _) = session(&app, "se", "s-1", json!({ "project": "castlist" })).await;
    app.execute(&bulk("events", &a, 59_999)).await;
    let (_, events) = read_frame(&app, &format!("{}&table=events", window())).await;
    let next = events["next"].as_str().expect("next").to_owned();
    for table in ["usage", "work"] {
        let message = refused(&app, &format!("{}&table={table}&next={next}", window())).await;
        assert!(message.contains("next"), "{message}");
    }
    let (status, _, listed) = app.get("/api/events?limit=1").await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let token = listed["nextToken"].as_str().expect("nextToken");
    refused(&app, &format!("{}&table=events&next={token}", window())).await;
}

#[tokio::test]
async fn a_foreign_host_is_refused() {
    let app = App::start().await;
    let request = Request::get(format!("/api/frames/usage?{}", window()))
        .header(header::HOST, "evil.example")
        .body(Body::empty())
        .expect("request");
    let (status, _, _) = app.send_bytes(request).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// ページの SQL は、時刻の索引で窓を引く（表を端から読まない。並べ直しの一時の木も作らない）。
/// 見るのは、統計（`sqlite_stat1`）の無い DB の計画（castlist は統計を取らない。取り始めたら、統計の在る DB でも見る）。
#[tokio::test]
async fn the_page_lookups_use_the_time_index_without_sorting() {
    let app = App::start().await;
    for (name, index) in [
        ("usage_frame_usage", "usage_to"),
        ("usage_frame_events", "events_received"),
        ("usage_frame_work", "work_occurred"),
    ] {
        let (_, sql) = LOOKUPS
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("LOOKUPS に {name} が無い"));
        let plan: Vec<(i64, i64, i64, String)> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!("explain query plan {sql}")))
                .fetch_all(app.db.read())
                .await
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        let details: Vec<&str> = plan.iter().map(|(_, _, _, d)| d.as_str()).collect();
        assert!(
            details.iter().any(|d| d.contains(index)),
            "{name}: {details:#?}"
        );
        assert!(
            !details
                .iter()
                .any(|d| d.starts_with("SCAN") || d.contains("TEMP B-TREE")),
            "{name}: {details:#?}"
        );
    }
}
