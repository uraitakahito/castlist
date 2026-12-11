//! 4.1.1 の client が、5.0.0 の server と話せること（t-2gjz。5.0.0 で前の名の操作・欄・query を消した）。
//!
//! 4.1.1 にあって 5.0.0 にも残る 22 本の操作に、4.1.1 の定義の形の要求を送り、答えが 4.1.1 の定義の形（@required の欄が
//! みな在り、型が合う。入れ子も）であることを見る。4.1.1 で @deprecated だった操作と欄（`smithy.api#deprecated` の印の
//! 付いた物）は 5.0.0 で消したので、見る物から外す。あわせて、新しい名の欄（sessionId・sessionName・sessions・session）に
//! 値が入ることを見る。
//!
//! 4.1.1 の定義は、v4.1.1 の tag の model から `ci/gen.sh` の smithy build で作った JSON AST
//! （`model/build/smithy/source/model/model.json`）の写し `tests/v4.1.1-model.json`。ai の shape だけを残し、説明と
//! protocol の試験の trait を落とした（`smithy.api#deprecated` の印は残す）。作り直す時は、repo の根で:
//!
//! ```sh
//! tmp=$(mktemp -d) && git archive v4.1.1 | tar -x -C "$tmp" && (cd "$tmp" && ci/gen.sh)
//! jq -S '.shapes |= with_entries(select(.key | startswith("ai."))) | walk(if type == "object" then
//!   del(.["smithy.api#documentation"], .["smithy.api#externalDocumentation"],
//!       .["smithy.test#httpRequestTests"], .["smithy.test#httpResponseTests"]) else . end)' \
//!   "$tmp/model/build/smithy/source/model/model.json" > crates/server/tests/v4.1.1-model.json
//! ```
//!
//! （`ci/gen.sh` は一時の folder の中で流す。repo の中で流すと、`crates/castlist-sdk` が 4.1.1 の物に替わる。）
mod common;

use std::collections::{BTreeMap, BTreeSet};

use axum::http::Method;
use castlist::db::now;
use common::App;
use common::sample::{AUDITOR, OPUS, SE2, ev, line, member, observed, sample};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// 4.1.0 で足した新しい名の欄（答えのどこかで、みな値を持つこと）。
const SESSION_FIELDS: [&str; 4] = ["sessionId", "sessionName", "sessions", "session"];

const DEPRECATED: &str = "smithy.api#deprecated";

/// v4.1.1 の定義の shape（名 → shape）。
struct Model {
    shapes: Map<String, Value>,
}

impl Model {
    fn load() -> Self {
        let ast: Value =
            serde_json::from_str(include_str!("v4.1.1-model.json")).expect("v4.1.1 の AST");
        let shapes = ast["shapes"].as_object().expect("shapes").clone();
        Self { shapes }
    }

    fn shape(&self, name: &str) -> &Value {
        self.shapes
            .get(name)
            .unwrap_or_else(|| panic!("v4.1.1 の定義に {name} が無い"))
    }

    /// 5.0.0 にも残る操作（@deprecated の操作を外す）。
    fn operations(&self) -> BTreeSet<String> {
        self.shapes
            .iter()
            .filter(|(_, s)| s["type"] == "operation" && s["traits"].get(DEPRECATED).is_none())
            .map(|(name, _)| short(name).to_owned())
            .collect()
    }

    /// 構造の欄（mixin の欄を先に。同じ名の欄は、trait を重ねる）。@deprecated の欄は、5.0.0 で消したので外す。
    fn members(&self, name: &str) -> BTreeMap<String, Value> {
        let mut members = self.all_members(name);
        members.retain(|_, m| m["traits"].get(DEPRECATED).is_none());
        members
    }

    fn all_members(&self, name: &str) -> BTreeMap<String, Value> {
        let shape = self.shape(name);
        let mut members = BTreeMap::new();
        for mixin in shape["mixins"].as_array().into_iter().flatten() {
            members.extend(self.all_members(mixin["target"].as_str().expect("mixin")));
        }
        for (member, local) in shape["members"].as_object().into_iter().flatten() {
            let merged = members.entry(member.clone()).or_insert_with(|| json!({}));
            if let Some(target) = local.get("target") {
                merged["target"] = target.clone();
            }
            for (t, v) in local["traits"].as_object().into_iter().flatten() {
                merged["traits"][t] = v.clone();
            }
        }
        members
    }

    /// 値が shape の形に合うかを見て、合わない所を `faults` に足す。
    fn check(&self, value: &Value, target: &str, path: &str, faults: &mut Vec<String>) {
        let mut fault = |what: &str| faults.push(format!("{path}: {what}（{target}）: {value}"));
        let kind = match target {
            "smithy.api#String" | "smithy.api#Timestamp" => "string",
            "smithy.api#Boolean" | "smithy.api#PrimitiveBoolean" => "boolean",
            "smithy.api#Integer"
            | "smithy.api#Long"
            | "smithy.api#PrimitiveInteger"
            | "smithy.api#PrimitiveLong" => "integer",
            "smithy.api#Double" => "double",
            "smithy.api#Document" => return,
            _ => self.shape(target)["type"].as_str().expect("type"),
        };
        match kind {
            "string" | "timestamp" if !value.is_string() => fault("字でない"),
            "boolean" if !value.is_boolean() => fault("真偽でない"),
            "integer" | "long" if !value.is_i64() => fault("整数でない"),
            "double" if !value.is_number() => fault("数でない"),
            "enum" => {
                let known: Vec<&Value> = self.shape(target)["members"]
                    .as_object()
                    .expect("enum")
                    .values()
                    .map(|m| &m["traits"]["smithy.api#enumValue"])
                    .collect();
                if !known.contains(&value) {
                    fault("知らない語");
                }
            }
            "list" => match value.as_array() {
                None => fault("列でない"),
                Some(items) => {
                    let shape = self.shape(target);
                    let item = shape["member"]["target"].as_str().expect("list");
                    let sparse = shape["traits"].get("smithy.api#sparse").is_some();
                    for (i, v) in items.iter().enumerate() {
                        if !(v.is_null() && sparse) {
                            self.check(v, item, &format!("{path}[{i}]"), faults);
                        }
                    }
                }
            },
            "map" => match value.as_object() {
                None => fault("map でない"),
                Some(entries) => {
                    let item = self.shape(target)["value"]["target"].as_str().expect("map");
                    for (k, v) in entries {
                        self.check(v, item, &format!("{path}.{k}"), faults);
                    }
                }
            },
            "structure" => match value.as_object() {
                None => fault("構造でない"),
                Some(fields) => {
                    for (member, m) in self.members(target) {
                        if bound_outside_body(&m) {
                            continue;
                        }
                        let target = m["target"].as_str().expect("target");
                        match fields.get(&member) {
                            Some(v) if !v.is_null() => {
                                self.check(v, target, &format!("{path}.{member}"), faults);
                            }
                            _ if m["traits"].get("smithy.api#required").is_some() => {
                                faults.push(format!("{path}.{member}: @required の欄が無い"));
                            }
                            _ => {}
                        }
                    }
                }
            },
            "union" => {
                let members = self.members(target);
                match value.as_object().map(|o| o.iter().collect::<Vec<_>>()) {
                    Some(set) if set.len() == 1 && members.contains_key(set[0].0) => {
                        let (k, v) = set[0];
                        let t = members[k]["target"].as_str().expect("union");
                        self.check(v, t, &format!("{path}.{k}"), faults);
                    }
                    _ => fault("union の形でない"),
                }
            }
            _ => {}
        }
    }
}

/// 本文の外（路・query・header・状態の番号）に載る欄か。
fn bound_outside_body(member: &Value) -> bool {
    [
        "smithy.api#httpLabel",
        "smithy.api#httpQuery",
        "smithy.api#httpHeader",
        "smithy.api#httpResponseCode",
    ]
    .iter()
    .any(|t| member["traits"].get(*t).is_some())
}

fn short(name: &str) -> &str {
    name.rsplit('#').next().unwrap_or(name)
}

/// 4.1.1 の形の要求 1 本。
struct Call {
    operation: &'static str,
    method: Method,
    uri: String,
    body: Option<Value>,
}

fn call(operation: &'static str, method: Method, uri: impl Into<String>) -> Call {
    Call {
        operation,
        method,
        uri: uri.into(),
        body: None,
    }
}

fn with_body(operation: &'static str, method: Method, uri: impl Into<String>, body: Value) -> Call {
    Call {
        body: Some(body),
        ..call(operation, method, uri)
    }
}

/// 要求が、4.1.1 の定義の http（method・路）と入力の形（query の名・本文の欄）に合い、@deprecated の欄を使わないかを見る。
fn request_fits(model: &Model, c: &Call) {
    let op = model.shape(&format!("ai.castlist#{}", c.operation));
    let http = &op["traits"]["smithy.api#http"];
    assert_eq!(http["method"], c.method.as_str(), "{}", c.operation);
    let (path, query) = c.uri.split_once('?').unwrap_or((&c.uri, ""));
    let pattern: Vec<&str> = http["uri"].as_str().expect("uri").split('/').collect();
    let segments: Vec<&str> = path.split('/').collect();
    assert_eq!(pattern.len(), segments.len(), "{}: {}", c.operation, c.uri);
    for (p, s) in pattern.iter().zip(&segments) {
        assert!(
            p.starts_with('{') || p == s,
            "{}: {} が {p} でない",
            c.operation,
            s
        );
    }
    let input = model.members(op["input"]["target"].as_str().expect("input"));
    let names: BTreeSet<&str> = input
        .values()
        .filter_map(|m| m["traits"]["smithy.api#httpQuery"].as_str())
        .collect();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let name = pair.split('=').next().unwrap_or_default();
        assert!(
            names.contains(name),
            "{}: query {name} は 4.1.1 に無いか、@deprecated",
            c.operation
        );
    }
    let body = c.body.as_ref().and_then(Value::as_object);
    for (member, m) in &input {
        if bound_outside_body(m) {
            continue;
        }
        if m["traits"].get("smithy.api#required").is_some() {
            assert!(
                body.is_some_and(|b| b.contains_key(member)),
                "{}: 本文に @required の {member} が無い",
                c.operation
            );
        }
    }
    for key in body.into_iter().flat_map(|b| b.keys()) {
        assert!(
            input.contains_key(key),
            "{}: 本文の {key} は 4.1.1 に無いか、@deprecated",
            c.operation
        );
    }
}

/// 新しい名の欄のうち、空でない値（null・空の字・空の列・空の map でない）を持つ物を、答えの全体で集める。
fn filled(value: &Value, seen: &mut BTreeSet<&'static str>) {
    match value {
        Value::Object(fields) => {
            for name in SESSION_FIELDS {
                let full = match fields.get(name) {
                    Some(Value::String(s)) => !s.is_empty(),
                    Some(Value::Array(a)) => !a.is_empty(),
                    Some(Value::Object(o)) => !o.is_empty(),
                    Some(Value::Null) | None => false,
                    Some(_) => true,
                };
                if full {
                    seen.insert(name);
                }
            }
            fields.values().for_each(|v| filled(v, seen));
        }
        Value::Array(items) => items.iter().for_each(|v| filled(v, seen)),
        _ => {}
    }
}

/// 今を秒に丸めた時刻から `secs` 秒ずらした時刻（RFC 3339・UTC）。
fn second(secs: i64) -> String {
    let t = OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .expect("時刻")
        + time::Duration::seconds(secs);
    t.format(&Rfc3339).expect("時刻")
}

/// 使用量の窓（`fromAt`・`toAt`）: 今を秒に丸めた時刻と、その時の頭。どちらも同じ UTC の時の内に入る
/// （`second(-60)` からだと、時の頭の 1 分の内に流すと前の時にまたがり、400 になる）。
fn hour_span() -> (String, String) {
    let to = OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .expect("時刻");
    let from = to
        .replace_minute(0)
        .and_then(|t| t.replace_second(0))
        .expect("時刻");
    (
        from.format(&Rfc3339).expect("時刻"),
        to.format(&Rfc3339).expect("時刻"),
    )
}

#[tokio::test]
async fn requests_shaped_by_4_1_1_get_answers_shaped_by_4_1_1() {
    let model = Model::load();
    let s = sample().await;
    let app: &App = &s.app;
    s.app.tool_event_at("s-auditor", 1, &now(), &now()).await;
    let (se2, se3, auditor) = (s.id("se.2"), s.id("se.3"), s.id("auditor.1"));
    let window = format!("from={}&to={}", second(-3600), second(3600));
    let (from_at, to_at) = hour_span();
    let calls = vec![
        // 書く操作を先に（後の読む操作の答えに載るように）。
        with_body(
            "RegisterSession",
            Method::POST,
            "/api/sessions",
            member("se", "s-se4", "software-engineer", "workspace:7"),
        ),
        with_body(
            "PutEvent",
            Method::PUT,
            "/api/events/e-v41",
            ev(AUDITOR, "reported_in", json!({}), &second(0)),
        ),
        with_body(
            "PutLink",
            Method::PUT,
            "/api/links/l-v41",
            line("continued", SE2, "claude.session:s-se4"),
        ),
        with_body(
            "PutSetting",
            Method::PUT,
            "/api/settings/t-v41",
            observed(AUDITOR, OPUS, "high"),
        ),
        with_body(
            "PutUsage",
            Method::PUT,
            "/api/usage/u-v41",
            json!({
                "issuer": "tpm", "by": AUDITOR, "model": OPUS, "speed": "standard", "serviceTier": "standard",
                "fromAt": from_at, "toAt": to_at, "apiRequestCount": 1, "inputTokens": 10,
                "outputTokens": 20, "cacheReadTokens": 0, "cacheWrite5mTokens": 0, "cacheWrite1hTokens": 0,
                "webSearchRequests": 0, "webFetchRequests": 0, "costMicroUsd": 100, "peakTotalInputTokens": 10,
                "buckets": [{ "bucket": 0, "apiRequestCount": 1, "costMicroUsd": 100 }], "sentAt": second(0),
            }),
        ),
        with_body(
            "PutWork",
            Method::PUT,
            "/api/work/w-v41",
            json!({ "issuer": "tpm", "by": AUDITOR, "kind": "done", "occurredAt": second(0), "key": "t-2gjz", "sentAt": second(0) }),
        ),
        with_body(
            "PutRequestInterval",
            Method::PUT,
            "/api/request-intervals/r-v41",
            json!({
                "issuer": "tpm", "by": AUDITOR, "at": second(0), "model": OPUS, "intervalMs": 3_900_000,
                "contextTokens": 150_000, "cacheReadTokens": 0, "cacheWrite5mTokens": 0,
                "cacheWrite1hTokens": 150_000, "result": "miss", "afterCompaction": false,
                "writeCostMicroUsd": 1_875_000, "sentAt": second(0),
            }),
        ),
        call("GetHealth", Method::GET, "/healthz"),
        call("GetSession", Method::GET, format!("/api/sessions/{se2}")),
        call(
            "ListSessions",
            Method::GET,
            "/api/sessions?label=project:castlist",
        ),
        call(
            "GetSessionLineage",
            Method::GET,
            format!("/api/sessions/{se3}/lineage"),
        ),
        call(
            "ListSessionSettings",
            Method::GET,
            format!("/api/sessions/{se2}/settings"),
        ),
        call(
            "GetSessionSettingAt",
            Method::GET,
            format!("/api/sessions/{se2}/settings/at?time={}", second(0)),
        ),
        with_body(
            "ResolveSessions",
            Method::POST,
            "/api/sessions/resolve",
            json!({ "issuer": "tpm", "refs": [SE2, "claude.session:s-none"] }),
        ),
        call(
            "ListEvents",
            Method::GET,
            format!("/api/events?session={se2}"),
        ),
        call("ListSettings", Method::GET, "/api/settings"),
        call(
            "ListUsage",
            Method::GET,
            format!("/api/usage?{window}&sessionId={auditor}"),
        ),
        call(
            "ListWork",
            Method::GET,
            format!("/api/work?{window}&sessionId={auditor}"),
        ),
        call("GetTimeline", Method::GET, "/api/timeline"),
        call("GetGraph", Method::GET, "/api/graph"),
        call(
            "GetToolUseFrame",
            Method::GET,
            format!("/api/frames/tool-use?{window}"),
        ),
        call(
            "GetRequestIntervalFrame",
            Method::GET,
            format!("/api/frames/request-intervals?{window}"),
        ),
    ];
    let sent: BTreeSet<String> = calls.iter().map(|c| c.operation.to_owned()).collect();
    assert_eq!(
        sent,
        model.operations(),
        "5.0.0 に残る 4.1.1 の操作をみな送る"
    );
    assert_eq!(sent.len(), 22);

    let mut faults = Vec::new();
    let mut seen = BTreeSet::new();
    for c in &calls {
        request_fits(&model, c);
        let (status, _, answer) = match (&c.method, &c.body) {
            (&Method::GET, None) => app.get(&c.uri).await,
            (&Method::POST, Some(body)) => app.post(&c.uri, body).await,
            (&Method::PUT, Some(body)) => app.put(&c.uri, body).await,
            _ => unreachable!("{}", c.operation),
        };
        assert!(
            status.is_success(),
            "{} {}: {status} {answer}",
            c.operation,
            c.uri
        );
        let op = model.shape(&format!("ai.castlist#{}", c.operation));
        let output = op["output"]["target"].as_str().expect("output");
        model.check(&answer, output, c.operation, &mut faults);
        filled(&answer, &mut seen);
    }
    assert!(
        faults.is_empty(),
        "4.1.1 の形と違う:\n{}",
        faults.join("\n")
    );
    assert_eq!(
        seen,
        BTreeSet::from(SESSION_FIELDS),
        "値の入った新しい名の欄"
    );
}

/// 試験の形を見る物が、4.1.1 に無い物を通さず、@deprecated の操作と欄を外すこと（見る物の試験）。
#[test]
fn the_shape_check_refuses_what_4_1_1_lacks_and_skips_what_5_0_0_dropped() {
    let model = Model::load();
    let mut faults = Vec::new();
    model.check(
        &json!({ "session": { "id": "x" }, "created": true }),
        "ai.castlist#RegisterSessionOutput",
        "RegisterSession",
        &mut faults,
    );
    assert!(
        faults
            .iter()
            .any(|f| f.contains(".session.name: @required")),
        "{faults:?}"
    );
    let mut faults = Vec::new();
    model.check(
        &json!({ "status": 1 }),
        "ai.castlist#GetHealthOutput",
        "GetHealth",
        &mut faults,
    );
    assert!(!faults.is_empty(), "型の違いを見ない");

    // @deprecated の操作と欄は、4.1.1 の AST には在るが、見る物から外れる。
    assert!(model.shape("ai.castlist#RegisterActor")["traits"][DEPRECATED].is_object());
    assert!(!model.operations().contains("RegisterActor"));
    let all = model.all_members("ai.castlist#ListUsageOutput");
    assert!(all.contains_key("actors") && all.contains_key("sessions"));
    let kept = model.members("ai.castlist#ListUsageOutput");
    assert!(!kept.contains_key("actors") && kept.contains_key("sessions"));
}
