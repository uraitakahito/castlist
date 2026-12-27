//! 監査の検索（ListSessions・GetSessionLineage・ListSessionSettings・GetSessionSettingAt・ListSettings・ListEvents）と、
//! トークンの使用量と仕事の出来事を読む口（ListUsage・ListWork）の DB の所。
//! 読む接続の 1 つの transaction の中で、揃った写しを読む。
//!
//! - 時刻の条件は、castlist が受けた時刻（`received_at`）で比べる。ただし ListUsage は区間の終わりの `to_at`、ListWork は起きた時刻の `occurred_at` で比べる。問いの時刻は DB に残す字（[`crate::db::stamp`]）に直して渡す。
//!   「最新」は seq の大きい方。
//! - ページは keyset で分ける（並べる値と seq か、seq だけを後ろから続ける）。辿る間に足されたセッションでは、穴も重なりも出ない。
//!   ただし並べる値（初めの登場・最後の退場）は出来事で動くので、もう出したセッションが辿る間に退場すると、次のページで出直すことがある。
//! - SQL は決まった欠片を繋ぎ、値は bind するだけ（[`plans`] の試験が、索引で引くことを見る）。 0.4.x の server（v0.4.0 の tag の src/search.rs）の SQL と同じ。
use std::collections::{BTreeMap, HashSet};

use serde_json::Value;
use sqlx::{FromRow, QueryBuilder, Sqlite, Transaction};

use crate::db::{
    Db, Event, Link, Ref, Setting, Usage, Work, cli_sql, inferred_sql, usage_sql, work_sql,
};

/// 1 ページの既定。
pub const LIMIT: i64 = 100;
/// 線を辿る段の上限（上りの既定）。
pub const MAX_DEPTH: u32 = 20;

/// 一覧の 1 行（セッション）。初めの登場・最後の退場・稼働中か・最新の model と effort は、
/// セッション 1 つごとの「order by seq limit 1」で引く（events(session_id, type, seq)・settings(session_id, seq)）。
/// 稼働を替える出来事の最新（presence）と、時刻ずれの行を持つか（skewed）も、セッション 1 つごとに引く（答えの行の `presence`・`skewed`）。
const SESSION_ITEM: &str = concat!(
    "select a.seq, a.id, a.name, a.kind, a.issuer, a.sent_at, a.received_at, a.clock_skew,
       (select e.received_at from events e
        where e.session_id = a.id and e.type in ('entered', 'reentered', 'forked')
        order by e.seq limit 1) as first_entered_at,
       (select e.received_at from events e
        where e.session_id = a.id and e.type in ('cleared', 'exited', 'closed')
        order by e.seq desc limit 1) as last_exited_at,
       (select e.type from events e
        where e.session_id = a.id and e.type in ('cleared', 'exited', 'closed')
        order by e.seq desc limit 1) as last_exit_type,
       coalesce((select e.type in ('entered', 'reentered', 'forked') from events e
                 where e.session_id = a.id
                   and e.type in ('entered', 'reentered', 'forked', 'cleared', 'exited', 'closed')
                 order by e.seq desc limit 1), 0) as present,
       (select e.type from events e
        where e.session_id = a.id
          and e.type in ('entered', 'reentered', 'forked', 'cleared', 'exited', 'closed')
        order by e.seq desc limit 1) as presence,
       ",
    inferred_sql!("a.id"),
    " as inferred,
       (a.clock_skew
        or exists(select 1 from events e where e.session_id = a.id and e.clock_skew = 1)
        or exists(select 1 from settings s where s.session_id = a.id and s.clock_skew = 1)) as skewed,
       (select m.name from settings s join models m on m.id = s.model_id
        where s.session_id = a.id order by s.seq desc limit 1) as model,
       (select f.name from settings s join efforts f on f.id = s.effort_id
        where s.session_id = a.id order by s.seq desc limit 1) as effort,
       ",
    cli_sql!("a"),
    " as cli, a.external_key
     from sessions a where 1"
);
/// ページのセッションのラベル（JSON の配列の id で）。
pub(crate) const SESSION_LABELS: &str = "select session_id, key, value from labels
     where session_id in (select value from json_each(?1)) order by key";
/// ページのセッションの最後の待ち（n のいちばん大きい行。JSON の配列の id で。t-5f7p）。
pub(crate) const SESSION_WAITS: &str =
    "select w.session_id, w.kind, w.text, w.hand, w.changed_at, w.received_at
     from json_each(?1) join waits w on w.session_id = json_each.value
       and w.n = (select max(m.n) from waits m where m.session_id = json_each.value)";
/// ページのセッションの、最後に道具を呼んだ時刻（鍵の claude.session の道具の呼びのうち kind が tool の最後の at。t-5f7p）。
/// 道具の呼びを当てるのは、その会話の id を鍵として初めに持ったセッションだけ（出し手をまたいで seq の最も小さい鍵。
/// 道具の呼びの frame（db.rs の TOOL_USE_WINDOW）と同じ当て方。鍵は出し手ごとに 1 つなので、別の出し手が同じ値を後から鍵にしても、
/// 後のセッションには当てない。t-5f7p の review-10 の指摘 1）。
pub(crate) const SESSION_LAST_ACTIVE: &str = "select json_each.value,
            (select max(t.at) from bindings b join tool_events t on t.claude_session_id = b.value and t.kind = 'tool'
             where b.session_id = json_each.value and b.type = 'claude.session' and b.is_key = 1
               and not exists (select 1 from bindings p
                               where p.type = 'claude.session' and p.value = b.value and p.is_key = 1 and p.seq < b.seq))
     from json_each(?1)";
/// セッションの種類（無ければ行が無い）。線を上る時に、人で止める。
const SESSION_KIND: &str = "select kind from sessions where id = ?1";
/// 上る線（そのセッションを起こした・継がせた線）と、下る線。
const LINEAGE_UP: &str =
    "select seq, id, type, from_session, to_session, sent_at, received_at, clock_skew from links
     where to_session = ?1 and (?2 is null or type = ?2) order by seq";
const LINEAGE_DOWN: &str =
    "select seq, id, type, from_session, to_session, sent_at, received_at, clock_skew from links
     where from_session = ?1 and (?2 is null or type = ?2) order by seq";

/// model と effort の行（名に直し、セッションの名と受けた順も）。
macro_rules! setting_row {
    () => {
        "select s.seq, s.id, s.session_id, a.name as session_name, m.name as model, f.name as effort,
                s.source, s.sent_at, s.received_at, s.clock_skew
         from settings s join sessions a on a.id = s.session_id
         join models m on m.id = s.model_id join efforts f on f.id = s.effort_id"
    };
}
/// あるセッションの model と effort の全部（受けた順）と、ある時に効いていた物（受けた時刻がそれまでの、seq の最大）。
const SESSION_SETTINGS: &str = concat!(setting_row!(), " where s.session_id = ?1 order by s.seq");
const SESSION_SETTINGS_AT: &str = concat!(
    setting_row!(),
    " where s.session_id = ?1 and s.received_at <= ?2 order by s.seq desc limit 1"
);
/// 見た行が、同じセッションのその前の最新の頼んだ行と、model か effort で違う（前に頼んだ行が無ければ入らない）。
const MISMATCH: &str = " and s.source = 'observed'
     and coalesce((select r.model_id != s.model_id or r.effort_id != s.effort_id from settings r
                   where r.session_id = s.session_id and r.source = 'requested' and r.seq < s.seq
                   order by r.seq desc limit 1), 0)";
/// 出来事の行（セッションの名と受けた順も）。
const EVENT_ROW: &str =
    "select e.seq, e.id, e.session_id, a.name as session_name, e.type, e.detail,
            e.sent_at, e.received_at, e.clock_skew
     from events e join sessions a on a.id = e.session_id";

/// ページに出てきたセッションの id と名と CLI（JSON の配列の id で）。ラベルは [`SESSION_LABELS`] で引く。
const PAGE_SESSIONS: &str = concat!(
    "select a.id, a.name, ",
    cli_sql!("a"),
    " as cli from sessions a where a.id in (select value from json_each(?1))"
);

/// セッションの一覧の並べ方。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    /// 初めの登場（entered・reentered・forked）の受けた時刻。
    #[default]
    Entered,
    /// 最後の退場（cleared・exited・closed）の受けた時刻。
    Exited,
}

impl Sort {
    /// 並べる値（まだ無ければ ''。昇順で先、降順で後）。
    fn key(self) -> &'static str {
        match self {
            Sort::Entered => "coalesce(first_entered_at, '')",
            Sort::Exited => "coalesce(last_exited_at, '')",
        }
    }
}

/// セッションを探す条件（どれも AND）。時刻は DB に残す字（UTC・ミリ秒まで・24 字）。
#[derive(Clone, Debug, Default)]
pub struct SessionQuery {
    /// ラベル（鍵・値）。どれも持つ。
    pub labels: Vec<(String, String)>,
    /// 付随する id と時刻: その時までに、その値を最後に受けたセッション（出し手と鍵かを問わない）。
    pub binding: Option<(Ref, String)>,
    /// 稼働した期間（初めの登場〜最後の退場。退いていなければ今まで）が、この窓に掛かる（両端を含む）。
    pub active_from: Option<String>,
    pub active_to: Option<String>,
    pub kind: Option<String>,
    /// settings のどれかの行が、この名を持つ。
    pub model: Option<String>,
    pub effort: Option<String>,
    /// 今稼働中か（GetSession の state.present と同じ決め方）。
    pub active: Option<bool>,
    /// このセッションが起こした（launched）。
    pub launched_by: Option<String>,
    /// clock_skew = 1 の行（セッション・出来事・model と effort）を持つ。
    pub skewed: bool,
    /// id の JSON の配列（線の上下の点を引く時）。
    pub ids: Option<String>,
    pub sort: Sort,
    pub desc: bool,
    /// 前のページの最後（並べる値・seq）。
    pub after: Option<(String, i64)>,
    /// 無ければ全部。
    pub limit: Option<i64>,
    /// 行に最後の待ちと最後に道具を呼んだ時刻を付けるか（ListSessions の include=wait。系譜の点には付けない）。
    pub include_wait: bool,
}

/// ページの行に付ける最後の待ち（時刻は DB の字）。
#[derive(Clone, Debug)]
pub struct SessionWaitItem {
    pub kind: String,
    pub text: Option<String>,
    pub hand: bool,
    pub changed_at: String,
    pub received_at: String,
}

/// 一覧の 1 行。時刻は DB の字。ラベルは別の SQL で引いて入れる。
#[derive(Clone, Debug, FromRow)]
pub struct SessionItem {
    pub seq: i64,
    pub id: String,
    pub name: String,
    pub kind: String,
    pub issuer: String,
    pub sent_at: String,
    pub received_at: String,
    pub clock_skew: bool,
    #[sqlx(skip)]
    pub labels: BTreeMap<String, String>,
    pub first_entered_at: Option<String>,
    pub last_exited_at: Option<String>,
    pub last_exit_type: Option<String>,
    pub present: bool,
    /// 今の停止が推しの幕引き（`closed` で `detail.inferred` が JSON の true）か。
    pub inferred: bool,
    /// 稼働を替える出来事（6 種）の最新の種類（答えの行の `presence`）。
    pub presence: Option<String>,
    /// セッション・出来事・model と effort のどれかに、時刻ずれの行がある（答えの行の `skewed`）。
    pub skewed: bool,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// セッションを動かす CLI の名（db.rs の cli_sql! の補いの後）。
    pub cli: Option<String>,
    /// 外へ書く課題の名（登録で送られなかった行は無い）。
    pub external_key: Option<String>,
    /// 並べる値（無ければ ''）。次のページの印に入れる。
    pub sort_key: String,
    /// 最後の待ち（include_wait の時だけ引く）。
    #[sqlx(skip)]
    pub wait: Option<SessionWaitItem>,
    /// 最後に道具を呼んだ時刻（include_wait の時だけ引く）。
    #[sqlx(skip)]
    pub last_active_at: Option<String>,
}

/// 1 ページと、次のページがあるか。
pub struct Page<T> {
    pub rows: Vec<T>,
    pub more: bool,
}

/// model と effort の行を探す条件（どれも AND）。時刻は DB に残す字。
#[derive(Clone, Debug, Default)]
pub struct SettingQuery {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub source: Option<String>,
    /// 受けた時刻の窓（両端を含む）。
    pub from: Option<String>,
    pub to: Option<String>,
    /// 見た行が、同じセッションのその前の最新の頼んだ行と、model か effort で違う。
    pub mismatch: bool,
    pub skewed: bool,
    /// 前のページの最後の seq（無ければ 0）。
    pub after: i64,
    pub limit: i64,
}

/// 出来事を探す条件（どれも AND）。時刻は DB に残す字。
#[derive(Clone, Debug, Default)]
pub struct EventQuery {
    /// 種類（どれか）。空なら絞らない。
    pub types: Vec<String>,
    pub session: Option<String>,
    /// 受けた時刻の窓（両端を含む）。
    pub from: Option<String>,
    pub to: Option<String>,
    /// detail の決まった欄（reason・source）と等しい。
    pub reason: Option<String>,
    pub source: Option<String>,
    pub skewed: bool,
    /// 前のページの最後の seq（無ければ 0）。
    pub after: i64,
    pub limit: i64,
}

/// トークンの使用量の行を探す条件（どれも AND）。時刻は DB に残す字。
#[derive(Clone, Debug, Default)]
pub struct UsageQuery {
    /// 区間の終わりの時刻（to_at）の窓。始めは含み、終わりは含まない。
    pub from: String,
    pub to: String,
    /// ラベル（鍵・値）。どれも持つセッションの行。
    pub labels: Vec<(String, String)>,
    pub session: Option<String>,
    /// 前のページの最後の seq（無ければ 0）。
    pub after: i64,
    pub limit: i64,
}

/// ページの行（トークンの使用量・仕事の出来事）に出てきたセッション。
#[derive(Clone, Debug)]
pub struct PageSession {
    pub id: String,
    pub name: String,
    pub labels: BTreeMap<String, String>,
    /// セッションを動かす CLI の名（使用量の行の答えだけが出す。仕事の出来事の答えは出さない）。
    pub cli: Option<String>,
}

/// トークンの使用量の 1 ページと、そのページに出てきたセッション（行に初めて出た順に 1 度ずつ）。
pub struct UsagePage {
    pub page: Page<Usage>,
    pub sessions: Vec<PageSession>,
}

/// 仕事の出来事の行を探す条件（どれも AND）。時刻は DB に残す字。
#[derive(Clone, Debug, Default)]
pub struct WorkQuery {
    /// 起きた時刻（occurred_at）の窓。始めは含み、終わりは含まない。
    pub from: String,
    pub to: String,
    /// ラベル（鍵・値）。どれも持つセッションの行。
    pub labels: Vec<(String, String)>,
    pub session: Option<String>,
    pub kind: Option<String>,
    /// 前のページの最後の seq（無ければ 0）。
    pub after: i64,
    pub limit: i64,
}

/// 仕事の出来事の 1 ページと、そのページに出てきたセッション（行に初めて出た順に 1 度ずつ）。
pub struct WorkPage {
    pub page: Page<Work>,
    pub sessions: Vec<PageSession>,
}

/// 探した model と effort の 1 行（セッションの名と、受けた順も）。
#[derive(Clone, Debug, FromRow)]
pub struct SettingItem {
    pub seq: i64,
    pub session_name: String,
    #[sqlx(flatten)]
    pub setting: Setting,
}

/// 探した出来事の 1 行（セッションの名と、受けた順も）。
#[derive(Clone, Debug, FromRow)]
pub struct EventItem {
    pub seq: i64,
    pub session_name: String,
    #[sqlx(flatten)]
    pub event: Event,
}

/// 線の上下（点と線）。
pub struct Lineage {
    pub nodes: Vec<SessionItem>,
    pub edges: Vec<Link>,
}

/// 線の行と、受けた順（seq。線を重ねずに受けた順に並べるため）。
#[derive(FromRow)]
struct SeqLink {
    seq: i64,
    #[sqlx(flatten)]
    link: Link,
}

impl SessionQuery {
    /// 索引で引ける条件（ラベル・付随する id・窓・model・effort・起こした者・時刻ずれ・今稼働中・id の組）があるか。
    /// これが無いと、セッションの表を端から読むことになる（kind と active=false は数えない）。
    pub fn narrowed(&self) -> bool {
        !self.labels.is_empty()
            || self.binding.is_some()
            || self.windowed()
            || self.model.is_some()
            || self.effort.is_some()
            || self.launched_by.is_some()
            || self.skewed
            || self.ids.is_some()
    }

    fn windowed(&self) -> bool {
        self.active_from.is_some() || self.active_to.is_some() || self.active == Some(true)
    }

    fn builder(&self) -> QueryBuilder<Sqlite> {
        let key = self.sort.key();
        let mut q = QueryBuilder::new(format!("select *, {key} as sort_key from ("));
        q.push(SESSION_ITEM);
        for (k, v) in &self.labels {
            q.push(" and a.id in (select l.session_id from labels l where l.key = ")
                .push_bind(k.clone())
                .push(" and l.value = ")
                .push_bind(v.clone())
                .push(")");
        }
        if let Some((binding, at)) = &self.binding {
            q.push(" and a.id = (select b.session_id from bindings b where b.type = ")
                .push_bind(binding.kind.clone())
                .push(" and b.value = ")
                .push_bind(binding.value.clone())
                .push(" and b.received_at <= ")
                .push_bind(at.clone())
                .push(" order by b.received_at desc, b.seq desc limit 1)");
        }
        if self.windowed() {
            // 窓に掛かるなら、窓の終わりまでに登場している（events(type, received_at) で引く）。
            q.push(
                " and a.id in (select e.session_id from events e
                  where e.type in ('entered', 'reentered', 'forked') and e.received_at <= ",
            )
            .push_bind(self.active_to.clone().unwrap_or_else(|| "9999".to_owned()))
            .push(")");
        }
        if let Some(kind) = &self.kind {
            q.push(" and a.kind = ").push_bind(kind.clone());
        }
        if let Some(model) = &self.model {
            q.push(" and a.id in (select s.session_id from settings s where s.model_id = (select id from models where name = ")
                .push_bind(model.clone())
                .push("))");
        }
        if let Some(effort) = &self.effort {
            q.push(" and a.id in (select s.session_id from settings s where s.effort_id = (select id from efforts where name = ")
                .push_bind(effort.clone())
                .push("))");
        }
        if let Some(by) = &self.launched_by {
            q.push(" and a.id in (select k.to_session from links k where k.from_session = ")
                .push_bind(by.clone())
                .push(" and k.type = 'launched')");
        }
        if self.skewed {
            q.push(
                " and a.id in (select id from sessions where clock_skew = 1
                  union all select session_id from events where clock_skew = 1
                  union all select session_id from settings where clock_skew = 1)",
            );
        }
        if let Some(ids) = &self.ids {
            q.push(" and a.id in (select value from json_each(")
                .push_bind(ids.clone())
                .push("))");
        }
        q.push(") where 1");
        if self.windowed() {
            q.push(" and first_entered_at is not null");
        }
        if let Some(to) = &self.active_to {
            q.push(" and first_entered_at <= ").push_bind(to.clone());
        }
        if let Some(from) = &self.active_from {
            q.push(" and (present or last_exited_at >= ")
                .push_bind(from.clone())
                .push(")");
        }
        if let Some(active) = self.active {
            q.push(" and present = ").push_bind(active);
        }
        let (cmp, dir) = if self.desc {
            ("<", "desc")
        } else {
            (">", "asc")
        };
        if let Some((value, seq)) = &self.after {
            q.push(format!(" and ({key} {cmp} "))
                .push_bind(value.clone())
                .push(format!(" or ({key} = "))
                .push_bind(value.clone())
                .push(format!(" and seq {cmp} "))
                .push_bind(*seq)
                .push("))");
        }
        q.push(format!(" order by {key} {dir}, seq {dir}"));
        if let Some(limit) = self.limit {
            // 次のページがあるかを見るため、1 つ多く読む。
            q.push(" limit ").push_bind(limit + 1);
        }
        q
    }
}

impl SettingQuery {
    fn builder(&self) -> QueryBuilder<Sqlite> {
        let mut q = QueryBuilder::new(concat!(setting_row!(), " where s.seq > "));
        q.push_bind(self.after);
        if let Some(model) = &self.model {
            q.push(" and s.model_id = (select id from models where name = ")
                .push_bind(model.clone())
                .push(")");
        }
        if let Some(effort) = &self.effort {
            q.push(" and s.effort_id = (select id from efforts where name = ")
                .push_bind(effort.clone())
                .push(")");
        }
        if let Some(source) = &self.source {
            q.push(" and s.source = ").push_bind(source.clone());
        }
        if let Some(from) = &self.from {
            q.push(" and s.received_at >= ").push_bind(from.clone());
        }
        if let Some(to) = &self.to {
            q.push(" and s.received_at <= ").push_bind(to.clone());
        }
        if self.mismatch {
            q.push(MISMATCH);
        }
        if self.skewed {
            q.push(" and s.clock_skew = 1");
        }
        // 次のページがあるかを見るため、1 つ多く読む。
        q.push(" order by s.seq limit ").push_bind(self.limit + 1);
        q
    }
}

impl EventQuery {
    fn builder(&self) -> QueryBuilder<Sqlite> {
        let mut q = QueryBuilder::new(format!("{EVENT_ROW} where e.seq > "));
        q.push_bind(self.after);
        if !self.types.is_empty() {
            q.push(" and e.type in (select value from json_each(")
                .push_bind(Value::from(self.types.clone()).to_string())
                .push("))");
        }
        if let Some(session) = &self.session {
            q.push(" and e.session_id = ").push_bind(session.clone());
        }
        if let Some(from) = &self.from {
            q.push(" and e.received_at >= ").push_bind(from.clone());
        }
        if let Some(to) = &self.to {
            q.push(" and e.received_at <= ").push_bind(to.clone());
        }
        if let Some(reason) = &self.reason {
            q.push(" and json_extract(e.detail, '$.reason') = ")
                .push_bind(reason.clone());
        }
        if let Some(source) = &self.source {
            q.push(" and json_extract(e.detail, '$.source') = ")
                .push_bind(source.clone());
        }
        if self.skewed {
            q.push(" and e.clock_skew = 1");
        }
        // 次のページがあるかを見るため、1 つ多く読む。
        q.push(" order by e.seq limit ").push_bind(self.limit + 1);
        q
    }
}

impl UsageQuery {
    /// 窓は区間の終わりの時刻（to_at）で、usage(to_at) の索引で引く（セッションを名指した時は usage(session_id, seq)）。
    /// ラベルの条件は、索引を選ばせない形（`+u.session_id`）で書く: 広いラベル（project など）のセッションの行を初めから全部辿らせず、
    /// 窓の中の行だけを読む（表は増え続けるが、窓は 31 日まで）。ページの続き（`seq` の下限）も、索引を選ばせない形（`+u.seq`）で書く:
    /// 統計（ANALYZE）の無い DB では、行の列が増えると、SQLite が窓の索引でなく `seq`（rowid）の下限で表を辿る形を選ぶことがある
    /// （初めのページは下限が 0 なので、表を端から読む。6.4.0 で列を 3 つ足した時に、試験の計画がそう替わった。t-6pqc）。
    /// セッションを名指した時も、`seq` の下限は索引で引かない（usage(session_id, seq) の索引でセッションの行を頭から辿る。1 つのセッションの窓の行は少ない）。
    fn builder(&self) -> QueryBuilder<Sqlite> {
        let mut q = QueryBuilder::new(usage_sql!(" where u.to_at >= "));
        q.push_bind(self.from.clone())
            .push(" and u.to_at < ")
            .push_bind(self.to.clone())
            .push(" and +u.seq > ")
            .push_bind(self.after);
        if let Some(session) = &self.session {
            q.push(" and u.session_id = ").push_bind(session.clone());
        }
        for (k, v) in &self.labels {
            q.push(" and +u.session_id in (select l.session_id from labels l where l.key = ")
                .push_bind(k.clone())
                .push(" and l.value = ")
                .push_bind(v.clone())
                .push(")");
        }
        // 次のページがあるかを見るため、1 つ多く読む。
        q.push(" order by u.seq limit ").push_bind(self.limit + 1);
        q
    }
}

impl WorkQuery {
    /// 窓は起きた時刻（occurred_at）で、work(occurred_at) の索引で引く（セッションを名指した時は work(session_id, seq)）。
    /// ラベルの条件は、使用量と同じく索引を選ばせない形（`+w.session_id`）で書く。
    fn builder(&self) -> QueryBuilder<Sqlite> {
        let mut q = QueryBuilder::new(work_sql!(" where w.occurred_at >= "));
        q.push_bind(self.from.clone())
            .push(" and w.occurred_at < ")
            .push_bind(self.to.clone())
            .push(" and w.seq > ")
            .push_bind(self.after);
        if let Some(session) = &self.session {
            q.push(" and w.session_id = ").push_bind(session.clone());
        }
        if let Some(kind) = &self.kind {
            q.push(" and w.kind = ").push_bind(kind.clone());
        }
        for (k, v) in &self.labels {
            q.push(" and +w.session_id in (select l.session_id from labels l where l.key = ")
                .push_bind(k.clone())
                .push(" and l.value = ")
                .push_bind(v.clone())
                .push(")");
        }
        // 次のページがあるかを見るため、1 つ多く読む。
        q.push(" order by w.seq limit ").push_bind(self.limit + 1);
        q
    }
}

/// 検索の SQL（名と SQL）。試験が `explain query plan` で、大きな表を端から読まないかを見る。
/// 条件を 1 つずつと、全部を重ねた物。値は bind するので、ここでは仮の値を入れる。
pub fn plans() -> Vec<(&'static str, String)> {
    fn x() -> Option<String> {
        Some("x".to_owned())
    }
    fn label(q: &mut SessionQuery) {
        q.labels = vec![("k".into(), "v".into())];
    }
    fn binding() -> Option<(Ref, String)> {
        Some((Ref::parse("t:v"), "at".into()))
    }
    let settings = |f: fn(&mut SettingQuery)| {
        let mut q = SettingQuery {
            limit: LIMIT,
            ..SettingQuery::default()
        };
        f(&mut q);
        q.builder().into_string()
    };
    let events = |f: fn(&mut EventQuery)| {
        let mut q = EventQuery {
            limit: LIMIT,
            ..EventQuery::default()
        };
        f(&mut q);
        q.builder().into_string()
    };
    let usage = |f: fn(&mut UsageQuery)| {
        let mut q = UsageQuery {
            limit: LIMIT,
            ..UsageQuery::default()
        };
        f(&mut q);
        q.builder().into_string()
    };
    let work = |f: fn(&mut WorkQuery)| {
        let mut q = WorkQuery {
            limit: LIMIT,
            ..WorkQuery::default()
        };
        f(&mut q);
        q.builder().into_string()
    };
    let sessions = |f: fn(&mut SessionQuery)| {
        let mut q = SessionQuery {
            limit: Some(LIMIT),
            ..SessionQuery::default()
        };
        f(&mut q);
        q.builder().into_string()
    };
    vec![
        ("sessions_label", sessions(label)),
        (
            "sessions_labels",
            sessions(|q| q.labels = vec![("k".into(), "v".into()); 2]),
        ),
        ("sessions_binding", sessions(|q| q.binding = binding())),
        (
            "sessions_window",
            sessions(|q| (q.active_from, q.active_to) = (x(), x())),
        ),
        ("sessions_window_from", sessions(|q| q.active_from = x())),
        ("sessions_model", sessions(|q| q.model = x())),
        ("sessions_effort", sessions(|q| q.effort = x())),
        ("sessions_skewed", sessions(|q| q.skewed = true)),
        ("sessions_launched_by", sessions(|q| q.launched_by = x())),
        ("sessions_active", sessions(|q| q.active = Some(true))),
        (
            "sessions_kind",
            sessions(|q| {
                label(q);
                (q.kind, q.active) = (x(), Some(false));
            }),
        ),
        (
            "sessions_after",
            sessions(|q| {
                label(q);
                q.after = Some(("x".into(), 1));
            }),
        ),
        (
            "sessions_exited_desc",
            sessions(|q| {
                label(q);
                (q.sort, q.desc, q.after) = (Sort::Exited, true, Some(("x".into(), 1)));
            }),
        ),
        (
            "sessions_all",
            sessions(|q| {
                *q = SessionQuery {
                    labels: vec![("k".into(), "v".into()); 2],
                    binding: binding(),
                    active_from: x(),
                    active_to: x(),
                    kind: x(),
                    model: x(),
                    effort: x(),
                    active: Some(true),
                    launched_by: x(),
                    skewed: true,
                    ids: x(),
                    sort: Sort::Exited,
                    desc: true,
                    after: Some(("x".into(), 1)),
                    limit: Some(LIMIT),
                    include_wait: true,
                }
            }),
        ),
        (
            "session_items",
            sessions(|q| (q.ids, q.limit) = (x(), None)),
        ),
        ("session_labels", SESSION_LABELS.to_owned()),
        ("session_waits", SESSION_WAITS.to_owned()),
        ("session_last_active", SESSION_LAST_ACTIVE.to_owned()),
        ("lineage_kind", SESSION_KIND.to_owned()),
        ("lineage_up", LINEAGE_UP.to_owned()),
        ("lineage_down", LINEAGE_DOWN.to_owned()),
        ("session_settings", SESSION_SETTINGS.to_owned()),
        ("session_settings_at", SESSION_SETTINGS_AT.to_owned()),
        ("settings", settings(|_| ())),
        ("settings_model", settings(|q| q.model = x())),
        ("settings_effort", settings(|q| q.effort = x())),
        ("settings_source", settings(|q| q.source = x())),
        ("settings_window", settings(|q| (q.from, q.to) = (x(), x()))),
        ("settings_mismatch", settings(|q| q.mismatch = true)),
        ("settings_skewed", settings(|q| q.skewed = true)),
        (
            "settings_all",
            settings(|q| {
                *q = SettingQuery {
                    model: x(),
                    effort: x(),
                    source: x(),
                    from: x(),
                    to: x(),
                    mismatch: true,
                    skewed: true,
                    after: 1,
                    limit: LIMIT,
                }
            }),
        ),
        ("events", events(|_| ())),
        ("events_types", events(|q| q.types = vec!["x".into(); 2])),
        ("events_session", events(|q| q.session = x())),
        ("events_window", events(|q| (q.from, q.to) = (x(), x()))),
        (
            "events_detail",
            events(|q| (q.reason, q.source) = (x(), x())),
        ),
        ("events_skewed", events(|q| q.skewed = true)),
        (
            "events_all",
            events(|q| {
                *q = EventQuery {
                    types: vec!["x".into(); 2],
                    session: x(),
                    from: x(),
                    to: x(),
                    reason: x(),
                    source: x(),
                    skewed: true,
                    after: 1,
                    limit: LIMIT,
                }
            }),
        ),
        ("usage_window", usage(|_| ())),
        ("usage_session", usage(|q| q.session = x())),
        (
            "usage_labels",
            usage(|q| q.labels = vec![("k".into(), "v".into()); 2]),
        ),
        (
            "usage_all",
            usage(|q| {
                *q = UsageQuery {
                    from: "x".into(),
                    to: "x".into(),
                    labels: vec![("k".into(), "v".into()); 2],
                    session: x(),
                    after: 1,
                    limit: LIMIT,
                }
            }),
        ),
        ("usage_sessions", PAGE_SESSIONS.to_owned()),
        ("work_window", work(|_| ())),
        ("work_session", work(|q| q.session = x())),
        ("work_kind", work(|q| q.kind = x())),
        (
            "work_labels",
            work(|q| q.labels = vec![("k".into(), "v".into()); 2]),
        ),
        (
            "work_all",
            work(|q| {
                *q = WorkQuery {
                    from: "x".into(),
                    to: "x".into(),
                    labels: vec![("k".into(), "v".into()); 2],
                    session: x(),
                    kind: x(),
                    after: 1,
                    limit: LIMIT,
                }
            }),
        ),
    ]
}

/// 1 つ多く読んだ行を、ページに切る（limit が無ければ全部）。
fn page<T>(mut rows: Vec<T>, limit: Option<i64>) -> Page<T> {
    let limit = limit.and_then(|l| usize::try_from(l).ok());
    let more = limit.is_some_and(|l| rows.len() > l);
    if let Some(l) = limit {
        rows.truncate(l);
    }
    Page { rows, more }
}

/// 条件に合うセッションの 1 ページを、同じ transaction の中で読み、ラベルを付ける。
async fn session_page(
    tx: &mut Transaction<'_, Sqlite>,
    q: &SessionQuery,
) -> Result<Page<SessionItem>, sqlx::Error> {
    let mut builder = q.builder();
    let rows: Vec<SessionItem> = builder.build_query_as().fetch_all(&mut **tx).await?;
    let Page { mut rows, more } = page(rows, q.limit);
    let ids = Value::from(rows.iter().map(|a| a.id.clone()).collect::<Vec<_>>()).to_string();
    let labels: Vec<(String, String, String)> = sqlx::query_as(SESSION_LABELS)
        .bind(&ids)
        .fetch_all(&mut **tx)
        .await?;
    let mut by_session: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (session, key, value) in labels {
        by_session.entry(session).or_default().insert(key, value);
    }
    for item in &mut rows {
        item.labels = by_session.remove(&item.id).unwrap_or_default();
    }
    if q.include_wait {
        let waits: Vec<(String, String, Option<String>, bool, String, String)> =
            sqlx::query_as(SESSION_WAITS)
                .bind(&ids)
                .fetch_all(&mut **tx)
                .await?;
        let mut waits: BTreeMap<String, SessionWaitItem> = waits
            .into_iter()
            .map(|(session, kind, text, hand, changed_at, received_at)| {
                (
                    session,
                    SessionWaitItem {
                        kind,
                        text,
                        hand,
                        changed_at,
                        received_at,
                    },
                )
            })
            .collect();
        let active: Vec<(String, Option<String>)> = sqlx::query_as(SESSION_LAST_ACTIVE)
            .bind(&ids)
            .fetch_all(&mut **tx)
            .await?;
        let mut active: BTreeMap<String, Option<String>> = active.into_iter().collect();
        for item in &mut rows {
            item.wait = waits.remove(&item.id);
            item.last_active_at = active.remove(&item.id).flatten();
        }
    }
    Ok(Page { rows, more })
}

impl Db {
    /// セッションを探す（1 つの読む transaction の中で、揃った写しを読む）。
    pub async fn search_sessions(
        &self,
        q: &SessionQuery,
    ) -> Result<Page<SessionItem>, sqlx::Error> {
        let mut tx = self.read().begin().await?;
        let page = session_page(&mut tx, q).await?;
        tx.commit().await?;
        Ok(page)
    }

    /// 線を上り（人で止める。人は含む）、下る（幅から先に、重ねずに）。セッションが無ければ None。
    /// 点は一覧の形を初めの登場の順（同じなら受けた順）に、線は受けた順に返す。1 つの読む transaction の中で読む。
    pub async fn lineage(
        &self,
        id: &str,
        up: u32,
        down: u32,
        kind: Option<&str>,
    ) -> Result<Option<Lineage>, sqlx::Error> {
        let mut tx = self.read().begin().await?;
        if !session_exists(&mut tx, id).await? {
            return Ok(None);
        }
        let mut seen: HashSet<String> = HashSet::from([id.to_owned()]);
        let mut order = vec![id.to_owned()];
        let mut edges: BTreeMap<i64, Link> = BTreeMap::new();
        for (sql, depth, upward) in [(LINEAGE_UP, up, true), (LINEAGE_DOWN, down, false)] {
            let mut frontier = vec![id.to_owned()];
            for _ in 0..depth {
                let mut next = Vec::new();
                for node in &frontier {
                    if upward {
                        let node_kind: Option<String> = sqlx::query_scalar(SESSION_KIND)
                            .bind(node)
                            .fetch_optional(&mut *tx)
                            .await?;
                        if node_kind.as_deref() == Some("human") {
                            continue;
                        }
                    }
                    let links: Vec<SeqLink> = sqlx::query_as(sql)
                        .bind(node)
                        .bind(kind)
                        .fetch_all(&mut *tx)
                        .await?;
                    for SeqLink { seq, link } in links {
                        let end = if upward {
                            &link.from_session
                        } else {
                            &link.to_session
                        };
                        if seen.insert(end.clone()) {
                            order.push(end.clone());
                            next.push(end.clone());
                        }
                        edges.insert(seq, link);
                    }
                }
                if next.is_empty() {
                    break;
                }
                frontier = next;
            }
        }
        let nodes = session_page(
            &mut tx,
            &SessionQuery {
                ids: Some(Value::from(order).to_string()),
                ..SessionQuery::default()
            },
        )
        .await?
        .rows;
        tx.commit().await?;
        Ok(Some(Lineage {
            nodes,
            edges: edges.into_values().collect(),
        }))
    }

    /// あるセッションの model と effort の全部（受けた順）。セッションが無ければ None。1 つの読む transaction の中で読む。
    pub async fn session_settings(
        &self,
        id: &str,
    ) -> Result<Option<Vec<SettingItem>>, sqlx::Error> {
        let mut tx = self.read().begin().await?;
        if !session_exists(&mut tx, id).await? {
            return Ok(None);
        }
        let rows = sqlx::query_as(SESSION_SETTINGS)
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Some(rows))
    }

    /// ある時刻（DB の字）に効いていた model と effort（受けた時刻がそれまでの、seq の最大）。セッションが無ければ None。
    pub async fn session_setting_at(
        &self,
        id: &str,
        at: &str,
    ) -> Result<Option<Option<SettingItem>>, sqlx::Error> {
        let mut tx = self.read().begin().await?;
        if !session_exists(&mut tx, id).await? {
            return Ok(None);
        }
        let row = sqlx::query_as(SESSION_SETTINGS_AT)
            .bind(id)
            .bind(at)
            .fetch_optional(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Some(row))
    }

    /// model と effort の行を、セッションをまたいで探す（受けた順）。
    pub async fn search_settings(
        &self,
        q: &SettingQuery,
    ) -> Result<Page<SettingItem>, sqlx::Error> {
        let mut tx = self.read().begin().await?;
        let rows = q.builder().build_query_as().fetch_all(&mut *tx).await?;
        tx.commit().await?;
        Ok(page(rows, Some(q.limit)))
    }

    /// トークンの使用量の行を、セッションをまたいで読む（受けた順）。そのページに出てきたセッション（id・名・ラベル）も、
    /// 同じ読む transaction の中で引く。
    pub async fn search_usage(&self, q: &UsageQuery) -> Result<UsagePage, sqlx::Error> {
        let mut tx = self.read().begin().await?;
        let rows: Vec<Usage> = q.builder().build_query_as().fetch_all(&mut *tx).await?;
        let page = page(rows, Some(q.limit));
        let sessions =
            page_sessions(&mut tx, page.rows.iter().map(|u| u.session_id.as_str())).await?;
        tx.commit().await?;
        Ok(UsagePage { page, sessions })
    }

    /// 仕事の出来事の行を、セッションをまたいで読む（受けた順）。そのページに出てきたセッションも、同じ読む transaction の中で引く。
    pub async fn search_work(&self, q: &WorkQuery) -> Result<WorkPage, sqlx::Error> {
        let mut tx = self.read().begin().await?;
        let rows: Vec<Work> = q.builder().build_query_as().fetch_all(&mut *tx).await?;
        let page = page(rows, Some(q.limit));
        let sessions =
            page_sessions(&mut tx, page.rows.iter().map(|w| w.session_id.as_str())).await?;
        tx.commit().await?;
        Ok(WorkPage { page, sessions })
    }

    /// 出来事を、セッションをまたいで探す（受けた順）。
    pub async fn search_events(&self, q: &EventQuery) -> Result<Page<EventItem>, sqlx::Error> {
        let mut tx = self.read().begin().await?;
        let rows = q.builder().build_query_as().fetch_all(&mut *tx).await?;
        tx.commit().await?;
        Ok(page(rows, Some(q.limit)))
    }
}

/// ページの行の指すセッション（id・名・ラベル・CLI）を、行に初めて出た順に 1 度ずつ引く。
async fn page_sessions<'a>(
    tx: &mut Transaction<'_, Sqlite>,
    session_ids: impl Iterator<Item = &'a str>,
) -> Result<Vec<PageSession>, sqlx::Error> {
    let mut seen = HashSet::new();
    let order: Vec<&str> = session_ids.filter(|id| seen.insert(*id)).collect();
    let ids = Value::from(order.clone()).to_string();
    let mut names: BTreeMap<String, (String, Option<String>)> =
        sqlx::query_as::<_, (String, String, Option<String>)>(PAGE_SESSIONS)
            .bind(&ids)
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .map(|(id, name, cli)| (id, (name, cli)))
            .collect();
    let labels: Vec<(String, String, String)> = sqlx::query_as(SESSION_LABELS)
        .bind(&ids)
        .fetch_all(&mut **tx)
        .await?;
    let mut by_session: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (session, key, value) in labels {
        by_session.entry(session).or_default().insert(key, value);
    }
    // 行はセッションを指す外のキーを持つので、名は必ず引ける。
    Ok(order
        .into_iter()
        .filter_map(|id| {
            let (name, cli) = names.remove(id)?;
            Some(PageSession {
                name,
                cli,
                labels: by_session.remove(id).unwrap_or_default(),
                id: id.to_owned(),
            })
        })
        .collect())
}

/// セッションがあるか。
async fn session_exists(tx: &mut Transaction<'_, Sqlite>, id: &str) -> Result<bool, sqlx::Error> {
    let kind: Option<String> = sqlx::query_scalar(SESSION_KIND)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(kind.is_some())
}
