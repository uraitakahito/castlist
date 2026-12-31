//! GetToolUseFrame: 道具の呼び（`POST /v1/logs` で受けた出来事）を「セッション × 1 時間」に束ね、heptascope の受け渡しの形
//! （`heptascope/1` の frame）で読む（3.2.0 から。AI-60）。束ねるのは SQL（[`TOOL_USE_WINDOW`]）で、ここでは窓の長さを見て、
//! 行を列ごとの並びに直す。
//!
//! 行は時とセッションの id の順。答えが [`FRAME_MAX`] を越える所でページを切り、続きの印を `next` に返す（7.4.0 から。AI-132。前は古い方の
//! 行を切った）。列（ラベルの鍵）と `notes.unboundRows` を窓の全部から出すので、どのページも窓の全部を束ね、印より後ろの行を詰める。
//! 名乗っていない会話（当たるセッションの無い会話）の出来事は行にせず、数を `notes.unboundRows` に出す。
use std::collections::BTreeSet;
use std::sync::Arc;

use castlist_sdk::error::{GetToolUseFrameError, ValidationException};
use castlist_sdk::input::GetToolUseFrameInput;
use castlist_sdk::model::{FrameField, FrameSource, ToolUseNotes};
use castlist_sdk::output::GetToolUseFrameOutput;
use serde_json::{Value, json};
use sqlx::FromRow;

use crate::db::{self, Db, TOOL_USE_WINDOW};
use crate::errors::Failure;
use crate::frame_next::{self, Frame, Window};
use crate::i18n::text;
use crate::request_interval_frame::{
    FRAME_MAX, both, columns, field, field_json, json_len, label_cells, label_names, measure,
};
use crate::rows::document;
use crate::usage_frame::{Labels, labels};
use crate::{datetime, stored_time};

const OPERATION: &str = "GetToolUseFrame";

/// 窓（`to - from`）の上限。
const MAX_WINDOW: time::Duration = time::Duration::days(31);

/// 行の外（列の記述など）の大きさの見積もりに足す余り。
const HEAD_SLACK: usize = 1024;

/// frame の出どころの名（heptascope の `HEPTASCOPE_SOURCES` の名と同じ）。
const SOURCE: &str = "tool-use";

/// 色の割り当てに使うラベルの鍵（roster が Code Mode のメンバーのセッションに付ける）。
const CODE_MODE_LABEL: &str = "tpm.code-mode";

/// 数の列（[`ToolRow::counts`] と同じ並び）の名・見出し・単位・説明。
const COUNTS: [(&str, &str, &str, &str, &str, &str); 8] = [
    (
        "requests",
        "リクエスト",
        "Requests",
        "{request}",
        "本会話と subagent の model へのリクエスト",
        "Model requests of the main conversation and subagents",
    ),
    (
        "otherRequests",
        "ほかのリクエスト",
        "Other requests",
        "{request}",
        "圧縮・補いなど、本会話と subagent のほかのリクエスト",
        "Requests for compaction, auxiliary work and others",
    ),
    (
        "toolCalls",
        "道具の呼び",
        "Tool calls",
        "{call}",
        "終えた道具の呼び（JavaScript の中の呼びも含む）",
        "Completed tool calls, including calls from JavaScript",
    ),
    (
        "callsFromCode",
        "コードからの呼び",
        "Calls from code",
        "{call}",
        "Code Mode の JavaScript の中から出た道具の呼び",
        "Tool calls made from Code Mode JavaScript",
    ),
    (
        "modelCalls",
        "model の呼び",
        "Model calls",
        "{call}",
        "model がじかに出した道具の呼び（toolCalls − callsFromCode）",
        "Tool calls made directly by the model (toolCalls - callsFromCode)",
    ),
    (
        "replRuns",
        "REPL の実行",
        "REPL runs",
        "{call}",
        "REPL の道具の呼び（JavaScript を 1 度流した数）",
        "Calls of the REPL tool (JavaScript runs)",
    ),
    (
        "failedCalls",
        "出来なかった呼び",
        "Failed calls",
        "{call}",
        "success が false の道具の呼び",
        "Tool calls with success false",
    ),
    (
        "resultBytes",
        "結果の大きさ",
        "Result size",
        "By",
        "道具の結果の byte 数の和",
        "Sum of tool result sizes in bytes",
    ),
];

fn invalid(message: impl Into<String>) -> GetToolUseFrameError {
    ValidationException {
        message: message.into(),
        field_list: None,
    }
    .into()
}

/// 窓の 1 行（セッション × 1 時間。時とセッションの id の順に読む）。セッションの無い行は、名乗っていない会話の出来事の和。
#[derive(FromRow)]
struct ToolRow {
    hour: String,
    session_id: Option<String>,
    session_name: Option<String>,
    requests: i64,
    other_requests: i64,
    tool_calls: i64,
    calls_from_code: i64,
    repl_runs: i64,
    failed_calls: i64,
    result_bytes: i64,
    events: i64,
}

/// セッションの在る行。
struct Row {
    hour: String,
    session_id: String,
    session_name: String,
    counts: [i64; 8],
}

impl ToolRow {
    fn counts(&self) -> [i64; 8] {
        [
            self.requests,
            self.other_requests,
            self.tool_calls,
            self.calls_from_code,
            self.tool_calls - self.calls_from_code,
            self.repl_runs,
            self.failed_calls,
            self.result_bytes,
        ]
    }
}

impl Row {
    /// 列の順の値（時刻・セッションの id と名・ラベルの列・数の列と比の列）。比は行ごとには出さない（null）。
    fn cells(&self, labels: &Labels, keys: &[String]) -> Vec<Value> {
        let mut cells = vec![
            json!(self.hour),
            json!(self.session_id),
            json!(self.session_name),
        ];
        cells.extend(label_cells(labels, &self.session_id, keys));
        cells.extend(self.counts.into_iter().map(|n| json!(n)));
        cells.extend([Value::Null, Value::Null]);
        cells
    }
}

pub async fn get_tool_use_frame(
    db: Arc<Db>,
    input: GetToolUseFrameInput,
) -> Result<GetToolUseFrameOutput, GetToolUseFrameError> {
    if input.to.as_nanos() - input.from.as_nanos() > MAX_WINDOW.whole_nanoseconds() {
        return Err(invalid(text("tool-use-span-too-long")));
    }
    let from = stored_time("from", &input.from).map_err(invalid)?;
    let to = stored_time("to", &input.to).map_err(invalid)?;
    let as_of = db::now();
    let (rows, unbound, labels) = read(&db, &from, &to)
        .await
        .map_err(|e| Failure::db(OPERATION, e))?;
    // 列は窓の全部の行のセッションの鍵（どのページも同じ）。
    let keys = label_keys(&rows, &labels);
    let window = Window {
        frame: Frame::ToolUse,
        from: &from,
        to: &to,
        fingerprint: frame_next::fingerprint(&keys),
        unbound: Some(unbound),
    };
    let cursor = input
        .next
        .as_deref()
        .map(|next| window.read(next))
        .transpose()
        .map_err(invalid)?;
    let hints = hints(&keys);
    let fields = fields(&keys);
    let head = head_bytes(&fields, &hints, unbound, &window.longest_token());
    let budget = FRAME_MAX
        .checked_sub(head)
        .ok_or_else(|| invalid(text("frame-too-wide")))?;
    // 印より後ろの行（行は時とセッションの id の順。その組は窓の中で 1 つ）。
    let start = cursor.map_or(0, |c| {
        rows.partition_point(|r| {
            (r.hour.as_str(), r.session_id.as_str()) <= (c.time.as_str(), c.tie.as_str())
        })
    });
    let mut page = Vec::new();
    let mut used = 0;
    let mut more = false;
    for row in &rows[start..] {
        let cells = row.cells(&labels, &keys);
        // 値の字と、値ごとの区切り。
        used += cells.iter().map(json_len).sum::<usize>() + cells.len();
        if used > budget {
            if page.is_empty() {
                return Err(invalid(text("frame-too-wide")));
            }
            more = true;
            break;
        }
        page.push((row, cells));
    }
    let next = match page.last() {
        Some((last, _)) if more => Some(window.token(&last.hour, &last.session_id)),
        _ => None,
    };
    let data = |e: String| Failure::data(OPERATION, &e);
    Ok(GetToolUseFrameOutput {
        protocol: "heptascope/1".to_owned(),
        source: FrameSource {
            name: SOURCE.to_owned(),
            title: Some(both("道具の呼び", "Tool use")),
        },
        from: input.from,
        to: input.to,
        as_of: datetime(&as_of).map_err(data)?,
        values: columns(page.into_iter().map(|(_, cells)| cells), fields.len()),
        fields,
        next,
        truncated: false,
        truncated_by: None,
        hints: document(hints),
        notes: ToolUseNotes {
            unbound_rows: unbound,
        },
    })
}

/// 窓の行（時とセッションの id の順）と、名乗っていない会話の出来事の数と、行のセッションのラベル（セッション → 鍵 → 値）。
async fn read(db: &Db, from: &str, to: &str) -> Result<(Vec<Row>, i64, Labels), sqlx::Error> {
    let mut tx = db.heavy().begin().await?;
    let found: Vec<ToolRow> = sqlx::query_as(TOOL_USE_WINDOW)
        .bind(from)
        .bind(to)
        .fetch_all(&mut *tx)
        .await?;
    let mut unbound = 0;
    let mut rows = Vec::with_capacity(found.len());
    for row in found {
        let counts = row.counts();
        match row.session_id {
            Some(session_id) => rows.push(Row {
                hour: row.hour,
                session_name: row.session_name.unwrap_or_else(|| session_id.clone()),
                session_id,
                counts,
            }),
            None => unbound += row.events,
        }
    }
    // 順は Rust の字の比べで決める（印の後ろを探すのと同じ比べ。SQL の順と同じ byte の順）。
    rows.sort_by(|a, b| (&a.hour, &a.session_id).cmp(&(&b.hour, &b.session_id)));
    let labels = labels(&mut tx, rows.iter().map(|r| r.session_id.as_str())).await?;
    tx.commit().await?;
    Ok((rows, unbound, labels))
}

/// 行のセッションのラベルの鍵の和（鍵の順）。
fn label_keys(rows: &[Row], labels: &Labels) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for row in rows {
        if let Some(own) = labels.get(&row.session_id) {
            keys.extend(own.keys().cloned());
        }
    }
    keys.into_iter().collect()
}

/// 行の無い答えの大きさの見積もり（列の記述・空の列の並び・手がかり・注・いちばん長い形の `next`。余りを足す）。
fn head_bytes(fields: &[FrameField], hints: &Value, unbound: i64, next: &str) -> usize {
    let fields: Vec<Value> = fields.iter().map(field_json).collect();
    let head = json!({
        "protocol": "heptascope/1",
        "source": { "name": SOURCE, "title": { "ja": "道具の呼び", "en": "Tool use" } },
        "from": "0000-00-00T00:00:00.000000000Z",
        "to": "0000-00-00T00:00:00.000000000Z",
        "asOf": "0000-00-00T00:00:00.000000000Z",
        "values": vec![Value::Array(Vec::new()); fields.len()],
        "fields": fields,
        "next": next,
        "truncated": false,
        "hints": hints,
        "notes": { "unboundRows": unbound },
    });
    json_len(&head) + HEAD_SLACK
}

/// 画面の手がかり: 主の量・散布図と空間の初めの割り当て（Code Mode のラベルの列が在る時だけ色を付ける）・
/// 使用量と仕事の表との結び。
fn hints(keys: &[String]) -> Value {
    let mut scatter = json!({ "x": "time", "y": "callsPerRequest" });
    let mut space =
        json!({ "x": "time", "y": "session", "z": "callsPerRequest", "size": "toolCalls" });
    if let Some(name) = keys
        .iter()
        .zip(label_names(keys))
        .find_map(|(key, name)| (key == CODE_MODE_LABEL).then_some(name))
    {
        scatter["color"] = json!(name);
        space["color"] = json!(name);
    }
    json!({
        "primary": "callsPerRequest",
        "defaults": { "scatter": scatter, "space": space },
        "joined": [{
            "id": "tool-use-usage-work",
            "label": { "ja": "セッションごとの使用量と仕事と道具の呼び", "en": "Usage, work and tool use by session" },
            "tables": [
                { "source": "castlist", "table": "usage" },
                { "source": "castlist", "table": "work" },
                { "source": SOURCE },
            ],
            "on": "session",
            "require": { "left": 0 },
        }],
    })
}

/// 列の記述（[`Row::cells`] と同じ並び）。
fn fields(keys: &[String]) -> Vec<FrameField> {
    let latest = || Some(document(json!("latest")));
    let mut fields = vec![
        FrameField {
            bucket: Some("PT1H".to_owned()),
            description: Some(both(
                "1 時間の始め（UTC）。窓の始めが時の途中なら、初めの時の行は窓の始め",
                "Start of the hour (UTC); the start of the window for the first hour when the window starts mid-hour",
            )),
            ..field("time", "datetime", "time", both("時刻", "Time"))
        },
        FrameField {
            key: Some(true),
            entity: Some("session".to_owned()),
            hidden: Some(true),
            description: Some(both(
                "castlist のセッションの id（ほかの表と結ぶ鍵）",
                "castlist session id (the key to join other tables)",
            )),
            ..field(
                "sessionId",
                "string",
                "dimension",
                both("セッションの id", "Session id"),
            )
        },
        FrameField {
            aggregate: latest(),
            ..field(
                "session",
                "string",
                "dimension",
                both("セッション", "Session"),
            )
        },
    ];
    for (key, name) in keys.iter().zip(label_names(keys)) {
        fields.push(FrameField {
            aggregate: latest(),
            description: Some(both(
                &format!("セッションのラベル {key} の値"),
                &format!("Value of the session label {key}"),
            )),
            ..field(name, "string", "dimension", both(key, key))
        });
    }
    for (name, ja, en, unit, about_ja, about_en) in COUNTS {
        fields.push(FrameField {
            description: Some(both(about_ja, about_en)),
            ..measure(name, "integer", both(ja, en), Some(unit), json!("sum"))
        });
    }
    fields.extend([
        FrameField {
            description: Some(both(
                "リクエスト 1 つあたりの道具の呼び（toolCalls ÷ requests）",
                "Tool calls per request (toolCalls / requests)",
            )),
            ..measure(
                "callsPerRequest",
                "number",
                both("リクエストあたりの呼び", "Calls per request"),
                None,
                json!({ "ratio": ["toolCalls", "requests"] }),
            )
        },
        FrameField {
            description: Some(both(
                "道具の呼びのうち JavaScript の中から出た割合（callsFromCode ÷ toolCalls）",
                "Share of tool calls made from JavaScript (callsFromCode / toolCalls)",
            )),
            ..measure(
                "fromCodeShare",
                "number",
                both("コードからの割合", "Share from code"),
                None,
                json!({ "ratio": ["callsFromCode", "toolCalls"] }),
            )
        },
    ]);
    fields
}
