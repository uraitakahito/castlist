//! POST /v1/logs（Claude Code の計測の出来事の受け口）と GetToolUseFrame（道具の呼びの frame）の振る舞い（処理より先に書く。
//! AI-60）。試験ごとに一時の DB を作り、Router を通して要求を送り、DB の行を見る。たくさんの行は DB に直に置く。
//!
//! 受け口は OTLP/HTTP の JSON（ExportLogsServiceRequest）を受け、`claude_code.tool_result` と `claude_code.api_request` の、
//! 許した属性だけを残す。本文の形は、claude 2.1.340 が送った物（試しで見た形。`success` や大きさが字で来る・
//! `event.sequence` が数で来る）に合わせる。
//!
//! frame の形は、heptascope の受け渡しの JSON Schema の写し（`tests/heptascope-1.schema.json`。tests/request_intervals.rs の頭）で見る。
mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use castlist::db::LOOKUPS;
use common::{App, ai, error_type, scalar};
use serde_json::{Value, json};

/// 出来事の時刻（UTC の 2026-11-24 の 10 時台と 11 時台）。
const T10: &str = "2026-11-24T10:05:00.123Z";
const T11: &str = "2026-11-24T11:30:00.000Z";
/// 上の時刻を含む 1 日の窓。
const DAY: &str = "from=2026-11-24T00:00:00Z&to=2026-11-25T00:00:00Z";
/// frame の答えの大きさの上限（3.5 MiB）。
const FRAME_MAX: usize = 3_670_016;

/// 表に残してはいけない字（送り手が載せてくる、アカウント・path・命令の中身）。
const SECRETS: &[&str] = &[
    "someone@example.com",
    "acct-0b1c",
    "org-9f2e",
    "/Users/someone/projects/secret",
    "rm -rf /secret",
    "req_011secret",
    "prompt-7d1a",
    "my-private-agent",
];

fn s(value: &str) -> Value {
    json!({ "stringValue": value })
}

fn attr(key: &str, value: Value) -> Value {
    json!({ "key": key, "value": value })
}

/// どの出来事にも付いてくる属性（会話の id・時刻・通し番号と、残してはいけない物）。
fn common_attrs(name: &str, session: &str, seq: i64, at: &str) -> Vec<Value> {
    vec![
        attr("event.name", s(name)),
        attr("event.timestamp", s(at)),
        attr("event.sequence", json!({ "intValue": seq })),
        attr("session.id", s(session)),
        attr("user.email", s("someone@example.com")),
        attr("user.account_uuid", s("acct-0b1c")),
        attr("user.account_id", s("acct-0b1c")),
        attr("organization.id", s("org-9f2e")),
        attr("terminal.type", s("xterm-ghostty")),
        attr(
            "workspace.host_paths",
            json!({ "arrayValue": { "values": [s("/Users/someone/projects/secret")] } }),
        ),
        attr("prompt.id", s("prompt-7d1a")),
        attr("request_id", s("req_011secret")),
    ]
}

fn record(name: &str, attrs: Vec<Value>) -> Value {
    json!({
        "timeUnixNano": "1764064000123000000",
        "observedTimeUnixNano": "1764064000123000000",
        "body": s(&format!("claude_code.{name}")),
        "attributes": attrs,
    })
}

/// 道具の呼び 1 つ（`tool_result`。success と長さと大きさは、claude 2.1.340 のとおり字で来る）。
fn tool(session: &str, seq: i64, at: &str, name: &str, id: &str, success: &str) -> Value {
    let mut attrs = common_attrs("tool_result", session, seq, at);
    attrs.extend([
        attr("tool_name", s(name)),
        attr("tool_use_id", s(id)),
        attr("success", s(success)),
        attr("duration_ms", s("12")),
        attr("tool_input_size_bytes", s("40")),
        attr("tool_result_size_bytes", s("300")),
        attr("tool_parameters", s(r#"{"command":"rm -rf /secret"}"#)),
        attr("error", s("rm -rf /secret: denied")),
        attr("decision_type", s("accept")),
    ]);
    record("tool_result", attrs)
}

/// リクエスト 1 つ（`api_request`）。
fn request(session: &str, seq: i64, at: &str, model: &str, query_source: &str) -> Value {
    let mut attrs = common_attrs("api_request", session, seq, at);
    attrs.extend([
        attr("model", s(model)),
        attr("query_source", s(query_source)),
        attr("effort", s("medium")),
        attr("speed", s("normal")),
        attr("duration_ms", json!({ "intValue": 2048 })),
        attr("cost_usd", json!({ "doubleValue": 0.25 })),
        attr("input_tokens", json!({ "intValue": 1000 })),
        attr("agent.name", s("my-private-agent")),
        attr("client_request_id", s("req_011secret")),
    ]);
    record("api_request", attrs)
}

/// 残さない出来事 1 つ。
fn other_event(name: &str, session: &str, seq: i64) -> Value {
    let mut attrs = common_attrs(name, session, seq, T10);
    attrs.push(attr("prompt", s("rm -rf /secret")));
    record(name, attrs)
}

/// 記録の並びを、ExportLogsServiceRequest の本文に包む。
fn logs(records: Vec<Value>) -> Value {
    json!({
        "resourceLogs": [{
            "resource": { "attributes": [
                attr("service.name", s("claude-code")),
                attr("host.name", s("/Users/someone/projects/secret")),
            ] },
            "scopeLogs": [{
                "scope": { "name": "com.anthropic.claude_code.events", "version": "2.1.340" },
                "logRecords": records,
            }],
        }],
    })
}

/// /v1/logs への POST（Host は castlist の口）。本文は呼び手が付ける。
fn post_logs(content_type: &str) -> axum::http::request::Builder {
    Request::post("/v1/logs")
        .header(header::HOST, "127.0.0.1:8802")
        .header(header::CONTENT_TYPE, content_type)
}

/// 本文を JSON で送り、状態と答えの JSON を返す。
async fn send(app: &App, body: &Value) -> (StatusCode, Value) {
    let request = post_logs("application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let (status, _, text) = app.send(request).await;
    let answer = serde_json::from_str(&text).unwrap_or(Value::String(text));
    (status, answer)
}

/// 送って 200 と `{}` を見る。
async fn accepted(app: &App, body: &Value) {
    let (status, answer) = send(app, body).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer, json!({}), "断った記録は無いはず");
}

/// 表の行を、列の名と値の JSON にして、seq の順に返す。
async fn rows(app: &App) -> Vec<Value> {
    app.column::<String>(
        "select json_object('session', claude_session_id, 'seq', event_seq, 'at', at, 'kind', kind, 'tool', tool,
                            'fromCode', from_code, 'success', success, 'durationMs', duration_ms,
                            'inputBytes', input_bytes, 'resultBytes', result_bytes, 'model', model,
                            'querySource', query_source, 'effort', effort, 'speed', speed)
         from tool_events order by seq",
    )
    .await
    .into_iter()
    .map(|row| serde_json::from_str(&row).unwrap())
    .collect()
}

// --- POST /v1/logs ---

#[tokio::test]
async fn tool_result_and_api_request_are_stored_with_the_allowed_attributes_only() {
    let app = App::start().await;
    accepted(
        &app,
        &logs(vec![
            tool("s-1", 3, T10, "Bash", "toolu_01abc", "true"),
            request("s-1", 4, T10, "claude-opus-5-5", "repl_main_thread"),
        ]),
    )
    .await;
    assert_eq!(
        rows(&app).await,
        vec![
            json!({
                "session": "s-1", "seq": 3, "at": T10, "kind": "tool", "tool": "Bash", "fromCode": 0,
                "success": 1, "durationMs": 12, "inputBytes": 40, "resultBytes": 300, "model": null,
                "querySource": null, "effort": null, "speed": null,
            }),
            json!({
                "session": "s-1", "seq": 4, "at": T10, "kind": "request", "tool": null, "fromCode": null,
                "success": null, "durationMs": 2048, "inputBytes": null, "resultBytes": null,
                "model": "claude-opus-5-5", "querySource": "main", "effort": "medium", "speed": "normal",
            }),
        ]
    );
    // 列は決めた物だけ（アカウント・path・id・額・トークンの列は無い）。
    let columns: Vec<String> = app
        .column("select name from pragma_table_info('tool_events') order by cid")
        .await;
    assert_eq!(
        columns,
        [
            "seq",
            "claude_session_id",
            "event_seq",
            "at",
            "kind",
            "tool",
            "from_code",
            "success",
            "duration_ms",
            "input_bytes",
            "result_bytes",
            "model",
            "query_source",
            "effort",
            "speed",
            "received_at",
        ]
    );
    // 残してはいけない字は、どの列にも無い。
    let dump: String = scalar(
        &app,
        "select group_concat(coalesce(claude_session_id, '') || '|' || coalesce(tool, '') || '|' || coalesce(model, '')
                             || '|' || coalesce(query_source, '') || '|' || coalesce(effort, '') || '|'
                             || coalesce(speed, '') || '|' || at || '|' || received_at, '\n')
         from tool_events",
    )
    .await;
    for secret in SECRETS {
        assert!(!dump.contains(secret), "{secret} が残った: {dump}");
    }
    let received: String = scalar(&app, "select received_at from tool_events limit 1").await;
    assert_eq!(received.len(), 24, "{received}");
    assert!(received.ends_with('Z'), "{received}");
}

#[tokio::test]
async fn numbers_and_flags_are_read_from_strings_and_from_json_values() {
    let app = App::start().await;
    let mut both = tool("s-1", 5, T10, "Read", "toolu_02", "true");
    // OTLP の JSON の intValue は字でも数でも来る。success は真偽の値でも来る。
    for a in both["attributes"].as_array_mut().unwrap() {
        match a["key"].as_str().unwrap() {
            "event.sequence" => a["value"] = json!({ "intValue": "5" }),
            "success" => a["value"] = json!({ "boolValue": false }),
            "duration_ms" => a["value"] = json!({ "intValue": "7" }),
            "tool_input_size_bytes" => a["value"] = json!({ "intValue": 8 }),
            "tool_result_size_bytes" => a["value"] = json!({ "doubleValue": 9.0 }),
            _ => {}
        }
    }
    accepted(&app, &logs(vec![both])).await;
    let row = &rows(&app).await[0];
    assert_eq!(row["seq"], 5);
    assert_eq!(row["success"], 0);
    assert_eq!(row["durationMs"], 7);
    assert_eq!(row["inputBytes"], 8);
    assert_eq!(row["resultBytes"], 9);
}

/// 無くてもよい数（長さ・入りと結果の大きさ）は、小数なら丸め、読めないか負なら空にして、記録は残す（レビュー #1550 の 3）。
#[tokio::test]
async fn optional_numbers_that_cannot_be_read_are_left_empty_and_the_record_is_kept() {
    let app = App::start().await;
    let mut odd = tool("s-1", 5, T10, "Read", "toolu_02", "true");
    for a in odd["attributes"].as_array_mut().unwrap() {
        match a["key"].as_str().unwrap() {
            "duration_ms" => a["value"] = json!({ "doubleValue": 12.5 }),
            "tool_input_size_bytes" => a["value"] = s("many"),
            "tool_result_size_bytes" => a["value"] = json!({ "intValue": "-3" }),
            _ => {}
        }
    }
    let mut text = request("s-1", 6, T10, "claude-opus-5-5", "main");
    for a in text["attributes"].as_array_mut().unwrap() {
        if a["key"] == "duration_ms" {
            a["value"] = s("40.4");
        }
    }
    accepted(&app, &logs(vec![odd, text])).await;
    let rows = rows(&app).await;
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0]["durationMs"], 13);
    assert_eq!(rows[0]["inputBytes"], Value::Null);
    assert_eq!(rows[0]["resultBytes"], Value::Null);
    assert_eq!(rows[1]["durationMs"], 40);
}

/// session.id は英数字と `-` の 128 字まで。NUL や空白の入った記録だけを断り、同じ本文のほかの記録は残す（レビュー #1550 の 2）。
#[tokio::test]
async fn a_session_id_out_of_shape_rejects_that_record_only() {
    let app = App::start().await;
    let (status, answer) = send(
        &app,
        &logs(vec![
            tool("s-1", 1, T10, "Bash", "toolu_01", "true"),
            tool("\u{0}s-2", 1, T10, "Bash", "toolu_01", "true"),
            tool("s 3", 1, T10, "Bash", "toolu_01", "true"),
            tool("s-4\n", 1, T10, "Bash", "toolu_01", "true"),
            tool(
                "5f0c6a2e-1b7d-4c1e-9a43-1d2f3e4a5b6c",
                1,
                T10,
                "Bash",
                "toolu_01",
                "true",
            ),
        ]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(
        answer["partialSuccess"]["rejectedLogRecords"],
        json!("3"),
        "{answer}"
    );
    assert_eq!(app.count("tool_events").await, 2);
}

/// 道具の名・呼びの出どころ・リクエストの出どころ・model・effort・speed は、決まった形に直して残す。
#[tokio::test]
async fn names_are_folded_into_the_fixed_shapes() {
    let app = App::start().await;
    let long = "A".repeat(65);
    accepted(
        &app,
        &logs(vec![
            tool(
                "s-1",
                1,
                T10,
                "mcp__private_server__secret_tool",
                "toolu_01",
                "true",
            ),
            tool("s-1", 2, T10, "Bad Name!", "toolu_02", "true"),
            tool("s-1", 3, T10, &long, "toolu_03", "false"),
            tool("s-1", 4, T10, "Read", "repl_7f", "true"),
            tool("s-1", 5, T10, "Grep", "toolu_cc_9a", "true"),
            tool("s-1", 6, T10, "REPL", "toolu_04", "true"),
            request("s-1", 7, T10, "claude-opus-5-5", "main"),
            request("s-1", 8, T10, "claude-opus-5-5", "subagent"),
            // Claude Code 2.1.340 の subagent の実の値（AI-60 の plan-4 の 8 章の 2 の試し）。
            request(
                "s-1",
                9,
                T10,
                "claude-opus-5-5",
                "agent:builtin:general-purpose",
            ),
            request("s-1", 10, T10, "claude-opus-5-5", "compact"),
            request("s-1", 11, T10, "claude-opus-5-5", "auxiliary"),
            // `claude -p`（SDK）の本会話の実の値。
            request("s-1", 12, T10, "claude-opus-5-5", "sdk"),
            request("s-1", 13, T10, "claude-opus-5-5", "my-private-agent"),
            request("s-1", 14, T10, "Opus 5 (secret)", "main"),
            request("s-1", 15, T10, &long, "main"),
        ]),
    )
    .await;
    let rows = rows(&app).await;
    let tools: Vec<(&str, i64)> = rows[..6]
        .iter()
        .map(|r| (r["tool"].as_str().unwrap(), r["fromCode"].as_i64().unwrap()))
        .collect();
    assert_eq!(
        tools,
        [
            ("mcp", 0),
            ("other", 0),
            ("other", 0),
            ("Read", 1),
            ("Grep", 1),
            ("REPL", 0),
        ]
    );
    let sources: Vec<&str> = rows[6..13]
        .iter()
        .map(|r| r["querySource"].as_str().unwrap())
        .collect();
    assert_eq!(
        sources,
        [
            "main",
            "subagent",
            "subagent",
            "compact",
            "auxiliary",
            "main",
            "other"
        ]
    );
    let models: Vec<&str> = rows[13..]
        .iter()
        .map(|r| r["model"].as_str().unwrap())
        .collect();
    assert_eq!(models, ["other", "other"]);
    // effort と speed は決まった語のほかは other。
    let mut odd = request("s-2", 1, T10, "claude-opus-5-5", "main");
    for a in odd["attributes"].as_array_mut().unwrap() {
        match a["key"].as_str().unwrap() {
            "effort" => a["value"] = s("ultra-secret"),
            "speed" => a["value"] = s("warp"),
            _ => {}
        }
    }
    let mut high = request("s-2", 2, T10, "claude-opus-5-5", "main");
    for a in high["attributes"].as_array_mut().unwrap() {
        match a["key"].as_str().unwrap() {
            "effort" => a["value"] = s("xhigh"),
            "speed" => a["value"] = s("fast"),
            _ => {}
        }
    }
    accepted(&app, &logs(vec![odd, high])).await;
    let rows = self::rows(&app).await;
    let last: Vec<(&str, &str)> = rows[rows.len() - 2..]
        .iter()
        .map(|r| (r["effort"].as_str().unwrap(), r["speed"].as_str().unwrap()))
        .collect();
    assert_eq!(last, [("other", "other"), ("xhigh", "fast")]);
}

#[tokio::test]
async fn the_same_event_sent_twice_is_one_row() {
    let app = App::start().await;
    let body = logs(vec![
        tool("s-1", 3, T10, "Bash", "toolu_01", "true"),
        tool("s-1", 3, T10, "Bash", "toolu_01", "true"),
    ]);
    accepted(&app, &body).await;
    accepted(&app, &body).await;
    assert_eq!(app.count("tool_events").await, 1);
    // 同じ通し番号でも、会話・時刻・種類が違えば別の出来事（開き直した会話は、通し番号が重なりうる）。
    accepted(
        &app,
        &logs(vec![
            tool("s-2", 3, T10, "Bash", "toolu_01", "true"),
            tool("s-1", 3, T11, "Bash", "toolu_01", "true"),
            request("s-1", 3, T10, "claude-opus-5-5", "main"),
        ]),
    )
    .await;
    assert_eq!(app.count("tool_events").await, 4);
}

/// 許していない出来事は捨てるだけ（断ったには数えない）。形の読めない記録は partialSuccess に数え、ほかの記録は残す。
#[tokio::test]
async fn other_events_are_dropped_and_unreadable_records_are_counted_as_rejected() {
    let app = App::start().await;
    accepted(
        &app,
        &logs(vec![
            other_event("user_prompt", "s-1", 1),
            other_event("tool_decision", "s-1", 2),
            other_event("api_error", "s-1", 3),
        ]),
    )
    .await;
    assert_eq!(app.count("tool_events").await, 0);

    let strip = |mut r: Value, key: &str| {
        r["attributes"]
            .as_array_mut()
            .unwrap()
            .retain(|a| a["key"] != key);
        r
    };
    let set = |mut r: Value, key: &str, value: Value| {
        for a in r["attributes"].as_array_mut().unwrap() {
            if a["key"] == key {
                a["value"] = value.clone();
            }
        }
        r
    };
    let good = tool("s-1", 1, T10, "Bash", "toolu_01", "true");
    let (status, answer) = send(
        &app,
        &logs(vec![
            good.clone(),
            strip(good.clone(), "session.id"),
            strip(good.clone(), "event.timestamp"),
            strip(good.clone(), "event.sequence"),
            strip(good.clone(), "tool_name"),
            strip(good.clone(), "success"),
            set(good.clone(), "event.timestamp", s("noon")),
            set(good.clone(), "event.sequence", json!({ "intValue": "-1" })),
            set(good.clone(), "success", s("maybe")),
            set(good.clone(), "session.id", s(&"x".repeat(129))),
            set(good.clone(), "session.id", s("")),
            // 受けた時刻より 5 分を越えて先の出来事。
            set(
                good.clone(),
                "event.timestamp",
                s("2199-01-01T00:00:00.000Z"),
            ),
            strip(request("s-1", 2, T10, "claude-opus-5-5", "main"), "model"),
        ]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(
        answer["partialSuccess"]["rejectedLogRecords"],
        json!("12"),
        "{answer}"
    );
    assert!(
        answer["partialSuccess"]["errorMessage"].is_string(),
        "{answer}"
    );
    assert_eq!(app.count("tool_events").await, 1, "読めた 1 つは残す");
}

/// protobuf と圧縮した本文は 415、読めない JSON は 400。どれも行を足さない。
#[tokio::test]
async fn protobuf_and_compressed_bodies_are_415_and_broken_json_is_400() {
    let app = App::start().await;
    let body = logs(vec![tool("s-1", 1, T10, "Bash", "toolu_01", "true")]).to_string();
    let protobuf = post_logs("application/x-protobuf")
        .body(Body::from(vec![0x0a, 0x02, 0x08, 0x01]))
        .unwrap();
    let (status, _, answer) = app.send(protobuf).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{answer}");
    let gzip = post_logs("application/json")
        .header(header::CONTENT_ENCODING, "gzip")
        .body(Body::from(body.clone()))
        .unwrap();
    let (status, _, answer) = app.send(gzip).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{answer}");
    let none = Request::post("/v1/logs")
        .header(header::HOST, "127.0.0.1:8802")
        .body(Body::from(body.clone()))
        .unwrap();
    let (status, _, answer) = app.send(none).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{answer}");
    let broken = post_logs("application/json")
        .body(Body::from("{\"resourceLogs\": ["))
        .unwrap();
    let (status, _, answer) = app.send(broken).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert_eq!(app.count("tool_events").await, 0);
    // identity と charset の付いた型は受ける。
    let fine = post_logs("application/json; charset=utf-8")
        .header(header::CONTENT_ENCODING, "identity")
        .body(Body::from(body))
        .unwrap();
    let (status, _, answer) = app.send(fine).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(app.count("tool_events").await, 1);
}

/// 受け口も、今の守り（Host・Origin・本文の上限）の中にある。
#[tokio::test]
async fn the_host_origin_and_size_guards_cover_v1_logs() {
    let app = App::start().await;
    let body = logs(vec![tool("s-1", 1, T10, "Bash", "toolu_01", "true")]).to_string();
    let far = Request::post("/v1/logs")
        .header(header::HOST, "castlist.box:8080")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.clone()))
        .unwrap();
    let (status, headers, answer) = app.send(far).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    assert_eq!(error_type(&headers), "Forbidden");
    let page = post_logs("application/json")
        .header(header::ORIGIN, "http://127.0.0.1:8804")
        .body(Body::from(body))
        .unwrap();
    let (status, headers, answer) = app.send(page).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    assert_eq!(error_type(&headers), "Forbidden");
    let big = post_logs("application/json")
        .body(Body::from(vec![b' '; castlist::BODY_LIMIT + 1]))
        .unwrap();
    let (status, _, answer) = app.send(big).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{answer}");
    assert_eq!(app.count("tool_events").await, 0);
    // GET は無い。
    let (status, _, _) = app.get("/v1/logs").await;
    assert!(status.is_client_error(), "{status}");
}

/// 表は足すだけで、決まりの外の値を断る。
#[tokio::test]
async fn the_table_is_append_only_and_refuses_values_out_of_the_rules() {
    let app = App::start().await;
    accepted(
        &app,
        &logs(vec![tool("s-1", 1, T10, "Bash", "toolu_01", "true")]),
    )
    .await;
    let insert = |kind: &str, tool: &str, source: &str| {
        format!(
            "insert into tool_events(claude_session_id, event_seq, at, kind, tool, from_code, success, duration_ms, input_bytes,
                                            result_bytes, model, query_source, effort, speed, received_at)
             values('s-9', 1, '{T10}', '{kind}', {tool}, 0, 1, 1, 1, 1, null, {source}, null, null, '{T10}')"
        )
    };
    for (what, sql) in [
        ("update", "update tool_events set tool = 'Read'".to_owned()),
        ("delete", "delete from tool_events".to_owned()),
        ("kind", insert("other", "'Bash'", "null")),
        ("tool のない tool", insert("tool", "null", "null")),
        ("tool の形", insert("tool", "'Bad Name!'", "null")),
        ("request に tool", insert("request", "'Bash'", "'main'")),
        ("query_source の語", insert("request", "null", "'secret'")),
        (
            "claude_session_id の字",
            insert("tool", "'Bash'", "null").replace("'s-9'", "'s 9'"),
        ),
    ] {
        let refused = sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .execute(app.db.write())
            .await;
        assert!(refused.is_err(), "断らない: {what}: {sql}");
    }
    assert_eq!(app.count("tool_events").await, 1);
}

// --- GetToolUseFrame ---

/// frame を読む（200 と JSON を見る）。答えの byte 数と JSON を返す。
async fn read_frame(app: &App, query: &str) -> (usize, Value) {
    let uri = format!("/api/frames/tool-use?{query}");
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

/// frame が受け渡しの JSON Schema に合い、列ごとの値の数がそろうことを見る。行の数を返す。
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

/// 見本: Code Mode のセッション（a。s-1）と無しのセッション（b。s-2）と、名乗っていない会話（s-9）と、窓の外の 1 つ。
/// s-1 は、別の出し手も同じ会話の結び付きで登録した（初めに持った a に当てる）。
async fn sample() -> (App, Value, Value) {
    let app = App::start().await;
    // b より先に、s-2 を鍵でない結び付きに持つセッション（引くのは鍵の結び付きだけ。レビュー #1550 の 6）。
    let mut early = ai("early", "s-0");
    early["bindings"] = json!([
        { "type": "claude.session", "value": "s-0" },
        { "type": "claude.session", "value": "s-2" }
    ]);
    app.register(&early).await;
    let mut a = ai("se", "s-1");
    a["labels"] = json!({ "project": "castlist", "tpm.code-mode": "on", "tpm.key": "AI-60" });
    let mut b = ai("tpm", "s-2");
    b["labels"] = json!({ "project": "castlist", "tpm.code-mode": "off" });
    let a = app.register(&a).await;
    let b = app.register(&b).await;
    let mut late = ai("late", "s-1");
    late["issuer"] = json!("other");
    late["labels"] = json!({ "project": "elsewhere" });
    app.register(&late).await;
    accepted(
        &app,
        &logs(vec![
            // a の 10 時台: 本会話のリクエスト 2 つと圧縮 1 つ。道具の呼び 5 つ（REPL 1 つ・JavaScript の中の呼び 3 つ（1 つは
            // 出来なかった）・model がじかに出した呼び 1 つ）。
            request(
                "s-1",
                1,
                "2026-11-24T10:00:00.000Z",
                "claude-opus-5-5",
                "repl_main_thread",
            ),
            tool(
                "s-1",
                2,
                "2026-11-24T10:00:01.000Z",
                "REPL",
                "toolu_01",
                "true",
            ),
            tool(
                "s-1",
                3,
                "2026-11-24T10:00:02.000Z",
                "Read",
                "repl_1",
                "true",
            ),
            tool(
                "s-1",
                4,
                "2026-11-24T10:00:03.000Z",
                "Grep",
                "toolu_cc_2",
                "false",
            ),
            tool(
                "s-1",
                5,
                "2026-11-24T10:00:04.000Z",
                "Bash",
                "repl_3",
                "true",
            ),
            request(
                "s-1",
                6,
                "2026-11-24T10:10:00.000Z",
                "claude-opus-5-5",
                "agent:builtin:Explore",
            ),
            request(
                "s-1",
                7,
                "2026-11-24T10:20:00.000Z",
                "claude-opus-5-5",
                "compact",
            ),
            tool(
                "s-1",
                8,
                "2026-11-24T10:59:59.999Z",
                "Edit",
                "toolu_02",
                "true",
            ),
            // b の 11 時台: リクエスト 1 つと道具の呼び 1 つ。
            request("s-2", 1, T11, "claude-opus-5-5", "main"),
            tool("s-2", 2, T11, "Bash", "toolu_03", "true"),
            // 名乗っていない会話の 2 つ。
            request("s-9", 1, T11, "claude-opus-5-5", "main"),
            tool("s-9", 2, T11, "Bash", "toolu_04", "true"),
            // 窓の外。
            tool(
                "s-1",
                9,
                "2026-11-25T00:00:00.000Z",
                "Bash",
                "toolu_05",
                "true",
            ),
        ]),
    )
    .await;
    (app, a["session"].clone(), b["session"].clone())
}

#[tokio::test]
async fn the_frame_conforms_to_the_heptascope_schema_and_has_the_columns() {
    let (app, a, b) = sample().await;
    let (_, frame) = read_frame(&app, DAY).await;
    assert_eq!(conforms(&frame), 2, "{frame}");
    assert_eq!(frame["protocol"], "heptascope/1");
    assert_eq!(frame["source"]["name"], "tool-use");
    assert_eq!(frame["source"]["title"]["ja"], "道具の呼び");
    assert_eq!(frame["source"]["title"]["en"], "Tool use");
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
    assert!(frame["next"].is_null(), "{frame}");
    assert_eq!(frame["truncated"], false);
    // 名乗っていない会話の行は捨て、数を注に出す。
    assert_eq!(frame["notes"]["unboundRows"], 2, "{frame}");
    // 手がかり: 主の量・散布図と空間の初めの割り当て・使用量と仕事の表との結び。
    assert_eq!(frame["hints"]["primary"], "callsPerRequest");
    assert_eq!(
        frame["hints"]["defaults"]["scatter"],
        json!({ "x": "time", "y": "callsPerRequest", "color": "label_tpm_code_mode" })
    );
    assert_eq!(
        frame["hints"]["defaults"]["space"],
        json!({
            "x": "time", "y": "session", "z": "callsPerRequest", "size": "toolCalls",
            "color": "label_tpm_code_mode",
        })
    );
    assert_eq!(
        frame["hints"]["joined"],
        json!([{
            "id": "tool-use-usage-work",
            "label": { "ja": "セッションごとの使用量と仕事と道具の呼び", "en": "Usage, work and tool use by session" },
            "tables": [
                { "source": "castlist", "table": "usage" },
                { "source": "castlist", "table": "work" },
                { "source": "tool-use" },
            ],
            "on": "session",
            "require": { "left": 0 },
        }])
    );
    // 列の並び: 時刻・セッション（id と名）・ラベルの鍵ごと（窓に出たセッションの鍵の和。鍵の順）・数の列・比の列。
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
            "sessionId",
            "session",
            "label_project",
            "label_tpm_code_mode",
            "label_tpm_key",
            "requests",
            "otherRequests",
            "toolCalls",
            "callsFromCode",
            "modelCalls",
            "replRuns",
            "failedCalls",
            "resultBytes",
            "callsPerRequest",
            "fromCodeShare",
        ]
    );
    assert_eq!(field(&frame, "time")["role"], "time");
    assert_eq!(field(&frame, "time")["bucket"], "PT1H");
    // 4.1.0 で actorId・actor（entity "actor"）から替えた（frame だけは新旧を並べなかった）。
    let id = field(&frame, "sessionId");
    assert_eq!(id["type"], "string");
    assert_eq!(id["role"], "dimension");
    assert_eq!(id["entity"], "session");
    assert_eq!(id["hidden"], true);
    assert_eq!(id["key"], true);
    assert_eq!(field(&frame, "session")["aggregate"], "latest");
    assert_eq!(
        field(&frame, "label_tpm_code_mode")["label"]["ja"],
        "tpm.code-mode"
    );
    assert_eq!(field(&frame, "label_tpm_code_mode")["aggregate"], "latest");
    for name in [
        "requests",
        "otherRequests",
        "toolCalls",
        "callsFromCode",
        "modelCalls",
        "replRuns",
        "failedCalls",
        "resultBytes",
    ] {
        assert_eq!(field(&frame, name)["aggregate"], "sum", "{name}");
        assert_eq!(field(&frame, name)["type"], "integer", "{name}");
        assert_eq!(field(&frame, name)["role"], "measure", "{name}");
    }
    assert_eq!(
        field(&frame, "callsPerRequest")["aggregate"],
        json!({ "ratio": ["toolCalls", "requests"] })
    );
    assert_eq!(
        field(&frame, "fromCodeShare")["aggregate"],
        json!({ "ratio": ["callsFromCode", "toolCalls"] })
    );
    // 行は「セッション × 1 時間」で、時刻の順。
    assert_eq!(
        column(&frame, "time"),
        &vec![
            json!("2026-11-24T10:00:00.000Z"),
            json!("2026-11-24T11:00:00.000Z")
        ]
    );
    assert_eq!(
        column(&frame, "sessionId"),
        &vec![a["id"].clone(), b["id"].clone()]
    );
    assert_eq!(
        column(&frame, "session"),
        &vec![a["name"].clone(), b["name"].clone()]
    );
    assert_eq!(
        column(&frame, "label_tpm_code_mode"),
        &vec![json!("on"), json!("off")]
    );
    assert_eq!(
        column(&frame, "label_tpm_key"),
        &vec![json!("AI-60"), Value::Null]
    );
    for (name, want) in [
        ("requests", [2, 1]),
        ("otherRequests", [1, 0]),
        ("toolCalls", [5, 1]),
        ("callsFromCode", [3, 0]),
        ("modelCalls", [2, 1]),
        ("replRuns", [1, 0]),
        ("failedCalls", [1, 0]),
        ("resultBytes", [1500, 300]),
    ] {
        assert_eq!(
            column(&frame, name),
            &vec![json!(want[0]), json!(want[1])],
            "{name}"
        );
    }
    assert_eq!(column(&frame, "callsPerRequest"), &vec![Value::Null; 2]);
    assert_eq!(column(&frame, "fromCodeShare"), &vec![Value::Null; 2]);
}

/// 窓の始めが時の途中なら、初めの時の行の時刻は窓の始め（その時の始めは窓より前なので返さない。heptascope の受け渡しの決まりの
/// 「窓に入る行を返す」。t-yuxs）。数は窓に入った出来事だけで、ほかの時の行の時刻はその時の始めのまま。
#[tokio::test]
async fn the_first_row_of_a_window_starting_mid_hour_is_at_the_start_of_the_window() {
    let (app, a, b) = sample().await;
    let (_, frame) = read_frame(
        &app,
        "from=2026-11-24T10:00:02.500Z&to=2026-11-24T11:30:00.001Z",
    )
    .await;
    assert_eq!(conforms(&frame), 2, "{frame}");
    assert_eq!(
        column(&frame, "time"),
        &vec![
            json!("2026-11-24T10:00:02.500Z"),
            json!("2026-11-24T11:00:00.000Z")
        ]
    );
    assert_eq!(
        column(&frame, "sessionId"),
        &vec![a["id"].clone(), b["id"].clone()]
    );
    // a の 10 時台のうち 10:00:02.500 より後: subagent のリクエスト 1 つ・圧縮 1 つ・道具の呼び 3 つ（Grep・Bash・Edit）。
    for (name, want) in [
        ("requests", [1, 1]),
        ("otherRequests", [1, 0]),
        ("toolCalls", [3, 1]),
    ] {
        assert_eq!(
            column(&frame, name),
            &vec![json!(want[0]), json!(want[1])],
            "{name}"
        );
    }
    // どの行の時刻も窓 [from, to) に入る。
    for time in column(&frame, "time") {
        let time = time.as_str().unwrap();
        assert!(
            ("2026-11-24T10:00:02.500Z".."2026-11-24T11:30:00.001Z").contains(&time),
            "{time}"
        );
    }
}

/// 窓の境の振る舞い（t-yuxs。レビュー #813 の 4）: 窓が 1 つの時の中なら、その時のどのセッションの行も時刻は窓の始め。
/// 窓の始めが時の境ちょうどなら、時刻はその時の始めのまま。
#[tokio::test]
async fn rows_in_a_window_inside_one_hour_are_all_at_the_start_and_an_hour_boundary_is_kept() {
    let (app, a, b) = sample().await;
    // b にも 10 時台の道具の呼びを 1 つ足す（初めの時に 2 つのセッション）。
    accepted(
        &app,
        &logs(vec![tool(
            "s-2",
            3,
            "2026-11-24T10:30:00.000Z",
            "Bash",
            "toolu_06",
            "true",
        )]),
    )
    .await;
    let (_, frame) = read_frame(
        &app,
        "from=2026-11-24T10:06:59.000Z&to=2026-11-24T10:45:00.000Z",
    )
    .await;
    assert_eq!(conforms(&frame), 2, "{frame}");
    assert_eq!(
        column(&frame, "time"),
        &vec![json!("2026-11-24T10:06:59.000Z"); 2]
    );
    assert_eq!(
        column(&frame, "sessionId"),
        &vec![a["id"].clone(), b["id"].clone()]
    );
    // a は 10:10 の subagent のリクエストと 10:20 の圧縮だけ。b は 10:30 の呼び 1 つ。
    for (name, want) in [
        ("requests", [1, 0]),
        ("otherRequests", [1, 0]),
        ("toolCalls", [0, 1]),
    ] {
        assert_eq!(
            column(&frame, name),
            &vec![json!(want[0]), json!(want[1])],
            "{name}"
        );
    }
    // 窓の始めが時の境ちょうど。
    let (_, frame) = read_frame(
        &app,
        "from=2026-11-24T10:00:00.000Z&to=2026-11-24T10:45:00.000Z",
    )
    .await;
    assert_eq!(conforms(&frame), 2, "{frame}");
    assert_eq!(
        column(&frame, "time"),
        &vec![json!("2026-11-24T10:00:00.000Z"); 2]
    );
}

#[tokio::test]
async fn an_empty_window_is_an_empty_frame_that_conforms() {
    let app = App::start().await;
    let (_, frame) = read_frame(&app, DAY).await;
    assert_eq!(conforms(&frame), 0, "{frame}");
    assert_eq!(frame["truncated"], false);
    assert_eq!(frame["notes"]["unboundRows"], 0);
    // ラベルの列が無ければ、色の割り当ては書かない（無い列を名指さない）。
    assert_eq!(
        frame["hints"]["defaults"]["scatter"],
        json!({ "x": "time", "y": "callsPerRequest" })
    );
    assert_eq!(
        frame["hints"]["defaults"]["space"],
        json!({ "x": "time", "y": "session", "z": "callsPerRequest", "size": "toolCalls" })
    );
}

#[tokio::test]
async fn from_and_to_are_required_and_the_window_is_31_days_at_most() {
    let app = App::start().await;
    for uri in [
        "/api/frames/tool-use",
        "/api/frames/tool-use?from=2026-11-24T00:00:00Z",
        "/api/frames/tool-use?to=2026-11-25T00:00:00Z",
        "/api/frames/tool-use?from=noon&to=2026-11-25T00:00:00Z",
    ] {
        let (status, _, answer) = app.get(uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {answer}");
    }
    read_frame(&app, "from=2026-11-01T00:00:00Z&to=2026-12-02T00:00:00Z").await;
    let (status, headers, answer) = app
        .get("/api/frames/tool-use?from=2026-11-01T00:00:00Z&to=2026-12-02T00:00:00.001Z")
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

/// 31 日の窓。
const MONTH: &str = "from=2026-11-01T00:00:00Z&to=2026-12-02T00:00:00Z";

/// ページに分ける見本のセッションの数。
const PAGED_SESSIONS: usize = 50;

/// 鍵の違うラベル（行に無い鍵は null になる）。セッションの番号ごと。PAGED_SESSIONS 番は窓の終わりの時だけに出るセッションで、
/// ほかに無い鍵を持つ（初めのページにも列が在り、値はみな null になる。手がかりの色にもなる）。
fn labels_of(n: usize) -> Value {
    if n == PAGED_SESSIONS {
        return json!({ "tpm.code-mode": "on" });
    }
    match n % 7 {
        0 => json!({}),
        1 => json!({ "a": "1" }),
        2 => json!({ "a": "2", "b": "x" }),
        3 => json!({ "c": "y" }),
        4 => json!({ "a": "3", "b": "y", "c": "z" }),
        5 => json!({ "d": "w" }),
        _ => json!({ "b": "q" }),
    }
}

/// 名乗っていない会話の出来事を置く時（31 日の窓の初めからの時の数）と、時ごとの数。
const UNBOUND_HOURS: [i64; 3] = [0, 100, 500];
const UNBOUND_PER_HOUR: i64 = 2;

/// ページに分ける見本: ラベルの違うセッション 50 が、31 日の毎時に道具の呼びを 1 つずつ（50 × 744 = 37,200 行。1 行 100 byte ほどで 3.5 MiB を越える）。
/// 窓の終わりの時だけに、ほかに無い鍵のラベルを持つセッションの呼びを 1 つ置く。
/// 結果の大きさに足した順の番号を入れ、「時 × セッション」ごとに値が違う。名乗っていない会話の出来事も、いくつもの時に置く。
/// セッションの番号ごとの（id・名）を返す。
async fn paged_sample(app: &App) -> Vec<(String, String)> {
    let mut sessions = Vec::new();
    for n in 0..=PAGED_SESSIONS {
        let mut body = ai("se", &format!("s-{n}"));
        body["labels"] = labels_of(n);
        let answer = app.register(&body).await;
        sessions.push((
            answer["session"]["id"].as_str().unwrap().to_owned(),
            answer["session"]["name"].as_str().unwrap().to_owned(),
        ));
    }
    let total = PAGED_SESSIONS * 744;
    app.execute(&format!(
        "with recursive n(i) as (select 0 union all select i + 1 from n where i < {last})
         insert into tool_events(claude_session_id, event_seq, at, kind, tool, from_code, success, duration_ms, input_bytes,
                                        result_bytes, model, query_source, effort, speed, received_at)
         select 's-' || (i % {PAGED_SESSIONS}), i,
                strftime('%Y-%m-%dT%H:%M:%fZ', '2026-11-01T00:05:00Z', '+' || (i / {PAGED_SESSIONS}) || ' hours'),
                'tool', 'Bash', 0, 1, 5, 10, i, null, null, null, null, '2026-11-01T00:00:00.000Z'
         from n",
        last = total - 1
    ))
    .await;
    app.tool_event_at(
        &format!("s-{PAGED_SESSIONS}"),
        0,
        &time_after_hours(743),
        "2026-11-01T00:00:00.000Z",
    )
    .await;
    for (n, hour) in UNBOUND_HOURS.iter().enumerate() {
        for k in 0..UNBOUND_PER_HOUR {
            app.tool_event_at(
                &format!("nobody-{n}"),
                k,
                &time_after_hours(*hour),
                "2026-11-01T00:00:00.000Z",
            )
            .await;
        }
    }
    sessions
}

/// 31 日の窓の初めから `hours` 時の後の、時の中の時刻（DB の字）。
fn time_after_hours(hours: i64) -> String {
    let t = time::OffsetDateTime::parse(
        "2026-11-01T00:10:00Z",
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap()
        + time::Duration::hours(hours);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:00.000Z",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute()
    )
}

/// 見本から作った期待の表（列の名 → 値。時とセッションの id の順）。
fn expected(sessions: &[(String, String)]) -> Vec<(String, Vec<Value>)> {
    let keys = ["a", "b", "c", "d", "tpm.code-mode"];
    let hour_of = |h: usize| format!("{}:00:00.000Z", &time_after_hours(h as i64)[..13]);
    let mut rows: Vec<(String, usize, i64)> = (0..PAGED_SESSIONS * 744)
        .map(|i| (hour_of(i / PAGED_SESSIONS), i % PAGED_SESSIONS, i as i64))
        .collect();
    // 窓の終わりの時だけのセッションの 1 行（tool_event_at の結果の大きさは 300）。
    rows.push((hour_of(743), PAGED_SESSIONS, 300));
    rows.sort_by(|x, y| (&x.0, &sessions[x.1].0).cmp(&(&y.0, &sessions[y.1].0)));
    let mut columns: Vec<(String, Vec<Value>)> = Vec::new();
    let mut push = |name: &str, value: Value| match columns.iter_mut().find(|(n, _)| n == name) {
        Some((_, c)) => c.push(value),
        None => columns.push((name.to_owned(), vec![value])),
    };
    for (hour, n, bytes) in rows {
        push("time", json!(hour));
        push("sessionId", json!(sessions[n].0));
        push("session", json!(sessions[n].1));
        let labels = labels_of(n);
        for key in keys {
            let name = format!("label_{}", key.replace(['.', '-'], "_"));
            push(&name, labels.get(key).cloned().unwrap_or(Value::Null));
        }
        for (name, value) in [
            ("requests", 0),
            ("otherRequests", 0),
            ("toolCalls", 1),
            ("callsFromCode", 0),
            ("modelCalls", 1),
            ("replRuns", 0),
            ("failedCalls", 0),
            ("resultBytes", bytes),
        ] {
            push(name, json!(value));
        }
        push("callsPerRequest", Value::Null);
        push("fromCodeShare", Value::Null);
    }
    columns
}

/// 答えが 3.5 MiB を越える窓はページに分け、行を切らない（AI-132）。どのページも 3.5 MiB に収まり、列・手がかり・注は同じ。
/// 同じ時・違うラベルの行がページの境をまたいでも、全ページを継いだ物が、見本から作った期待の表と行も値も一つずつ合う。
#[tokio::test]
async fn following_next_reads_every_row_once_with_the_same_columns_and_notes() {
    let app = App::start().await;
    let sessions = paged_sample(&app).await;
    let pages = common::pages::follow(&app, "/api/frames/tool-use", MONTH).await;
    assert!(pages.frames.len() >= 2, "{} ページ", pages.frames.len());
    let last = pages.frames.len() - 1;
    let first = &pages.frames[0];
    for (n, (frame, size)) in pages.frames.iter().zip(&pages.sizes).enumerate() {
        assert!(*size <= FRAME_MAX, "{n}: {size} byte");
        assert!(conforms(frame) > 0, "{n}: 空のページ");
        assert_eq!(frame["truncated"], false, "{n}");
        assert!(frame.get("truncatedBy").is_none(), "{n}");
        assert_eq!(frame["next"].is_string(), n < last, "{n}");
        if n < last {
            assert!(
                *size > FRAME_MAX * 9 / 10,
                "{n}: 切ったページが {size} byte"
            );
        }
        assert_eq!(frame["fields"], first["fields"], "{n}");
        assert_eq!(frame["hints"], first["hints"], "{n}");
        assert_eq!(frame["notes"], first["notes"], "{n}");
    }
    // 終わりの時だけのセッションの鍵も、初めのページの列と手がかりの色に在り、そのページの値はみな null。
    assert_eq!(
        first["hints"]["defaults"]["scatter"]["color"],
        "label_tpm_code_mode"
    );
    assert!(
        column(first, "label_tpm_code_mode")
            .iter()
            .all(Value::is_null)
    );
    let unbound = UNBOUND_HOURS.len() as i64 * UNBOUND_PER_HOUR;
    assert_eq!(first["notes"]["unboundRows"], json!(unbound));
    assert!(
        common::pages::crosses_a_shared_time(&pages.frames),
        "同じ時の行が境をまたいでいない（見本の数を替える）"
    );
    let got = common::pages::joined(&pages.frames);
    let want = expected(&sessions);
    assert_eq!(
        got.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        want.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>()
    );
    for ((name, got), (_, want)) in got.iter().zip(&want) {
        assert_eq!(got.len(), PAGED_SESSIONS * 744 + 1, "{name}");
        if let Some(i) = got.iter().zip(want).position(|(g, w)| g != w) {
            panic!("{name} の {i} 行目: {} と {}", got[i], want[i]);
        }
    }
    // 同じ時の中はセッションの id の順。
    let times = &got[0].1;
    let ids = &got[1].1;
    for i in 1..times.len() {
        if times[i] == times[i - 1] {
            assert!(
                ids[i - 1].as_str() < ids[i].as_str(),
                "{i} 行目: id の順でない"
            );
        }
    }
}

/// 崩れた印・中身だけを壊した印（件数の欠け・負・数でない字・id の形でない結び）は 400。読む間に名乗っていない出来事が
/// 足されると、unboundRows が替わるので続きは 400（初めから読み直す）。
#[tokio::test]
async fn a_broken_or_stale_next_is_refused() {
    let app = App::start().await;
    paged_sample(&app).await;
    let path = "/api/frames/tool-use";
    let (_, first) = read_frame(&app, MONTH).await;
    let next = first["next"].as_str().expect("next").to_owned();
    let good = common::pages::parts(&next);
    assert_eq!(good.len(), 7, "{good:?}");
    let with = |i: usize, value: &str| {
        let mut p = good.clone();
        p[i] = value.to_owned();
        common::pages::token(&p)
    };
    for bad in [
        "zz".to_owned(),
        common::pages::token(&good[..6]),
        with(6, "-1"),
        with(6, "x"),
        with(6, "7"),
        with(5, "s-1"),
        with(5, &good[5].to_uppercase()),
        with(5, &good[5].replace('-', "")),
        with(4, "2026-11-20T12:99:00.000Z"),
        with(4, "2026-12-02T00:00:00.000Z"),
        with(0, "frame-request-intervals"),
    ] {
        let message = common::pages::refused(&app, &format!("{path}?{MONTH}&next={bad}")).await;
        assert!(message.contains("next"), "{message}");
    }
    let (_, second) = read_frame(&app, &format!("{MONTH}&next={next}")).await;
    assert!(conforms(&second) > 0);
    assert_eq!(second["notes"], first["notes"]);
    // 名乗っていない出来事を 1 つ足すと、続きは断る。
    app.tool_event_at(
        "nobody-late",
        0,
        "2026-11-20T10:00:00.000Z",
        "2026-11-20T10:00:00.000Z",
    )
    .await;
    let message = common::pages::refused(&app, &format!("{path}?{MONTH}&next={next}")).await;
    assert!(message.contains("next"), "{message}");
}

// --- 索引 ---

/// frame の SQL は、索引で引く（大きな表を端から読まない）。
#[tokio::test]
async fn the_tool_use_sql_uses_an_index_and_does_not_scan_a_big_table() {
    let app = App::start().await;
    let sql = LOOKUPS
        .iter()
        .find(|(n, _)| *n == "tool_use_window")
        .unwrap_or_else(|| panic!("tool_use_window が LOOKUPS に無い"))
        .1;
    let plan: Vec<(i64, i64, i64, String)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("explain query plan {sql}")))
            .fetch_all(app.db.read())
            .await
            .unwrap_or_else(|e| panic!("tool_use_window: {e}"));
    let details: Vec<&str> = plan.iter().map(|row| row.3.as_str()).collect();
    // 束ねた途中の行（hour_session・hour_session_owner。会話 × 1 時間）を読むのはよい。表を端から読まない。
    assert!(
        !details.iter().any(|d| d.starts_with("SCAN ")
            && !d.starts_with("SCAN CONSTANT")
            && !matches!(*d, "SCAN hour_session" | "SCAN hour_session_owner")
            && !d.contains("USING")),
        "端から読む: {details:?}"
    );
    // セッションを引く副問い合わせは 1 度だけ（出来事ごと・列ごとに引き直さない）。
    assert_eq!(
        details
            .iter()
            .filter(|d| d.contains("bindings_type_value"))
            .count(),
        1,
        "{details:?}"
    );
    for index in ["tool_events_at", "bindings_type_value"] {
        assert!(
            details.iter().any(|d| d.contains(index)),
            "索引 {index} を使わない: {details:?}"
        );
    }
}
