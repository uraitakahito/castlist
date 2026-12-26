//! GetRequestIntervalFrame: リクエストの間隔と cache を、heptascope の受け渡しの形（`heptascope/1` の frame）で読む。値の形（時刻）と、from と to が
//! 在ることは定義（model/）が見てあるので、ここでは窓の長さを見て、行を列ごとの並びに直す。ページに分けず、答えが
//! [`FRAME_MAX`] を越える所で古い方の行を切る。
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use castlist_sdk::error::{GetRequestIntervalFrameError, ValidationException};
use castlist_sdk::input::GetRequestIntervalFrameInput;
use castlist_sdk::model::{FrameField, FrameSource, FrameText, FrameValueNotes};
use castlist_sdk::output::GetRequestIntervalFrameOutput;
use serde_json::{Value, json};
use sqlx::FromRow;

use crate::db::{self, Db, REQUEST_INTERVAL_WINDOW};
use crate::errors::Failure;
use crate::i18n::text;
use crate::rows::document;
use crate::search::SESSION_LABELS;
use crate::{datetime, stored_time};

const OPERATION: &str = "GetRequestIntervalFrame";

/// 窓（`to - from`）の上限。
const MAX_WINDOW: time::Duration = time::Duration::days(31);

/// 答えの大きさの上限（3.5 MiB）。越える所で古い方の行を切る。
pub const FRAME_MAX: usize = 3_670_016;

/// ラベルの列のほかの列の数（[`GapRow::cells`] の前と後）。
const COLUMNS: usize = 13;

/// `intervalMinutes`（log の軸）の下の端（分。0.6 秒）。
const GAP_FLOOR_MINUTES: f64 = 0.01;

/// 1 行の値の字の数の下限（時刻だけで 26 字。列 14 本と区切り）。読む行の数の上限を、これで決める（越えて読んでも、みな切る）。
const MIN_ROW_BYTES: usize = 60;

/// 行の外（列の記述など）の大きさの見積もりに足す余り（見積もりと答えの字の違い。時刻の書き方など）。
const HEAD_SLACK: usize = 1024;

/// frame の出どころの名。
const SOURCE: &str = "request-intervals";

fn invalid(message: impl Into<String>) -> GetRequestIntervalFrameError {
    ValidationException {
        message: message.into(),
        field_list: None,
    }
    .into()
}

/// 窓の 1 行（新しい順に読む）。
#[derive(FromRow)]
struct GapRow {
    at: String,
    session_id: String,
    session_name: String,
    model: String,
    agent: Option<String>,
    interval_ms: i64,
    context_tokens: i64,
    cache_write_5m_tokens: i64,
    cache_write_1h_tokens: i64,
    result: String,
    after_compaction: bool,
    write_cost_micro_usd: i64,
}

impl GapRow {
    /// ラベルの列より前の値（時刻・セッションの名と id）と、後の値（model から後）。
    fn cells(&self) -> ([Value; 3], [Value; 10]) {
        let miss = self.result == "miss";
        let result = if self.after_compaction {
            "after-compaction"
        } else {
            self.result.as_str()
        };
        let miss_cost = if miss {
            self.write_cost_micro_usd as f64 / 1_000_000.0
        } else {
            0.0
        };
        (
            [
                json!(self.at),
                json!(self.session_name),
                json!(self.session_id),
            ],
            [
                json!(self.model),
                json!(self.agent.as_deref().unwrap_or("main")),
                json!(result),
                json!(self.interval_ms as f64 / 60_000.0),
                json!(self.context_tokens),
                json!(
                    self.cache_write_5m_tokens
                        .saturating_add(self.cache_write_1h_tokens)
                ),
                json!(miss_cost),
                json!(1),
                json!(i64::from(miss)),
                Value::Null,
            ],
        )
    }
}

pub async fn get_request_interval_frame(
    db: Arc<Db>,
    input: GetRequestIntervalFrameInput,
) -> Result<GetRequestIntervalFrameOutput, GetRequestIntervalFrameError> {
    if input.to.as_nanos() - input.from.as_nanos() > MAX_WINDOW.whole_nanoseconds() {
        return Err(invalid(text("request-interval-span-too-long")));
    }
    let from = stored_time("from", &input.from).map_err(invalid)?;
    let to = stored_time("to", &input.to).map_err(invalid)?;
    let as_of = db::now();
    let (rows, labels) = read(&db, &from, &to)
        .await
        .map_err(|e| Failure::db(OPERATION, e))?;
    let data = |e: String| Failure::data(OPERATION, &e);
    let mut frame = GetRequestIntervalFrameOutput {
        protocol: "heptascope/1".to_owned(),
        source: FrameSource {
            name: SOURCE.to_owned(),
            title: Some(both("リクエストの間隔と cache", "Cache gaps")),
        },
        from: input.from,
        to: input.to,
        as_of: datetime(&as_of).map_err(data)?,
        fields: Vec::new(),
        values: Vec::new(),
        truncated: false,
        truncated_by: None,
        hints: document(hints()),
    };
    // 大きさは、窓のどのセッションのラベルの列も持つとして測る（切った後に列が減っても、大きくはならない）。
    let all_keys = label_keys(&rows, &labels);
    let head = head_bytes(&frame, &fields(&all_keys));
    let kept = fit(&rows, &labels, &all_keys, head);
    if kept < rows.len() {
        frame.truncated = true;
        frame.truncated_by = Some("size".to_owned());
    }
    // 残すのは新しい方の行。答えは時刻の順。
    let kept: Vec<&GapRow> = rows[..kept].iter().rev().collect();
    let keys = label_keys(kept.iter().copied(), &labels);
    frame.fields = fields(&keys);
    frame.values = columns(&kept, &labels, &keys);
    Ok(frame)
}

/// 窓の行（新しい順。答えに入りうる数まで）と、出てきたセッションのラベル（セッション → 鍵 → 値）。
async fn read(
    db: &Db,
    from: &str,
    to: &str,
) -> Result<(Vec<GapRow>, BTreeMap<String, BTreeMap<String, String>>), sqlx::Error> {
    let limit = i64::try_from(FRAME_MAX / MIN_ROW_BYTES + 1).unwrap_or(i64::MAX);
    let mut tx = db.heavy().begin().await?;
    let rows: Vec<GapRow> = sqlx::query_as(REQUEST_INTERVAL_WINDOW)
        .bind(from)
        .bind(to)
        .bind(limit)
        .fetch_all(&mut *tx)
        .await?;
    let mut seen = HashSet::new();
    let ids: Vec<&str> = rows
        .iter()
        .map(|r| r.session_id.as_str())
        .filter(|id| seen.insert(*id))
        .collect();
    let found: Vec<(String, String, String)> = sqlx::query_as(SESSION_LABELS)
        .bind(Value::from(ids).to_string())
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    let mut labels: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (session, key, value) in found {
        labels.entry(session).or_default().insert(key, value);
    }
    Ok((rows, labels))
}

/// 行のセッションのラベルの鍵の和（鍵の順）。
fn label_keys<'a>(
    rows: impl IntoIterator<Item = &'a GapRow>,
    labels: &BTreeMap<String, BTreeMap<String, String>>,
) -> Vec<String> {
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
    row: &'a GapRow,
    labels: &'a BTreeMap<String, BTreeMap<String, String>>,
    keys: &'a [String],
) -> impl Iterator<Item = Value> + 'a {
    let own = labels.get(&row.session_id);
    keys.iter().map(move |key| {
        own.and_then(|o| o.get(key))
            .map_or(Value::Null, |v| json!(v))
    })
}

/// 新しい方から、答えが [`FRAME_MAX`] に収まる行の数。`head` は行の無い答えの大きさ。
/// 列ごとに、値の字と、2 つ目から前に付く区切り（`,`）を足す。
fn fit(
    rows: &[GapRow],
    labels: &BTreeMap<String, BTreeMap<String, String>>,
    keys: &[String],
    head: usize,
) -> usize {
    let columns = COLUMNS + keys.len();
    let mut total = head;
    for (n, row) in rows.iter().enumerate() {
        let (front, back) = row.cells();
        let cells = front
            .iter()
            .map(json_len)
            .chain(label_cells(row, labels, keys).map(|v| json_len(&v)))
            .chain(back.iter().map(json_len))
            .sum::<usize>();
        total += cells + if n == 0 { 0 } else { columns };
        if total > FRAME_MAX {
            return n;
        }
    }
    rows.len()
}

/// 行の無い答えの大きさの見積もり（列の記述と、空の列の並び。`truncatedBy` は在るとして測り、余りを足す）。
fn head_bytes(frame: &GetRequestIntervalFrameOutput, fields: &[FrameField]) -> usize {
    let fields: Vec<Value> = fields.iter().map(field_json).collect();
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
        "hints": hints(),
    });
    json_len(&head) + HEAD_SLACK
}

/// 画面の手がかり: 散布図と空間の初めの割り当てと、使用量と仕事の表との結び（`GetToolUseFrame` と同じ形）。
fn hints() -> Value {
    json!({
        "defaults": {
            "scatter": { "x": "intervalMinutes", "y": "contextTokens", "color": "result" },
            "space": { "x": "model", "y": "session", "z": "intervalMinutes", "color": "intervalMinutes", "size": "intervalMinutes" },
        },
        "joined": [{
            "id": "request-intervals-usage-work",
            "label": { "ja": "セッションごとの使用量と仕事とリクエストの間隔", "en": "Usage, work and cache gaps by session" },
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

/// 列の記述を、答えと同じ欄の JSON にする（大きさの見積もりだけに使う）。
pub(crate) fn field_json(f: &FrameField) -> Value {
    let text = |t: &Option<FrameText>| t.as_ref().map(|t| json!({ "ja": t.ja, "en": t.en }));
    json!({
        "name": f.name,
        "type": f.r#type,
        "role": f.role,
        "label": text(&f.label),
        "description": text(&f.description),
        "unit": f.unit,
        "currency": f.currency,
        "log": f.log,
        "floor": f.floor,
        // decimals は数か `{"min": n, "max": m}`。長い方の形で測る。
        "decimals": f.decimals.as_ref().map(|_| json!({ "min": 12, "max": 12 })),
        "bucket": f.bucket,
        "key": f.key,
        "entity": f.entity,
        "hidden": f.hidden,
        // aggregate の字は短い（ratio でも 40 字ほど）。上の余りで足りる。
        "aggregate": "median",
        "term": f.term,
        "links": f.links.as_ref().map(|links| {
            links
                .iter()
                .map(|l| {
                    let label = l.label.as_ref().map(|t| json!({ "ja": t.ja, "en": t.en }));
                    json!({ "url": l.url, "label": label, "except": l.except })
                })
                .collect::<Vec<_>>()
        }),
        "valueNotes": f.value_notes.as_ref().map(notes_json),
    })
}

/// 値の解説の JSON（大きさを測るのに使う）。
pub(crate) fn notes_json(notes: &FrameValueNotes) -> Value {
    let items: serde_json::Map<String, Value> = notes
        .items
        .iter()
        .map(|(value, note)| {
            let text = json!({ "ja": note.text.ja, "en": note.text.en });
            (value.clone(), json!({ "text": text, "url": note.url }))
        })
        .collect();
    json!({ "page": notes.page, "items": items })
}

/// 値の JSON の字の数（字を作らずに数える）。
pub(crate) fn json_len(value: &Value) -> usize {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len();
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    // Value は必ず書ける。
    let _ = serde_json::to_writer(&mut count, value);
    count.0
}

/// 列ごとの値の並び（行は時刻の順）。
fn columns(
    rows: &[&GapRow],
    labels: &BTreeMap<String, BTreeMap<String, String>>,
    keys: &[String],
) -> Vec<Vec<Option<aws_smithy_types::Document>>> {
    let mut columns: Vec<Vec<Option<aws_smithy_types::Document>>> =
        vec![Vec::with_capacity(rows.len()); COLUMNS + keys.len()];
    for row in rows {
        let (front, back) = row.cells();
        let cells = front
            .into_iter()
            .chain(label_cells(row, labels, keys))
            .chain(back);
        for (column, cell) in columns.iter_mut().zip(cells) {
            column.push(Some(document(cell)));
        }
    }
    columns
}

pub(crate) fn both(ja: &str, en: &str) -> FrameText {
    FrameText {
        ja: ja.to_owned(),
        en: en.to_owned(),
    }
}

/// 列の記述の素（名・型・役）。
pub(crate) fn field(
    name: impl Into<String>,
    kind: &str,
    role: &str,
    label: FrameText,
) -> FrameField {
    FrameField {
        name: name.into(),
        r#type: kind.to_owned(),
        role: role.to_owned(),
        label: Some(label),
        description: None,
        unit: None,
        currency: None,
        log: None,
        floor: None,
        bucket: None,
        key: None,
        entity: None,
        hidden: None,
        aggregate: None,
        decimals: None,
        term: None,
        links: None,
        value_notes: None,
    }
}

/// 数の列（単位 `unit`（UCUM）と、束ねる時のまとめ方 `aggregate`）。
pub(crate) fn measure(
    name: &str,
    kind: &str,
    label: FrameText,
    unit: Option<&str>,
    aggregate: Value,
) -> FrameField {
    FrameField {
        unit: unit.map(str::to_owned),
        aggregate: Some(document(aggregate)),
        ..field(name, kind, "measure", label)
    }
}

/// ラベルの鍵を列の名にする（`label_` と、字・数字・`_` のほかを `_` にした鍵。重なれば後ろに番号）。
pub(crate) fn label_names(keys: &[String]) -> Vec<String> {
    let mut used = HashSet::new();
    keys.iter()
        .map(|key| {
            let base: String = "label_"
                .chars()
                .chain(key.chars().map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' {
                        c
                    } else {
                        '_'
                    }
                }))
                .collect();
            let mut name = base.clone();
            let mut n = 2;
            while !used.insert(name.clone()) {
                name = format!("{base}_{n}");
                n += 1;
            }
            name
        })
        .collect()
}

/// 列の記述（[`GapRow::cells`] とラベルの列と同じ並び）。
fn fields(keys: &[String]) -> Vec<FrameField> {
    let mut fields = vec![
        field(
            "time",
            "datetime",
            "time",
            both("リクエストの時刻", "Request time"),
        ),
        field(
            "session",
            "string",
            "dimension",
            both("セッション", "Session"),
        ),
        // hexascope（今の heptascope）の組み込みの castlist の表と同じ名と印（セッションの名は出し手の違うセッションで重なりうるので、id で結ぶ）。
        // 束ねの鍵（key）は付けない: この frame はリクエスト 1 つで 1 点にする。
        FrameField {
            entity: Some("session".to_owned()),
            hidden: Some(true),
            ..field(
                "sessionId",
                "string",
                "dimension",
                both("セッションの id", "Session id"),
            )
        },
    ];
    for (key, name) in keys.iter().zip(label_names(keys)) {
        fields.push(FrameField {
            description: Some(both(
                &format!("セッションのラベル {key} の値"),
                &format!("Value of the session label {key}"),
            )),
            ..field(name, "string", "dimension", both(key, key))
        });
    }
    fields.extend([
        field("model", "string", "dimension", both("model", "Model")),
        FrameField {
            description: Some(both(
                "subagent の種類の名。本会話は main",
                "Subagent type; main for the main conversation",
            )),
            ..field("agent", "string", "dimension", both("エージェント", "Agent"))
        },
        FrameField {
            description: Some(both(
                "hit（cache を読めた）・miss（cache に書き直した）・after-compaction（圧縮の直後）",
                "hit (read from the cache), miss (written again), after-compaction (right after a compaction)",
            )),
            ..field("result", "string", "dimension", both("結果", "Result"))
        },
        FrameField {
            log: Some(true),
            floor: Some(GAP_FLOOR_MINUTES),
            description: Some(both(
                "前のリクエストからの間隔（log の軸の下の端は 0.01 分）",
                "Time since the previous request (log axis floor: 0.01 min)",
            )),
            ..measure("intervalMinutes", "number", both("間隔", "Gap"), Some("min"), json!("median"))
        },
        FrameField {
            description: Some(both(
                "同じ model の 1 つ前のリクエストが cache から読んだ token と書いた token（5 分・1 時間）の和",
                "Cache read plus cache write tokens (5-minute and 1-hour) of the previous request on the same model",
            )),
            ..measure(
                "contextTokens",
                "integer",
                both("文脈の token", "Context tokens"),
                Some("{token}"),
                json!("max"),
            )
        },
        FrameField {
            description: Some(both(
                "cache に書いた token（5 分と 1 時間の和）",
                "Tokens written to the cache (5-minute and 1-hour)",
            )),
            ..measure(
                "writeTokens",
                "integer",
                both("書いた token", "Cache write tokens"),
                Some("{token}"),
                json!("sum"),
            )
        },
        FrameField {
            currency: Some("USD".to_owned()),
            description: Some(both(
                "外れのリクエストで cache に書いた額（当たりは 0）",
                "Cost of the cache writes of the misses (0 for hits)",
            )),
            ..measure("missCost", "number", both("外れの額", "Miss cost"), None, json!("sum"))
        },
        measure(
            "requests",
            "integer",
            both("リクエスト", "Requests"),
            Some("{request}"),
            json!("sum"),
        ),
        measure(
            "misses",
            "integer",
            both("外れ", "Misses"),
            Some("{request}"),
            json!("sum"),
        ),
        FrameField {
            description: Some(both(
                "外れの割合（misses ÷ requests）。1 分以上空いたリクエストか外れのリクエストだけを数えた割合で、全てのリクエストの割合ではない",
                "Share of misses (misses / requests), counted only over requests after a gap of 1 minute or more and missed requests, not over all requests",
            )),
            ..measure(
                "missRatio",
                "number",
                both("外れの割合", "Miss ratio"),
                None,
                json!({ "ratio": ["misses", "requests"] }),
            )
        },
    ]);
    fields
}
