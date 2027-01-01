//! `POST /v1/logs`: Claude Code が OTLP/HTTP の JSON（ExportLogsServiceRequest）で送る計測の出来事の受け口（3.2.0 から。AI-60）。
//! Smithy の定義の外（OTLP の形は定義に書けない）の手の道で、守りの層（Host・Origin・本文の上限・時間切れ）の中にある。
//!
//! - 残すのは `tool_result`（道具の呼び）と `api_request`（リクエスト）の 2 つだけ（`event.name` で見る。`claude_code.` の頭は
//!   在っても無くてもよい）。ほかの出来事は捨てるだけで、断ったには数えない。
//! - 残す属性は決めた物だけで、決まった形に直す（道具の名・model の名・リクエストの出どころ・effort・speed）。会話の中身・
//!   命令・path・アカウント・id は残さない（呼びの id は、JavaScript の中の呼びかを見るだけに使う）。
//! - 形の読めない記録は足さず、答えの `partialSuccess.rejectedLogRecords` に数える（OTLP の決まり。ほかの記録は足す）。
//! - JSON でない型（protobuf など）と、identity でない Content-Encoding は 415、読めない JSON は 400。
use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::db::{self, Db, NewToolEvent, WriteError};
use crate::errors::{Failure, reply};
use crate::i18n::{text, text_with};

const OPERATION: &str = "PostLogs";

/// 会話の id の長さの上限（字）。
const CLAUDE_SESSION_MAX: usize = 128;
/// 道具の名と model の名の長さの上限（字）。
const NAME_MAX: usize = 64;

pub async fn receive(State(db): State<Arc<Db>>, headers: HeaderMap, body: Bytes) -> Response {
    if !is_json(&headers) {
        return reply(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "UnsupportedMediaType",
            &text("logs-unsupported-type"),
        );
    }
    if !is_identity(&headers) {
        return reply(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "UnsupportedMediaType",
            &text("logs-unsupported-encoding"),
        );
    }
    let Ok(request) = serde_json::from_slice::<Value>(&body) else {
        return reply(
            StatusCode::BAD_REQUEST,
            "SerializationException",
            &text("logs-unreadable-json"),
        );
    };
    let Some((events, unreadable)) = read(&request) else {
        return reply(
            StatusCode::BAD_REQUEST,
            "SerializationException",
            &text("logs-unreadable-json"),
        );
    };
    let ahead = match db.put_tool_events(&events).await {
        Ok(ahead) => ahead,
        Err(WriteError::Busy) => return Failure::Busy.reply(),
        Err(WriteError::Db(e)) => return Failure::db(OPERATION, e).reply(),
        // put_tool_events は、どちらも返さない。
        Err(WriteError::Invalid(m) | WriteError::Conflict(m)) => {
            return Failure::data(OPERATION, &m).reply();
        }
    };
    let rejected = unreadable + ahead;
    let answer = if rejected == 0 {
        json!({})
    } else {
        json!({ "partialSuccess": {
            // OTLP の JSON では int64 は字で書く。
            "rejectedLogRecords": rejected.to_string(),
            "errorMessage": text_with("logs-rejected", &[("count", &rejected)]),
        } })
    };
    (
        [(header::CONTENT_TYPE, "application/json")],
        answer.to_string(),
    )
        .into_response()
}

/// Content-Type が `application/json`（`; charset=…` などは問わない）か。
fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
}

/// Content-Encoding が無いか identity か（圧縮した本文は読まない）。
fn is_identity(headers: &HeaderMap) -> bool {
    headers.get_all(header::CONTENT_ENCODING).iter().all(|v| {
        v.to_str().is_ok_and(|v| {
            v.split(',')
                .all(|e| e.trim().eq_ignore_ascii_case("identity"))
        })
    })
}

/// 本文から、残す出来事と、読めなかった記録の数を取る。本文が ExportLogsServiceRequest の形でなければ None。
fn read(request: &Value) -> Option<(Vec<NewToolEvent>, usize)> {
    let mut events = Vec::new();
    let mut unreadable = 0;
    for resource in list(request.as_object()?.get("resourceLogs"))? {
        for scope in list(resource.get("scopeLogs"))? {
            for record in list(scope.get("logRecords"))? {
                match event(record) {
                    Some(Ok(event)) => events.push(event),
                    Some(Err(())) => unreadable += 1,
                    None => {}
                }
            }
        }
    }
    Some((events, unreadable))
}

/// 欄の並び（無ければ空、並びでなければ None）。
fn list(value: Option<&Value>) -> Option<&[Value]> {
    match value {
        None | Some(Value::Null) => Some(&[]),
        Some(Value::Array(items)) => Some(items),
        Some(_) => None,
    }
}

/// 記録 1 つ。残さない出来事なら None、残す出来事で形が読めなければ Err。
fn event(record: &Value) -> Option<Result<NewToolEvent, ()>> {
    let attrs: HashMap<&str, &Value> = record
        .get("attributes")
        .and_then(Value::as_array)
        .map(|attrs| {
            attrs
                .iter()
                .filter_map(|a| Some((a.get("key")?.as_str()?, a.get("value")?)))
                .collect()
        })
        .unwrap_or_default();
    let name = string(attrs.get("event.name").copied())?;
    let kind = match name.strip_prefix("claude_code.").unwrap_or(name) {
        "tool_result" => "tool",
        "api_request" => "request",
        _ => return None,
    };
    Some(fields(kind, &attrs).ok_or(()))
}

/// 残す出来事の属性を、決まった形に直す。要る属性が無いか、形の合わない属性があれば None。
fn fields(kind: &'static str, attrs: &HashMap<&str, &Value>) -> Option<NewToolEvent> {
    let get = |key: &str| attrs.get(key).copied();
    // 会話の id は英数字と `-` の 128 字まで（UUID の形を含む）。表の check と同じ形（SQLite の length は NUL の前で止まるので、字の種類で縛る）。
    let claude_session_id = string(get("session.id"))?;
    if !(1..=CLAUDE_SESSION_MAX).contains(&claude_session_id.len())
        || !claude_session_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    let at = OffsetDateTime::parse(string(get("event.timestamp"))?, &Rfc3339).ok()?;
    let event_seq = integer(get("event.sequence")?).filter(|n| *n >= 0)?;
    let duration_ms = optional_count(get("duration_ms"));
    let mut event = NewToolEvent {
        claude_session_id: claude_session_id.to_owned(),
        event_seq,
        at: db::stamp(at),
        kind,
        tool: None,
        from_code: None,
        success: None,
        duration_ms,
        input_bytes: None,
        result_bytes: None,
        model: None,
        query_source: None,
        effort: None,
        speed: None,
    };
    if kind == "tool" {
        event.tool = Some(tool_name(string(get("tool_name"))?));
        event.from_code = Some(
            string(get("tool_use_id"))
                .is_some_and(|id| id.starts_with("repl_") || id.starts_with("toolu_cc_")),
        );
        event.success = Some(flag(get("success")?)?);
        event.input_bytes = optional_count(get("tool_input_size_bytes"));
        event.result_bytes = optional_count(get("tool_result_size_bytes"));
    } else {
        event.model = Some(model_name(string(get("model"))?));
        event.query_source = Some(query_source(string(get("query_source")).unwrap_or("")));
        event.effort = string(get("effort")).map(effort);
        event.speed = string(get("speed")).map(speed);
    }
    Some(event)
}

/// AnyValue の字。
fn string(value: Option<&Value>) -> Option<&str> {
    value?.get("stringValue")?.as_str()
}

/// AnyValue の整数（`intValue` は字でも数でも来る。字の数と、小数の無い `doubleValue` も読む）。
fn integer(value: &Value) -> Option<i64> {
    if let Some(v) = value.get("intValue") {
        return v.as_i64().or_else(|| v.as_str()?.trim().parse().ok());
    }
    if let Some(v) = value.get("doubleValue").and_then(Value::as_f64) {
        return (v.is_finite() && v.fract() == 0.0 && v.abs() < 9.0e15).then_some(v as i64);
    }
    value.get("stringValue")?.as_str()?.trim().parse().ok()
}

/// 無くてもよい 0 以上の数。小数（`doubleValue` か字の小数）は丸める。無いか、読めないか負なら None（記録は残す。
/// 送り手のバージョンで数の形が替わっても、道具の呼びを数から落とさない）。
fn optional_count(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    let number = integer(value).or_else(|| {
        let v = value
            .get("doubleValue")
            .and_then(Value::as_f64)
            .or_else(|| value.get("stringValue")?.as_str()?.trim().parse().ok())?;
        (v.is_finite() && v.abs() < 9.0e15).then(|| v.round() as i64)
    })?;
    (number >= 0).then_some(number)
}

/// AnyValue の真偽（`boolValue` か、字の `true`・`false`）。
fn flag(value: &Value) -> Option<bool> {
    if let Some(v) = value.get("boolValue") {
        return v.as_bool();
    }
    match value.get("stringValue")?.as_str()? {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// 道具の名: `mcp__` で始まる物は `mcp`（server と道具の名は残さない）、英数字と `_` の 64 字までならそのまま、ほかは `other`。
fn tool_name(name: &str) -> String {
    if name.starts_with("mcp__") {
        return "mcp".to_owned();
    }
    shaped(name, |c| c.is_ascii_alphanumeric() || c == '_')
}

/// model の名: 英数字と `.`・`_`・`-`・`[`・`]` の 64 字まで（`claude-opus-5-5[1m]` など）。ほかは `other`。
fn model_name(name: &str) -> String {
    shaped(name, |c| {
        c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '[' | ']')
    })
}

fn shaped(name: &str, allowed: impl Fn(char) -> bool) -> String {
    if (1..=NAME_MAX).contains(&name.len()) && name.chars().all(allowed) {
        name.to_owned()
    } else {
        "other".to_owned()
    }
}

/// リクエストの出どころ: 本会話（`main`・`repl_main_thread…`・`claude -p` の `sdk`）・subagent（`subagent`・`agent:…`）・圧縮・補い・ほか。
/// Claude Code 2.1.340 で見た実の値は `sdk`（`-p` の本会話）と `agent:builtin:general-purpose`（subagent）。
fn query_source(source: &str) -> &'static str {
    match source {
        "main" | "sdk" => "main",
        s if s.starts_with("repl_main_thread") => "main",
        "subagent" => "subagent",
        s if s.starts_with("agent:") => "subagent",
        "compact" => "compact",
        "auxiliary" => "auxiliary",
        _ => "other",
    }
}

fn effort(effort: &str) -> &'static str {
    match effort {
        "low" => "low",
        "medium" => "medium",
        "high" => "high",
        "xhigh" => "xhigh",
        "max" => "max",
        _ => "other",
    }
}

fn speed(speed: &str) -> &'static str {
    match speed {
        "normal" => "normal",
        "fast" => "fast",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_are_read_from_each_otlp_shape() {
        assert_eq!(integer(&json!({ "intValue": 3 })), Some(3));
        assert_eq!(integer(&json!({ "intValue": "3" })), Some(3));
        assert_eq!(integer(&json!({ "stringValue": "3" })), Some(3));
        assert_eq!(integer(&json!({ "doubleValue": 3.0 })), Some(3));
        assert_eq!(integer(&json!({ "doubleValue": 3.5 })), None);
        assert_eq!(integer(&json!({ "stringValue": "x" })), None);
    }

    #[test]
    fn content_encoding_identity_and_none_are_accepted() {
        let mut headers = HeaderMap::new();
        assert!(is_identity(&headers));
        headers.insert(header::CONTENT_ENCODING, "identity".parse().unwrap());
        assert!(is_identity(&headers));
        headers.append(header::CONTENT_ENCODING, "gzip".parse().unwrap());
        assert!(!is_identity(&headers));
    }

    #[test]
    fn names_fold_into_fixed_shapes() {
        assert_eq!(tool_name("mcp__x__y"), "mcp");
        assert_eq!(tool_name("Bash"), "Bash");
        assert_eq!(tool_name("a b"), "other");
        assert_eq!(model_name("claude-opus-5-5[1m]"), "claude-opus-5-5[1m]");
        assert_eq!(model_name("Opus 5"), "other");
        assert_eq!(query_source("repl_main_thread:x"), "main");
        assert_eq!(query_source("agent:builtin:Explore"), "subagent");
        assert_eq!(query_source("sdk"), "main");
        assert_eq!(query_source("my-private-agent"), "other");
    }
}
