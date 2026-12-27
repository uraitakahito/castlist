//! GetUsageFrame: 使用量・出来事・仕事の表を、heptascope の受け渡しの形（`heptascope/1` の frame）で読む。
//!
//! 列・ラベル・手がかりは、hexascope（今の heptascope）が組み込みで持っていた翻訳（hexascope の `crates/core/src/bridge.rs`）と同じ。
//! heptascope はデータを持たず、表の中身と見せ方は、持ち主の castlist が決める。
//!
//! - 表は引数 `table`（`usage`・`events`・`work`。無ければ `usage`）で選ぶ。表の一覧は、手がかりの `tables` に出す。
//! - 窓は `from <= 時刻 < to`（使用量は終わりの時刻、出来事は受けた時刻、仕事は起きた時刻）で、366 日まで。
//! - 行は時刻と通し番号の順。答えが [`FRAME_MAX`]（3.5 MiB）を越える所でページを切り、続きの印を `next` に返す。
//!   読み手は `next` を、同じ窓と表の問いにそのまま渡す。行を間引かないので、`truncated` はいつも false。

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use castlist_sdk::error::{GetUsageFrameError, ValidationException};
use castlist_sdk::input::GetUsageFrameInput;
use castlist_sdk::model::{FrameField, FrameSource, FrameValueNotes};
use castlist_sdk::output::GetUsageFrameOutput;
use serde_json::{Value, json};
use sqlx::FromRow;

use crate::db::{
    self, Db, USAGE_FRAME_EVENTS, USAGE_FRAME_NAMED_AGENTS, USAGE_FRAME_USAGE, USAGE_FRAME_WORK,
};
use crate::errors::Failure;
use crate::frame_settings::FrameSettings;
use crate::i18n::text;
use crate::request_interval_frame::{FRAME_MAX, both, field, field_json, json_len};
use crate::rows::document;
use crate::search::SESSION_LABELS;
use crate::value_notes::ValueNotes;
use crate::{datetime, stored_time, token};

const OPERATION: &str = "GetUsageFrame";
/// 窓の長さの上限（heptascope の 1 つの問いの上限と同じ 366 日）。
const MAX_WINDOW: time::Duration = time::Duration::days(366);
/// 列の記述と手がかりの見積もりに足す余り（`next` の字と、見積もりに入れない欄の分）。
const HEAD_SLACK: usize = 1024;
/// 時刻を束ねる幅（10 分）。
const BUCKET: &str = "PT10M";
/// ラベルの無い値の字。
pub(crate) const NO_NAME: &str = "（無し）";
/// agent の無い行（主のやりとり）の字。
const MAIN_AGENT: &str = "main";
/// 値の解説の数の上限（heptascope/1 の `valueNotes.items` の `maxProperties`）。
const NOTES_ITEMS_MAX: usize = 500;
/// 1 度に読む行の数。ページが埋まるまで、この数ずつ読み足す（ページに入らない行を、まとめて読んでから捨てない）。
const CHUNK: i64 = 2000;
/// DB の時刻の字の長さ（`2026-11-24T10:03:00.000Z`）。
const STAMP_LEN: usize = 24;

fn invalid(message: impl Into<String>) -> GetUsageFrameError {
    ValidationException {
        message: message.into(),
        field_list: None,
    }
    .into()
}

/// 表。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Table {
    Usage,
    Events,
    Work,
}

impl Table {
    /// 手がかりの `tables` に出す順（初めが、`table` を書かない時の表）。
    const ALL: [Table; 3] = [Table::Usage, Table::Events, Table::Work];

    fn parse(name: Option<&str>) -> Option<Table> {
        match name {
            None => Some(Table::Usage),
            Some(name) => Table::ALL.into_iter().find(|t| t.name() == name),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Table::Usage => "usage",
            Table::Events => "events",
            Table::Work => "work",
        }
    }

    fn label(self) -> Value {
        match self {
            Table::Usage => json!({ "ja": "使用量", "en": "Usage" }),
            Table::Events => json!({ "ja": "出来事", "en": "Events" }),
            Table::Work => json!({ "ja": "仕事", "en": "Work" }),
        }
    }

    /// ページの印の頭の字（ほかの表・ほかの検索の印と分ける）。
    fn token_kind(self) -> &'static str {
        match self {
            Table::Usage => "frame-usage",
            Table::Events => "frame-events",
            Table::Work => "frame-work",
        }
    }

    /// 手がかり `appendOnly`（足すだけの表。読む側が直近の窓だけを読み足してよい。t-yuxs・HEPTASCOPE-15）を書く表か。
    /// 出来事と仕事だけ: 行は trigger で替わらず消えず、窓の時刻（受けた時刻・起きた時刻）の行は遅れて足されず、列の記述は窓で替わらない。
    /// 使用量は書かない: agent の列の値の解説を窓の内の agent から組むので列の記述が窓で替わり、`toAt` は送り手の時計で遅れて届く行がある。
    /// （仕事の `occurredAt` も送り手の時計で、前の時刻を受ける。遅れたまとめ送りが来れば、読む側は 6 時間ごとの全部の読みで拾う。）
    fn append_only(self) -> bool {
        matches!(self, Table::Events | Table::Work)
    }

    fn fields(self) -> Vec<FrameField> {
        match self {
            Table::Usage => usage_fields(),
            Table::Events => event_fields(),
            Table::Work => work_fields(),
        }
    }
}

/// ページの続きの位置（前のページの最後の行の時刻と通し番号）。
struct Cursor {
    time: String,
    seq: i64,
}

impl Cursor {
    fn read(table: Table, token: &str) -> Result<Cursor, String> {
        let broken = || text("usage-frame-next-broken");
        let parts = token::decode(token).ok_or_else(broken)?;
        if parts[0] != table.token_kind() {
            return Err(text("usage-frame-next-other"));
        }
        let [_, time, seq] = &parts[..] else {
            return Err(broken());
        };
        let seq = seq.parse::<i64>().map_err(|_| broken())?;
        if time.len() != STAMP_LEN {
            return Err(broken());
        }
        Ok(Cursor {
            time: time.clone(),
            seq,
        })
    }

    fn token(table: Table, line: &Line) -> String {
        token::encode(&[table.token_kind(), &line.time, &line.seq.to_string()])
    }
}

/// 1 ページの行と、窓に続きの行が在るか。
#[derive(Default)]
struct Page {
    lines: Vec<Line>,
    more: bool,
}

/// 答えの 1 行（値は列の順）。
struct Line {
    time: String,
    seq: i64,
    cells: Vec<Value>,
}

pub async fn get_usage_frame(
    db: Arc<Db>,
    settings: Arc<FrameSettings>,
    notes: ValueNotes,
    input: GetUsageFrameInput,
) -> Result<GetUsageFrameOutput, GetUsageFrameError> {
    let table = Table::parse(input.table.as_deref())
        .ok_or_else(|| invalid(text("usage-frame-table-unknown")))?;
    if input.to.as_nanos() - input.from.as_nanos() > MAX_WINDOW.whole_nanoseconds() {
        return Err(invalid(text("usage-frame-span-too-long")));
    }
    let from = stored_time("from", &input.from).map_err(invalid)?;
    let to = stored_time("to", &input.to).map_err(invalid)?;
    let cursor = input
        .next
        .as_deref()
        .map(|next| Cursor::read(table, next))
        .transpose()
        .map_err(invalid)?;

    let as_of = db::now();
    let mut fields = table.fields();
    settings.mark(&mut fields);
    if table == Table::Usage
        && let Some(agent) = fields.iter_mut().find(|f| f.name == "agent")
    {
        agent.value_notes = match notes.get() {
            Some(file) if from < to => {
                let named: Vec<String> = sqlx::query_scalar(USAGE_FRAME_NAMED_AGENTS)
                    .bind(&from)
                    .bind(&to)
                    .fetch_all(db.heavy())
                    .await
                    .map_err(|e| Failure::db(OPERATION, e))?;
                Some(with_kind_notes(file, named))
            }
            other => other,
        };
    }
    let hints = hints(table);
    let page = if from < to {
        let budget = FRAME_MAX.saturating_sub(head_bytes(table, &fields, &hints));
        read(&db, table, &from, &to, cursor, budget).await?
    } else {
        Page::default()
    };
    let next = match page.lines.last() {
        Some(last) if page.more => Some(Cursor::token(table, last)),
        _ => None,
    };

    let data = |e: String| Failure::data(OPERATION, &e);
    Ok(GetUsageFrameOutput {
        protocol: "heptascope/1".to_owned(),
        source: source(),
        table: table.name().to_owned(),
        from: input.from,
        to: input.to,
        as_of: datetime(&as_of).map_err(data)?,
        values: columns(page.lines, fields.len()),
        fields,
        next,
        truncated: false,
        hints: document(hints),
    })
}

fn source() -> FrameSource {
    FrameSource {
        name: "castlist".to_owned(),
        title: Some(both("AI の記録", "AI records")),
    }
}

/// 行の無い答えの大きさ（列の記述と手がかり。時刻は、答えのいちばん長い形で測る）。
fn head_bytes(table: Table, fields: &[FrameField], hints: &Value) -> usize {
    let stamp = "0000-00-00T00:00:00.000000000Z";
    let head = json!({
        "protocol": "heptascope/1",
        "source": { "name": "castlist", "title": { "ja": "AI の記録", "en": "AI records" } },
        "table": table.name(),
        "from": stamp,
        "to": stamp,
        "asOf": stamp,
        "fields": fields.iter().map(field_json).collect::<Vec<_>>(),
        "values": vec![json!([]); fields.len()],
        "next": "",
        "truncated": false,
        "hints": hints,
    });
    json_len(&head) + HEAD_SLACK
}

/// 列ごとの値の並び。
fn columns(lines: Vec<Line>, width: usize) -> Vec<Vec<Option<aws_smithy_types::Document>>> {
    let mut columns: Vec<Vec<Option<aws_smithy_types::Document>>> =
        vec![Vec::with_capacity(lines.len()); width];
    for line in lines {
        for (column, cell) in columns.iter_mut().zip(line.cells) {
            column.push(Some(document(cell)));
        }
    }
    columns
}

/// セッションごとのラベル（鍵 → 値）。
type Labels = BTreeMap<String, BTreeMap<String, String>>;

/// セッションのラベルの値（無ければ（無し））。
fn label(labels: &Labels, session: &str, keys: &[&str]) -> Value {
    let found = labels.get(session);
    keys.iter()
        .find_map(|key| found.and_then(|l| l.get(*key)))
        .map_or(NO_NAME, String::as_str)
        .into()
}

#[derive(FromRow)]
struct UsageRow {
    seq: i64,
    to_at: String,
    session_id: String,
    session_name: String,
    model: String,
    agent: Option<String>,
    cli: Option<String>,
    effort: Option<String>,
    api_request_count: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_write_5m_tokens: i64,
    cache_write_1h_tokens: i64,
    cost_micro_usd: i64,
    input_cost_micro_usd: i64,
    output_cost_micro_usd: i64,
    cache_read_cost_micro_usd: i64,
    cache_write_5m_cost_micro_usd: i64,
    cache_write_1h_cost_micro_usd: i64,
    peak_total_input_tokens: i64,
}

/// 値の解説に、`<種類>:<名>` の形の agent type（roster が助手の名を添えた物。例 `general-purpose:code-review`）の解説を足す。
/// 解説の file に無い値は、`:` の前の種類の解説を写す（file に値そのものの解説があれば、それを使う）。
/// 足すのは名の順に、[`NOTES_ITEMS_MAX`] まで。`named` は窓の内の値なので、同じ窓のどのページでも同じ解説になる。
fn with_kind_notes(mut notes: FrameValueNotes, mut named: Vec<String>) -> FrameValueNotes {
    named.sort();
    for value in named {
        if notes.items.len() >= NOTES_ITEMS_MAX {
            break;
        }
        if notes.items.contains_key(&value) {
            continue;
        }
        let Some((kind, _)) = value.split_once(':') else {
            continue;
        };
        if let Some(note) = notes.items.get(kind).cloned() {
            notes.items.insert(value, note);
        }
    }
    notes
}

/// micro USD を USD にする。
fn usd(micro: i64) -> Value {
    // 額は 2^53 micro USD（90 億 USD）より小さいので、f64 で欠けない。
    #[allow(clippy::cast_precision_loss)]
    let value = micro as f64 / 1_000_000.0;
    json!(value)
}

impl UsageRow {
    /// 和（cache-write のトークンと額・total input tokens）が i64 を越える行は、直せない行とする（ListUsage と同じ扱い）。
    fn line(self, labels: &Labels) -> Result<Line, String> {
        let sum = |parts: &[i64]| {
            parts
                .iter()
                .try_fold(0_i64, |sum, part| sum.checked_add(*part))
                .ok_or_else(|| format!("a sum of usage row {} overflows", self.seq))
        };
        let write_tokens = sum(&[self.cache_write_5m_tokens, self.cache_write_1h_tokens])?;
        let write_cost = sum(&[
            self.cache_write_5m_cost_micro_usd,
            self.cache_write_1h_cost_micro_usd,
        ])?;
        let total_input_tokens = sum(&[self.input_tokens, self.cache_read_tokens, write_tokens])?;
        let cells = vec![
            json!(self.to_at),
            json!(self.model),
            label(labels, &self.session_id, &["tpm.role"]),
            label(labels, &self.session_id, &["tpm.subject", "tpm.key"]),
            label(labels, &self.session_id, &["tpm.compact-window"]),
            json!(self.session_name),
            json!(self.session_id),
            json!(self.agent.as_deref().unwrap_or(MAIN_AGENT)),
            json!(self.cli.as_deref().unwrap_or(NO_NAME)),
            json!(self.effort.as_deref().unwrap_or(NO_NAME)),
            usd(self.cost_micro_usd),
            // 比の列は、束ねる時に分子と分母から出す。行は値を持たない。
            Value::Null,
            usd(self.cache_read_cost_micro_usd),
            usd(write_cost),
            usd(self.output_cost_micro_usd),
            usd(self.input_cost_micro_usd),
            json!(self.input_tokens),
            json!(self.output_tokens),
            json!(self.cache_read_tokens),
            json!(write_tokens),
            json!(self.api_request_count),
            json!(self.peak_total_input_tokens),
            json!(total_input_tokens),
            Value::Null,
        ];
        Ok(Line {
            time: self.to_at,
            seq: self.seq,
            cells,
        })
    }
}

#[derive(FromRow)]
struct EventRow {
    seq: i64,
    received_at: String,
    session_id: String,
    session_name: String,
    r#type: String,
}

impl EventRow {
    fn line(self) -> Line {
        let cells = vec![
            json!(self.received_at),
            json!(self.session_name),
            json!(self.session_id),
            json!(self.r#type),
            json!(1),
        ];
        Line {
            time: self.received_at,
            seq: self.seq,
            cells,
        }
    }
}

#[derive(FromRow)]
struct WorkRow {
    seq: i64,
    occurred_at: String,
    session_id: String,
    session_name: String,
    key: String,
    kind: String,
    verdict: Option<String>,
    round: Option<i64>,
    target_kind: Option<String>,
}

impl WorkRow {
    fn line(self, labels: &Labels) -> Line {
        let review = self.kind == "review";
        let one = |hit: bool| json!(i64::from(hit));
        let verdict = |word: &str| review && self.verdict.as_deref() == Some(word);
        let cells = vec![
            json!(self.occurred_at),
            json!(self.session_name),
            json!(self.session_id),
            label(labels, &self.session_id, &["tpm.compact-window"]),
            json!(self.key),
            json!(self.kind),
            json!(self.verdict),
            json!(self.target_kind),
            json!(1),
            one(review),
            one(verdict("reject")),
            one(verdict("concerns")),
            one(self.kind == "done"),
            one(self.kind == "merged"),
            one(self.kind == "incident"),
            json!(if review { self.round.unwrap_or(0) } else { 0 }),
            Value::Null,
            Value::Null,
        ];
        Line {
            time: self.occurred_at,
            seq: self.seq,
            cells,
        }
    }
}

/// 窓の行を、続きの位置から、値の字が `budget` に収まる所まで読み、列の順の値にする（行があれば、少なくとも 1 行は出す）。
/// 行は [`CHUNK`] ずつ、1 つの読みの取引（同じ時点の DB）の中で読み足す。
async fn read(
    db: &Db,
    table: Table,
    from: &str,
    to: &str,
    cursor: Option<Cursor>,
    budget: usize,
) -> Result<Page, Failure> {
    let failed = |e| Failure::db(OPERATION, e);
    let broken = |e: String| Failure::data(OPERATION, &e);
    let (mut after, mut seq) = cursor.map_or((String::new(), 0), |c| (c.time, c.seq));
    let mut tx = db.heavy().begin().await.map_err(failed)?;
    let mut page = Page::default();
    let mut used = 0;
    loop {
        // 続きは、前の行の時刻から引く（窓の頭からは読み直さない）。
        let start = if after.as_str() > from {
            after.as_str()
        } else {
            from
        };
        macro_rules! chunk {
            ($sql:expr) => {
                sqlx::query_as($sql)
                    .bind(start)
                    .bind(to)
                    .bind(&after)
                    .bind(seq)
                    .bind(CHUNK)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(failed)?
            };
        }
        let lines: Vec<Line> = match table {
            Table::Usage => {
                let rows: Vec<UsageRow> = chunk!(USAGE_FRAME_USAGE);
                let labels = labels(&mut tx, rows.iter().map(|r| r.session_id.as_str()))
                    .await
                    .map_err(failed)?;
                rows.into_iter()
                    .map(|r| r.line(&labels))
                    .collect::<Result<_, _>>()
                    .map_err(broken)?
            }
            Table::Events => {
                let rows: Vec<EventRow> = chunk!(USAGE_FRAME_EVENTS);
                rows.into_iter().map(EventRow::line).collect()
            }
            Table::Work => {
                let rows: Vec<WorkRow> = chunk!(USAGE_FRAME_WORK);
                let labels = labels(&mut tx, rows.iter().map(|r| r.session_id.as_str()))
                    .await
                    .map_err(failed)?;
                rows.into_iter().map(|r| r.line(&labels)).collect()
            }
        };
        let last_chunk = i64::try_from(lines.len()).is_ok_and(|n| n < CHUNK);
        for line in lines {
            // 値の字と、値ごとの区切り。
            used += line.cells.iter().map(json_len).sum::<usize>() + line.cells.len();
            if used > budget && !page.lines.is_empty() {
                page.more = true;
                break;
            }
            page.lines.push(line);
        }
        let Some(last) = page.lines.last() else { break };
        if page.more || last_chunk {
            break;
        }
        after.clone_from(&last.time);
        seq = last.seq;
    }
    tx.commit().await.map_err(failed)?;
    Ok(page)
}

/// ページのセッションのラベル。
async fn labels<'a>(
    tx: &mut sqlx::SqliteConnection,
    sessions: impl Iterator<Item = &'a str>,
) -> Result<Labels, sqlx::Error> {
    let ids: Vec<&str> = sessions.collect::<HashSet<_>>().into_iter().collect();
    let rows: Vec<(String, String, String)> = sqlx::query_as(SESSION_LABELS)
        .bind(Value::from(ids).to_string())
        .fetch_all(tx)
        .await?;
    let mut labels = Labels::new();
    for (session, key, value) in rows {
        labels.entry(session).or_default().insert(key, value);
    }
    Ok(labels)
}

/// 列の記述を組む（[`field`] に、要る欄だけを足す）。画面に出す名 `label`（日本語・英語）は、どの列にも要る
/// （読む側は、castlist の列の名を知らなくてよい）。
struct Column(FrameField);

impl Column {
    fn new(name: &str, kind: &str, role: &str, label: (&str, &str)) -> Column {
        Column(field(name, kind, role, both(label.0, label.1)))
    }
    fn dimension(name: &str, label: (&str, &str)) -> Column {
        Column::new(name, "string", "dimension", label)
    }
    /// 数えた数（integer の measure）。
    fn count(name: &str, unit: &str, label: (&str, &str)) -> Column {
        Column::new(name, "integer", "measure", label).unit(unit)
    }
    /// 額（USD）。
    fn usd(name: &str, label: (&str, &str), floor: f64, min: u8, max: u8) -> Column {
        let mut column = Column::new(name, "number", "measure", label);
        column.0.currency = Some("USD".to_owned());
        column.0.floor = Some(floor);
        column.decimals(json!({ "min": min, "max": max }))
    }
    fn describe(mut self, ja: &str, en: &str) -> Column {
        self.0.description = Some(both(ja, en));
        self
    }
    fn unit(mut self, unit: &str) -> Column {
        self.0.unit = Some(unit.to_owned());
        self
    }
    fn key(mut self) -> Column {
        self.0.key = Some(true);
        self
    }
    fn log(mut self) -> Column {
        self.0.log = Some(true);
        self
    }
    fn decimals(mut self, decimals: Value) -> Column {
        self.0.decimals = Some(document(decimals));
        self
    }
    fn aggregate(mut self, aggregate: Value) -> Column {
        self.0.aggregate = Some(document(aggregate));
        self
    }
    /// 分子 ÷ 分母（束ねた後に、足した分子と分母から出す）。
    fn ratio(self, numerator: &str, denominator: &str) -> Column {
        self.aggregate(json!({ "ratio": [numerator, denominator] }))
    }
}

fn time_field() -> FrameField {
    let mut column = Column::new("time", "datetime", "time", ("時刻", "Time"));
    column.0.bucket = Some(BUCKET.to_owned());
    column.0
}

fn session_field() -> FrameField {
    Column::dimension("session", ("セッション", "Session")).0
}

fn key_field() -> FrameField {
    Column::dimension("key", ("課題", "Task")).0
}

/// セッションの id（結ぶ鍵。画面には名の列 `session` を出すので、隠す）。
fn session_id_field() -> FrameField {
    let mut column = Column::dimension("sessionId", ("セッションの id", "Session id")).key();
    column.0.entity = Some("session".to_owned());
    column.0.hidden = Some(true);
    column.0
}

fn compact_window_field() -> FrameField {
    Column::dimension("compactWindow", ("圧縮の窓", "Compact window"))
        .describe(
            "セッションのラベル tpm.compact-window の字（文脈を圧縮する窓の設定）。ラベルの無いセッションは（無し）",
            "The session's label tpm.compact-window (the window setting for context compaction). （無し） when the session has no such label",
        )
        .0
}

fn usage_fields() -> Vec<FrameField> {
    let tokens = |name: &str, ja: &str, en: &str| Column::count(name, "{token}", (ja, en));
    vec![
        time_field(),
        Column::dimension("model", ("モデル", "Model")).key().0,
        Column::dimension("role", ("役割", "Role")).0,
        key_field(),
        compact_window_field(),
        session_field(),
        session_id_field(),
        Column::dimension("agent", ("agent type", "Agent type")).key().0,
        Column::dimension("cli", ("CLI", "CLI"))
            .key()
            .describe(
                "セッションを動かした CLI（claude は Claude Code、codex は Codex CLI）。登録で送られなかったセッションは、鍵の付随する id の種類から引く。分からなければ（無し）",
                "The CLI that ran the session (claude is Claude Code, codex is Codex CLI). For sessions registered without it, taken from the kind of the key's attached id. （無し） when unknown",
            )
            .0,
        Column::dimension("effort", ("effort", "Effort"))
            .key()
            .describe(
                "その区間の API リクエストの effort。castlist 6.1.0 より前に受けた行と、effort を送らない送り手の行は（無し）",
                "The effort of the API requests in the interval. （無し） for rows received before castlist 6.1.0 and from senders that do not send it",
            )
            .0,
        Column::usd("cost", ("金額 (USD)", "Cost (USD)"), 0.001, 2, 4).log().0,
        Column::usd("costPerResponse", ("1 リクエストあたりの金額 (USD)", "Cost/request (USD)"), 0.0001, 3, 4)
            .log()
            .describe("金額 ÷ リクエスト数", "Cost ÷ requests")
            .ratio("cost", "apiRequestCount")
            .0,
        Column::usd("cacheReadCost", ("cache 読みの金額 (USD)", "Cache read cost (USD)"), 0.000_001, 2, 6).log().0,
        Column::usd("cacheWriteCost", ("cache 書きの金額 (USD)", "Cache write cost (USD)"), 0.000_001, 2, 6).log().0,
        Column::usd("outputCost", ("出力の金額 (USD)", "Output cost (USD)"), 0.000_001, 2, 6).log().0,
        Column::usd("inputCost", ("入力の金額 (USD)", "Input cost (USD)"), 0.000_001, 2, 6).log().0,
        tokens("inputTokens", "入力トークン", "Input tokens").log().0,
        tokens("outputTokens", "出力トークン", "Output tokens").log().0,
        tokens("cacheReadTokens", "cache 読みトークン", "Cache read tokens").log().0,
        tokens("cacheWriteTokens", "cache 書きトークン", "Cache write tokens").log().0,
        Column::count("apiRequestCount", "{request}", ("リクエスト数", "Requests"))
            .log()
            .describe(
                "API リクエストの数（model に送った頼みの数。人のプロンプトの数ではない）",
                "Number of API requests sent to the model (not the number of prompts)",
            )
            .0,
        tokens("peakTotalInputTokens", "最大の total input tokens", "Max total input tokens")
            .aggregate(json!("max"))
            .describe(
                "点の中で最も大きい、1 つの API リクエストの total input tokens（input-tokens ＋ cache-read ＋ cache-write。そのリクエストで送った量）。足した値ではなく、金額に沿うとは限らない（金額はリクエスト数にも依る）",
                "The largest total input tokens of a single API request in the point (input + cache read + cache write: what that request sent). Not a sum, and not necessarily in line with the cost (the cost also depends on the number of requests)",
            )
            .0,
        tokens("totalInputTokens", "total input tokens の和", "Sum of total input tokens")
            .log()
            .describe(
                "点の中の API リクエストの total input tokens（input-tokens ＋ cache-read ＋ cache-write）の和。値は castlist が出す（castlist 2.4.0 から。前の castlist では空）",
                "Sum of total input tokens (input + cache read + cache write) over the API requests in the point. Computed by castlist (castlist 2.4.0 and later; empty before)",
            )
            .0,
        tokens("totalInputTokensPerRequest", "1 リクエストあたりの total input tokens", "Total input tokens per request")
            .describe(
                "total input tokens の和 ÷ リクエスト数（1 つの API リクエストで送った量の平均）",
                "Sum of total input tokens ÷ requests (the average a single API request sent)",
            )
            .ratio("totalInputTokens", "apiRequestCount")
            .0,
    ]
}

fn event_fields() -> Vec<FrameField> {
    vec![
        time_field(),
        session_field(),
        session_id_field(),
        Column::dimension("type", ("出来事の種類", "Event type"))
            .key()
            .describe(
                "castlist が受けたセッションの出来事の種類（entered・compacted・cleared・exited・closed など）",
                "Kind of session event castlist received (entered, compacted, cleared, exited, closed, ...)",
            )
            .0,
        Column::count("events", "{event}", ("出来事の数", "Events")).0,
    ]
}

fn work_fields() -> Vec<FrameField> {
    let count = |name: &str, unit: &str, label: (&str, &str), text: (&str, &str)| {
        Column::count(name, unit, label).describe(text.0, text.1).0
    };
    vec![
        time_field(),
        session_field(),
        session_id_field(),
        compact_window_field(),
        key_field(),
        Column::dimension("kind", ("仕事の種類", "Work kind"))
            .key()
            .describe(
                "castlist が受けた仕事の出来事の種類（review・done・merged・incident）",
                "Kind of work event castlist received (review, done, merged, incident)",
            )
            .0,
        Column::dimension("verdict", ("レビューの答え", "Verdict"))
            .describe(
                "レビューの答え（approve・concerns・reject・not-assessed）。レビューでない行は値が無い",
                "Review verdict (approve, concerns, reject, not-assessed). Empty for rows that are not reviews",
            )
            .0,
        Column::dimension("targetKind", ("先の種類", "Target kind"))
            .describe(
                "レビューや merge の先の種類（page・pr）。送られた時だけ",
                "Kind of the reviewed or merged target (page, pr). Only when sent",
            )
            .0,
        count(
            "work",
            "{event}",
            ("仕事の数", "Work"),
            (
                "仕事の出来事の数（どの種類も 1 つ）",
                "Number of work events (any kind)",
            ),
        ),
        count(
            "reviews",
            "{review}",
            ("レビューの数", "Reviews"),
            ("種類が review の行の数", "Number of rows of kind review"),
        ),
        count(
            "rejects",
            "{review}",
            ("差し戻しの数", "Rejects"),
            (
                "答えが reject のレビューの数",
                "Number of reviews with verdict reject",
            ),
        ),
        count(
            "concerns",
            "{review}",
            ("懸念の数", "Concerns"),
            (
                "答えが concerns のレビューの数",
                "Number of reviews with verdict concerns",
            ),
        ),
        count(
            "dones",
            "{event}",
            ("終えた数", "Done"),
            ("種類が done の行の数", "Number of rows of kind done"),
        ),
        count(
            "merges",
            "{event}",
            ("merge の数", "Merges"),
            ("種類が merged の行の数", "Number of rows of kind merged"),
        ),
        count(
            "incidents",
            "{incident}",
            ("件の数", "Incidents"),
            (
                "種類が incident の行の数（台帳の件）",
                "Number of rows of kind incident (ledger incidents)",
            ),
        ),
        count(
            "rounds",
            "{round}",
            ("レビューの回の和", "Review rounds"),
            (
                "レビューの行の round（何回目のレビューか）の和。round の無いレビューは 0",
                "Sum of round (which review round) over review rows. 0 for reviews without round",
            ),
        ),
        Column::new("rejectRate", "number", "measure", ("差し戻しの率", "Reject rate"))
            .decimals(json!(2))
            .describe(
                "差し戻しの数 ÷ レビューの数（レビューが 0 なら無い）",
                "Rejects ÷ reviews (empty when there are no reviews)",
            )
            .ratio("rejects", "reviews")
            .0,
        Column::new("roundsPerReview", "number", "measure", ("レビュー 1 つあたりの回", "Rounds per review"))
            .unit("{round}")
            .decimals(json!(2))
            .describe(
                "レビューの回の和 ÷ レビューの数（レビューが 0 なら無い）",
                "Review rounds ÷ reviews (empty when there are no reviews)",
            )
            .ratio("rounds", "reviews")
            .0,
    ]
}

/// 使用量と、もう 1 つの表を、セッションで結ぶ見え方。
fn join(other: Table) -> Value {
    let (id, ja, en) = match other {
        Table::Work => (
            "usage-work",
            "セッションごとの使用量と仕事",
            "Usage and work by session",
        ),
        _ => (
            "usage-events",
            "セッションごとの使用量と出来事の数",
            "Usage and event count by session",
        ),
    };
    json!({
        "id": id,
        "label": { "ja": ja, "en": en },
        "tables": [
            { "source": "castlist", "table": "usage" },
            { "source": "castlist", "table": other.name() },
        ],
        "on": "session",
        // 使用量のあるセッションはみな出す（相手の表に行が無くても）。
        "require": { "left": 0 },
    })
}

/// 3 つの表の列の記述（設定の列の id を確かめるのに使う）。
pub(crate) fn tables() -> [Vec<FrameField>; 3] {
    Table::ALL.map(Table::fields)
}

/// 見せ方の手がかり（表の一覧・図・初めの軸・主な数・結ぶ見え方）。
fn hints(table: Table) -> Value {
    let (scatter, space, primary, joined) = match table {
        Table::Usage => (
            json!({ "x": "time", "y": "cost", "color": "model", "size": "outputTokens" }),
            json!({ "x": "model", "y": "role", "z": "outputTokens", "color": "cost",
                    "size": "apiRequestCount" }),
            "cost",
            vec![join(Table::Events), join(Table::Work)],
        ),
        Table::Events => (
            json!({ "x": "time", "y": "session", "color": "type", "size": "events" }),
            json!({ "x": "type", "y": "session", "z": "events", "color": "type", "size": "events" }),
            "events",
            vec![join(Table::Events)],
        ),
        Table::Work => (
            json!({ "x": "time", "y": "session", "color": "kind", "size": "work" }),
            json!({ "x": "kind", "y": "session", "z": "work", "color": "verdict", "size": "work" }),
            "work",
            vec![join(Table::Work)],
        ),
    };
    let tables: Vec<Value> = Table::ALL
        .into_iter()
        .map(|t| json!({ "name": t.name(), "label": t.label() }))
        .collect();
    let mut hints = json!({
        "tables": tables,
        "views": ["scatter", "space"],
        "defaults": { "scatter": scatter, "space": space },
        "primary": primary,
        "joined": joined,
    });
    if table.append_only() {
        hints["appendOnly"] = json!(true);
    }
    hints
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> UsageRow {
        UsageRow {
            seq: 7,
            to_at: "2026-11-24T10:03:00.000Z".to_owned(),
            session_id: "s".to_owned(),
            session_name: "n".to_owned(),
            model: "m".to_owned(),
            agent: None,
            cli: None,
            effort: None,
            api_request_count: 1,
            input_tokens: 1,
            output_tokens: 1,
            cache_read_tokens: 1,
            cache_write_5m_tokens: 1,
            cache_write_1h_tokens: 1,
            cost_micro_usd: 1,
            input_cost_micro_usd: 1,
            output_cost_micro_usd: 1,
            cache_read_cost_micro_usd: 1,
            cache_write_5m_cost_micro_usd: 1,
            cache_write_1h_cost_micro_usd: 1,
            peak_total_input_tokens: 1,
        }
    }

    /// 種類の解説を写すのは、名の順に items が NOTES_ITEMS_MAX 件になるまで（heptascope/1 の maxProperties を越えない）。
    #[test]
    fn the_kind_notes_stop_at_the_limit() {
        use castlist_sdk::model::{FrameValueNote, FrameValueNoteText};
        let note = FrameValueNote {
            text: FrameValueNoteText {
                ja: Some("書く".to_owned()),
                en: None,
            },
            url: None,
        };
        let mut items: std::collections::HashMap<String, FrameValueNote> = (1..NOTES_ITEMS_MAX)
            .map(|n| (format!("v{n}"), note.clone()))
            .collect();
        items.insert("coder".to_owned(), note.clone());
        assert_eq!(items.len(), NOTES_ITEMS_MAX);
        items.remove("v1");
        let notes = FrameValueNotes { page: None, items };
        let named = vec!["coder:b".to_owned(), "coder:a".to_owned()];
        let out = with_kind_notes(notes, named);
        assert_eq!(out.items.len(), NOTES_ITEMS_MAX);
        assert!(out.items.contains_key("coder:a"));
        assert!(!out.items.contains_key("coder:b"));
    }

    /// 和が i64 を越える行は、黙って回り込ませず、直せない行として返す。
    #[test]
    fn a_usage_row_whose_sums_overflow_is_an_error() {
        assert!(row().line(&Labels::new()).is_ok());
        let tokens = UsageRow {
            input_tokens: i64::MAX,
            ..row()
        };
        assert_eq!(
            tokens.line(&Labels::new()).err().as_deref(),
            Some("a sum of usage row 7 overflows")
        );
        let cost = UsageRow {
            cache_write_5m_cost_micro_usd: i64::MAX,
            ..row()
        };
        assert!(cost.line(&Labels::new()).is_err());
    }
}
