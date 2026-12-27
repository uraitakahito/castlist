//! GetToolUseFrame: 道具の呼び（`POST /v1/logs` で受けた出来事）を「セッション × 1 時間」に束ね、heptascope の受け渡しの形
//! （`heptascope/1` の frame）で読む（3.2.0 から。AI-60）。束ねるのは SQL（[`TOOL_USE_WINDOW`]）で、ここでは窓の長さを見て、
//! 行を列ごとの並びに直す。ページに分けず、答えが [`FRAME_MAX`] を越える所で古い方の行を切る（[`crate::request_interval_frame`] と同じ）。
//! 名乗っていない会話（当たるセッションの無い会話）の出来事は行にせず、数を `notes.unboundRows` に出す。
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use castlist_sdk::error::{GetToolUseFrameError, ValidationException};
use castlist_sdk::input::GetToolUseFrameInput;
use castlist_sdk::model::{FrameField, FrameSource, ToolUseNotes};
use castlist_sdk::output::GetToolUseFrameOutput;
use serde_json::{Value, json};
use sqlx::FromRow;

use crate::db::{self, Db, TOOL_USE_WINDOW};
use crate::errors::Failure;
use crate::i18n::text;
use crate::request_interval_frame::{
    FRAME_MAX, both, field, field_json, json_len, label_names, measure,
};
use crate::rows::document;
use crate::search::SESSION_LABELS;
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

/// 窓の 1 行（セッション × 1 時間。新しい順に読む）。セッションの無い行は、名乗っていない会話の出来事の和。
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
    /// ラベルの列より前の値（時刻・セッションの id と名）と、後の値（数の列と比の列）。比は行ごとには出さない（null）。
    fn cells(&self) -> ([Value; 3], impl Iterator<Item = Value>) {
        (
            [
                json!(self.hour),
                json!(self.session_id),
                json!(self.session_name),
            ],
            self.counts
                .into_iter()
                .map(|n| json!(n))
                .chain([Value::Null, Value::Null]),
        )
    }
}

type Labels = BTreeMap<String, BTreeMap<String, String>>;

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
    let data = |e: String| Failure::data(OPERATION, &e);
    let mut frame = GetToolUseFrameOutput {
        protocol: "heptascope/1".to_owned(),
        source: FrameSource {
            name: SOURCE.to_owned(),
            title: Some(both("道具の呼び", "Tool use")),
        },
        from: input.from,
        to: input.to,
        as_of: datetime(&as_of).map_err(data)?,
        fields: Vec::new(),
        values: Vec::new(),
        truncated: false,
        truncated_by: None,
        hints: document(Value::Null),
        notes: ToolUseNotes {
            unbound_rows: unbound,
        },
    };
    // 大きさは、窓のどのセッションのラベルの列も持つとして測る（切った後に列が減っても、大きくはならない）。
    let all_keys = label_keys(&rows, &labels);
    let head = head_bytes(&frame, &all_keys);
    let kept = fit(&rows, &labels, &all_keys, head);
    if kept < rows.len() {
        frame.truncated = true;
        frame.truncated_by = Some("size".to_owned());
    }
    // 残すのは新しい方の行。答えは時刻の順。
    let kept: Vec<&Row> = rows[..kept].iter().rev().collect();
    let keys = label_keys(kept.iter().copied(), &labels);
    frame.hints = document(hints(&keys));
    frame.fields = fields(&keys);
    frame.values = columns(&kept, &labels, &keys);
    Ok(frame)
}

/// 窓の行（新しい順）と、名乗っていない会話の出来事の数と、出てきたセッションのラベル（セッション → 鍵 → 値）。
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
    let ids: BTreeSet<&str> = rows.iter().map(|r| r.session_id.as_str()).collect();
    let found: Vec<(String, String, String)> = sqlx::query_as(SESSION_LABELS)
        .bind(Value::from(ids.into_iter().collect::<Vec<_>>()).to_string())
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    let mut labels = Labels::new();
    for (session, key, value) in found {
        labels.entry(session).or_default().insert(key, value);
    }
    Ok((rows, unbound, labels))
}

/// 行のセッションのラベルの鍵の和（鍵の順）。
fn label_keys<'a>(rows: impl IntoIterator<Item = &'a Row>, labels: &Labels) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for row in rows {
        if let Some(own) = labels.get(&row.session_id) {
            keys.extend(own.keys().cloned());
        }
    }
    keys.into_iter().collect()
}

/// 1 行のラベルの列の値（鍵の順。セッションに無い鍵は null）。
fn label_cells<'a>(
    row: &'a Row,
    labels: &'a Labels,
    keys: &'a [String],
) -> impl Iterator<Item = Value> + 'a {
    let own = labels.get(&row.session_id);
    keys.iter().map(move |key| {
        own.and_then(|o| o.get(key))
            .map_or(Value::Null, |v| json!(v))
    })
}

/// 1 行の値（列の並び）。
fn cells<'a>(
    row: &'a Row,
    labels: &'a Labels,
    keys: &'a [String],
) -> impl Iterator<Item = Value> + 'a {
    let (front, back) = row.cells();
    front
        .into_iter()
        .chain(label_cells(row, labels, keys))
        .chain(back)
}

/// 新しい方から、答えが [`FRAME_MAX`] に収まる行の数。`head` は行の無い答えの大きさ。
/// 列ごとに、値の字と、2 つ目から前に付く区切り（`,`）を足す。
fn fit(rows: &[Row], labels: &Labels, keys: &[String], head: usize) -> usize {
    let columns = 13 + keys.len();
    let mut total = head;
    for (n, row) in rows.iter().enumerate() {
        let size: usize = cells(row, labels, keys).map(|v| json_len(&v)).sum();
        total += size + if n == 0 { 0 } else { columns };
        if total > FRAME_MAX {
            return n;
        }
    }
    rows.len()
}

/// 行の無い答えの大きさの見積もり（列の記述・空の列の並び・手がかり・注。`truncatedBy` は在るとして測り、余りを足す）。
fn head_bytes(frame: &GetToolUseFrameOutput, keys: &[String]) -> usize {
    let fields: Vec<Value> = fields(keys).iter().map(field_json).collect();
    let head = json!({
        "protocol": frame.protocol,
        "source": {
            "name": frame.source.name,
            "title": frame.source.title.as_ref().map(|t| json!({ "ja": t.ja, "en": t.en })),
        },
        "from": "0000-00-00T00:00:00.000000000Z",
        "to": "0000-00-00T00:00:00.000000000Z",
        "asOf": "0000-00-00T00:00:00.000000000Z",
        "values": vec![Value::Array(Vec::new()); fields.len()],
        "fields": fields,
        "truncated": true,
        "truncatedBy": "size",
        "hints": hints(keys),
        "notes": { "unboundRows": frame.notes.unbound_rows },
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

/// 列ごとの値の並び（行は時刻の順）。
fn columns(
    rows: &[&Row],
    labels: &Labels,
    keys: &[String],
) -> Vec<Vec<Option<aws_smithy_types::Document>>> {
    let mut columns: Vec<Vec<Option<aws_smithy_types::Document>>> =
        vec![Vec::with_capacity(rows.len()); 13 + keys.len()];
    for row in rows {
        for (column, cell) in columns.iter_mut().zip(cells(row, labels, keys)) {
            column.push(Some(document(cell)));
        }
    }
    columns
}

/// 列の記述（[`cells`] と同じ並び）。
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
