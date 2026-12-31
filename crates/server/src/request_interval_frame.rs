//! GetRequestIntervalFrame: リクエストの間隔と cache を、heptascope の受け渡しの形（`heptascope/1` の frame）で読む。値の形（時刻）と、from と to が
//! 在ることは定義（model/）が見てあるので、ここでは窓の長さを見て、行を列ごとの並びに直す。
//!
//! 行は時刻と通し番号の順。答えが [`FRAME_MAX`] を越える所でページを切り、続きの印を `next` に返す（7.4.0 から。AI-132。前は古い方の行を切った）。
//! 行を間引かないので、`truncated` はいつも false。ラベルの列は窓の全部の行のセッションの鍵で決め、どのページも同じ（印は [`crate::frame_next`]）。
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use castlist_sdk::error::{GetRequestIntervalFrameError, ValidationException};
use castlist_sdk::input::GetRequestIntervalFrameInput;
use castlist_sdk::model::{FrameField, FrameSource, FrameText, FrameValueNotes};
use castlist_sdk::output::GetRequestIntervalFrameOutput;
use serde_json::{Value, json};
use sqlx::FromRow;

use crate::db::{self, Db, REQUEST_INTERVAL_LABEL_KEYS, REQUEST_INTERVAL_WINDOW};
use crate::errors::Failure;
use crate::frame_next::{self, Cursor, Frame, Window};
use crate::i18n::text;
use crate::rows::document;
use crate::usage_frame::{Labels, labels};
use crate::{datetime, stored_time};

const OPERATION: &str = "GetRequestIntervalFrame";

/// 窓（`to - from`）の上限。
const MAX_WINDOW: time::Duration = time::Duration::days(31);

/// 1 ページの答えの大きさの上限（3.5 MiB）。越える所でページを切る。
pub const FRAME_MAX: usize = 3_670_016;

/// ラベルの列のほかの列の数（[`GapRow::cells`] の前と後）。
const COLUMNS: usize = 13;

/// `intervalMinutes`（log の軸）の下の端（分。0.6 秒）。
const GAP_FLOOR_MINUTES: f64 = 0.01;

/// 行の外（列の記述など）の大きさの見積もりに足す余り（見積もりと答えの字の違い。時刻の書き方など）。
const HEAD_SLACK: usize = 1024;

/// 1 度に読む行の数。ページが埋まるまで、この数ずつ読み足す（使用量の frame と同じ）。
const CHUNK: i64 = 2000;

/// frame の出どころの名。
const SOURCE: &str = "request-intervals";

fn invalid(message: impl Into<String>) -> GetRequestIntervalFrameError {
    ValidationException {
        message: message.into(),
        field_list: None,
    }
    .into()
}

/// 窓の 1 行（時刻と通し番号の順に読む）。
#[derive(FromRow)]
struct GapRow {
    seq: i64,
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
    /// 列の順の値（時刻・セッションの名と id・ラベルの列（セッションに無い鍵は null）・model から後）。
    fn cells(&self, labels: &Labels, keys: &[String]) -> Vec<Value> {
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
        let mut cells = Vec::with_capacity(COLUMNS + keys.len());
        cells.extend([
            json!(self.at),
            json!(self.session_name),
            json!(self.session_id),
        ]);
        cells.extend(label_cells(labels, &self.session_id, keys));
        cells.extend([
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
        ]);
        cells
    }
}

/// 答えの 1 行（値は列の順）。
struct Line {
    time: String,
    seq: i64,
    cells: Vec<Value>,
}

/// 1 ページの行と、窓に続きの行が在るか。
#[derive(Default)]
struct Page {
    lines: Vec<Line>,
    more: bool,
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
    let failed = |e| Failure::db(OPERATION, e);
    // 列を決める鍵とページの行は、1 つの読む transaction（同じ時点の DB）で読む。
    let mut tx = db.heavy().begin().await.map_err(failed)?;
    let keys = label_keys(&mut tx, &from, &to).await.map_err(failed)?;
    let window = Window {
        frame: Frame::RequestIntervals,
        from: &from,
        to: &to,
        fingerprint: frame_next::fingerprint(&keys),
        unbound: None,
    };
    let cursor = input
        .next
        .as_deref()
        .map(|next| window.read(next))
        .transpose()
        .map_err(invalid)?;
    let fields = fields(&keys);
    let head = head_bytes(&fields, &window.longest_token());
    let budget = FRAME_MAX
        .checked_sub(head)
        .ok_or_else(|| invalid(text("frame-too-wide")))?;
    let page = read(&mut tx, &from, &to, cursor, &keys, budget).await?;
    tx.commit().await.map_err(failed)?;
    let next = match page.lines.last() {
        Some(last) if page.more => Some(window.token(&last.time, &last.seq.to_string())),
        _ => None,
    };
    let data = |e: String| Failure::data(OPERATION, &e);
    Ok(GetRequestIntervalFrameOutput {
        protocol: "heptascope/1".to_owned(),
        source: FrameSource {
            name: SOURCE.to_owned(),
            title: Some(both("リクエストの間隔と cache", "Cache gaps")),
        },
        from: input.from,
        to: input.to,
        as_of: datetime(&as_of).map_err(data)?,
        values: columns(page.lines.into_iter().map(|l| l.cells), fields.len()),
        fields,
        next,
        truncated: false,
        truncated_by: None,
        hints: document(hints()),
    })
}

/// 窓に行の在るセッションのラベルの鍵（重なりを除いて鍵の順）。
async fn label_keys(
    tx: &mut sqlx::SqliteConnection,
    from: &str,
    to: &str,
) -> Result<Vec<String>, sqlx::Error> {
    let found: Vec<(String,)> = sqlx::query_as(REQUEST_INTERVAL_LABEL_KEYS)
        .bind(from)
        .bind(to)
        .fetch_all(tx)
        .await?;
    let keys: BTreeSet<String> = found.into_iter().map(|(key,)| key).collect();
    Ok(keys.into_iter().collect())
}

/// 窓の行を、続きの位置から、値の字が `budget` に収まる所まで読む（行があれば、少なくとも 1 行は出す。1 行も入らなければ断る）。
/// 行は [`CHUNK`] ずつ読み足す。
async fn read(
    tx: &mut sqlx::SqliteConnection,
    from: &str,
    to: &str,
    cursor: Option<Cursor>,
    keys: &[String],
    budget: usize,
) -> Result<Page, GetRequestIntervalFrameError> {
    let failed = |e| Failure::db(OPERATION, e);
    let (mut after, mut seq) = match cursor {
        // 印の結びは、読む時に正の整数と確かめてある。
        Some(c) => (c.time, c.tie.parse::<i64>().unwrap_or(0)),
        None => (String::new(), 0),
    };
    let mut page = Page::default();
    let mut used = 0;
    loop {
        // 続きは、前の行の時刻から引く（窓の頭からは読み直さない）。
        let start = if after.as_str() > from {
            after.as_str()
        } else {
            from
        };
        let rows: Vec<GapRow> = sqlx::query_as(REQUEST_INTERVAL_WINDOW)
            .bind(start)
            .bind(to)
            .bind(&after)
            .bind(seq)
            .bind(CHUNK)
            .fetch_all(&mut *tx)
            .await
            .map_err(failed)?;
        let last_chunk = i64::try_from(rows.len()).is_ok_and(|n| n < CHUNK);
        let labels = labels(&mut *tx, rows.iter().map(|r| r.session_id.as_str()))
            .await
            .map_err(failed)?;
        for row in rows {
            let cells = row.cells(&labels, keys);
            // 値の字と、値ごとの区切り。
            used += cells.iter().map(json_len).sum::<usize>() + cells.len();
            if used > budget {
                if page.lines.is_empty() {
                    return Err(invalid(text("frame-too-wide")));
                }
                page.more = true;
                break;
            }
            page.lines.push(Line {
                time: row.at,
                seq: row.seq,
                cells,
            });
        }
        let Some(last) = page.lines.last() else { break };
        if page.more || last_chunk {
            break;
        }
        after.clone_from(&last.time);
        seq = last.seq;
    }
    Ok(page)
}

/// 1 行のラベルの列の値（鍵の順。セッションに無い鍵は null）。
pub(crate) fn label_cells<'a>(
    labels: &'a Labels,
    session: &str,
    keys: &'a [String],
) -> impl Iterator<Item = Value> + 'a {
    let own = labels.get(session);
    keys.iter().map(move |key| {
        own.and_then(|o| o.get(key))
            .map_or(Value::Null, |v| json!(v))
    })
}

/// 行の無い答えの大きさの見積もり（列の記述と、空の列の並びと、いちばん長い形の `next`。余りを足す）。
fn head_bytes(fields: &[FrameField], next: &str) -> usize {
    let fields: Vec<Value> = fields.iter().map(field_json).collect();
    let head = json!({
        "protocol": "heptascope/1",
        "source": { "name": SOURCE, "title": { "ja": "リクエストの間隔と cache", "en": "Cache gaps" } },
        "from": "0000-00-00T00:00:00.000000000Z",
        "to": "0000-00-00T00:00:00.000000000Z",
        "asOf": "0000-00-00T00:00:00.000000000Z",
        "values": vec![Value::Array(Vec::new()); fields.len()],
        "fields": fields,
        "next": next,
        "truncated": false,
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

/// 列ごとの値の並び（行の値は列の順）。
pub(crate) fn columns(
    lines: impl Iterator<Item = Vec<Value>>,
    width: usize,
) -> Vec<Vec<Option<aws_smithy_types::Document>>> {
    let mut columns: Vec<Vec<Option<aws_smithy_types::Document>>> = vec![Vec::new(); width];
    for cells in lines {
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
