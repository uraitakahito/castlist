//! DB の行を、答えの形に直す（GetSession の中の物と、Put… の答えと、図の点で同じ形。一覧の行は ListSessions と GetSessionLineage で同じ形。
//! 探した出来事と model と effort の行は、その形にセッションの名を足した物）。直せなければ、その訳の字を返す（呼ぶ側が中の失敗にする）。
use aws_smithy_types::{DateTime, Document, Number};
use castlist_sdk::model::{
    Event, EventRow, GraphNode, Link, SessionRow, SessionState, SessionWait, Setting, SettingRow,
    TimelineEvent, Usage, UsageBucket, UsageSession, Work, WorkSession,
};

use crate::datetime;
use crate::{db, graph, search};

pub fn event(e: db::Event) -> Result<Event, String> {
    let detail = serde_json::from_str(&e.detail)
        .map_err(|err| format!("unreadable detail of event {}: {err}", e.id))?;
    Ok(Event {
        sent_at: datetime(&e.sent_at)?,
        received_at: datetime(&e.received_at)?,
        id: e.id,
        session_id: e.session_id,
        r#type: e.kind,
        detail: document(detail),
        clock_skew: e.clock_skew,
    })
}

pub fn setting(s: db::Setting) -> Result<Setting, String> {
    Ok(Setting {
        sent_at: datetime(&s.sent_at)?,
        received_at: datetime(&s.received_at)?,
        id: s.id,
        session_id: s.session_id,
        model: s.model,
        effort: s.effort,
        source: s.source,
        clock_skew: s.clock_skew,
    })
}

pub fn link(l: db::Link) -> Result<Link, String> {
    Ok(Link {
        sent_at: datetime(&l.sent_at)?,
        received_at: datetime(&l.received_at)?,
        id: l.id,
        r#type: l.kind,
        from: l.from_session,
        to: l.to_session,
        clock_skew: l.clock_skew,
    })
}

/// トークンの使用量の行を、答えの形にする（PutUsage の答えと、ListUsage の行で同じ形）。
pub fn usage(u: db::Usage) -> Result<Usage, String> {
    let total_input_tokens = total_input_tokens(&u)?;
    let broken = || format!("unreadable buckets of usage {}: {}", u.id, u.buckets);
    let buckets: serde_json::Value = serde_json::from_str(&u.buckets).map_err(|_| broken())?;
    let buckets = buckets
        .as_array()
        .ok_or_else(broken)?
        .iter()
        .map(|b| {
            Some(UsageBucket {
                bucket: i32::try_from(b["bucket"].as_i64()?).ok()?,
                api_request_count: b["apiRequestCount"].as_i64()?,
                cost_micro_usd: b["costMicroUsd"].as_i64()?,
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(broken)?;
    Ok(Usage {
        from_at: datetime(&u.from_at)?,
        to_at: datetime(&u.to_at)?,
        sent_at: datetime(&u.sent_at)?,
        received_at: datetime(&u.received_at)?,
        id: u.id,
        session_id: u.session_id,
        model: u.model,
        agent: u.agent,
        speed: u.speed,
        service_tier: u.service_tier,
        api_request_count: u.api_request_count,
        input_tokens: u.input_tokens,
        output_tokens: u.output_tokens,
        cache_read_tokens: u.cache_read_tokens,
        cache_write5m_tokens: u.cache_write_5m_tokens,
        cache_write1h_tokens: u.cache_write_1h_tokens,
        web_search_requests: u.web_search_requests,
        web_fetch_requests: u.web_fetch_requests,
        cost_micro_usd: u.cost_micro_usd,
        input_cost_micro_usd: u.input_cost_micro_usd,
        output_cost_micro_usd: u.output_cost_micro_usd,
        cache_read_cost_micro_usd: u.cache_read_cost_micro_usd,
        cache_write5m_cost_micro_usd: u.cache_write_5m_cost_micro_usd,
        cache_write1h_cost_micro_usd: u.cache_write_1h_cost_micro_usd,
        peak_total_input_tokens: u.peak_total_input_tokens,
        total_input_tokens: Some(total_input_tokens),
        buckets,
        clock_skew: u.clock_skew,
        effort: u.effort,
        long_request_count: u.long_request_count,
        long_extra_cost_micro_usd: u.long_extra_cost_micro_usd,
        long_threshold_tokens: u.long_threshold_tokens,
    })
}

/// 行の total input tokens の和: input-tokens・cache-read・cache-write（5 分・1 時間）の和（どれも 0 以上の数で、和は行の各 API
/// リクエストの total input tokens の和と同じ）。i64 を越える和は、直せない行とする。
fn total_input_tokens(u: &db::Usage) -> Result<i64, String> {
    [
        u.cache_read_tokens,
        u.cache_write_5m_tokens,
        u.cache_write_1h_tokens,
    ]
    .into_iter()
    .try_fold(u.input_tokens, i64::checked_add)
    .ok_or_else(|| format!("total input tokens of usage {} overflow", u.id))
}

/// トークンの使用量の行に出てきたセッションを、答えの形にする。
pub fn usage_session(a: search::PageSession) -> UsageSession {
    UsageSession {
        id: a.id,
        name: a.name,
        labels: a.labels.into_iter().collect(),
        cli: a.cli,
    }
}

/// 仕事の出来事の行を、答えの形にする（PutWork の答えと、ListWork の行で同じ形）。
pub fn work(w: db::Work) -> Result<Work, String> {
    let tags = w
        .tags
        .as_deref()
        .map(|t| {
            serde_json::from_str::<Vec<String>>(t)
                .map_err(|_| format!("unreadable tags of work {}: {t}", w.id))
        })
        .transpose()?;
    let round = w
        .round
        .map(|r| i32::try_from(r).map_err(|_| format!("unreadable round of work {}: {r}", w.id)))
        .transpose()?;
    Ok(Work {
        occurred_at: datetime(&w.occurred_at)?,
        sent_at: datetime(&w.sent_at)?,
        received_at: datetime(&w.received_at)?,
        id: w.id,
        session_id: w.session_id,
        issuer: w.issuer,
        kind: w.kind,
        key: w.key,
        verdict: w.verdict,
        round,
        light: w.light,
        target: w.target,
        target_kind: w.target_kind,
        incident_type: w.incident_type,
        tags,
        clock_skew: w.clock_skew,
    })
}

/// 仕事の出来事の行に出てきたセッションを、答えの形にする。
pub fn work_session(a: search::PageSession) -> WorkSession {
    WorkSession {
        id: a.id,
        name: a.name,
        labels: a.labels.into_iter().collect(),
    }
}

/// 今の状態を、答えの形にする（GetSession の state と、図の点で同じ形）。
pub fn state(s: db::State) -> Result<SessionState, String> {
    Ok(SessionState {
        presence: s.presence,
        present: s.present,
        inferred: s.inferred,
        entered_at: s.entered_at.as_deref().map(datetime).transpose()?,
        exited_at: s.exited_at.as_deref().map(datetime).transpose()?,
    })
}

/// 図の点を、答えの形にする。
pub fn graph_node(n: graph::Node) -> Result<GraphNode, String> {
    Ok(GraphNode {
        sent_at: datetime(&n.session.sent_at)?,
        received_at: datetime(&n.session.received_at)?,
        id: n.session.id,
        name: n.session.name,
        kind: n.session.kind,
        issuer: n.session.issuer,
        clock_skew: n.session.clock_skew,
        state: state(n.state)?,
        current_settings: n.current_settings.map(setting).transpose()?,
    })
}

/// タイムラインの出来事を、答えの形にする。
pub fn timeline_event(m: graph::Moment) -> Result<TimelineEvent, String> {
    Ok(TimelineEvent {
        received_at: datetime(&m.received_at)?,
        session_id: m.session_id,
        r#type: m.kind,
        inferred: m.inferred,
        reason: m.reason,
    })
}

/// JSON の値を、答えの Document にする（数は、符号の無い整数・負の整数・小数のどれかに）。
pub(crate) fn document(value: serde_json::Value) -> Document {
    use serde_json::Value;
    match value {
        Value::Null => Document::Null,
        Value::Bool(b) => Document::Bool(b),
        Value::Number(n) => Document::Number(match (n.as_u64(), n.as_i64()) {
            (Some(u), _) => Number::PosInt(u),
            (None, Some(i)) => Number::NegInt(i),
            (None, None) => Number::Float(n.as_f64().unwrap_or(f64::NAN)),
        }),
        Value::String(s) => Document::String(s),
        Value::Array(items) => Document::Array(items.into_iter().map(document).collect()),
        Value::Object(map) => {
            Document::Object(map.into_iter().map(|(k, v)| (k, document(v))).collect())
        }
    }
}

/// 一覧の 1 行を、答えの形にする（ListSessions の行と、GetSessionLineage の点で同じ形）。
pub fn session_row(a: search::SessionItem) -> Result<SessionRow, String> {
    Ok(SessionRow {
        sent_at: datetime(&a.sent_at)?,
        received_at: datetime(&a.received_at)?,
        first_entered_at: a.first_entered_at.as_deref().map(datetime).transpose()?,
        last_exited_at: a.last_exited_at.as_deref().map(datetime).transpose()?,
        url: format!("/timeline?session={}", a.id),
        id: a.id,
        name: a.name,
        kind: a.kind,
        issuer: a.issuer,
        clock_skew: a.clock_skew,
        labels: a.labels.into_iter().collect(),
        last_exit_type: a.last_exit_type,
        present: a.present,
        inferred: a.inferred,
        presence: a.presence,
        skewed: Some(a.skewed),
        model: a.model,
        effort: a.effort,
        cli: a.cli,
        external_key: a.external_key,
        wait: a.wait.map(session_wait).transpose()?,
        last_active_at: a.last_active_at.as_deref().map(datetime).transpose()?,
    })
}

/// 一覧の行の最後の待ちを、答えの形にする。替えた時刻が受けた時刻より 5 分を越えて後なら skewed。
fn session_wait(w: search::SessionWaitItem) -> Result<SessionWait, String> {
    Ok(SessionWait {
        changed_at: datetime(&w.changed_at)?,
        skewed: db::ahead(&w.changed_at, &w.received_at),
        kind: w.kind,
        text: w.text,
        hand: w.hand,
    })
}

/// 待ちの行を、PutWait の答えの欄にする（時刻を直す。直せなければ訳）。
pub struct WaitRow {
    pub row: db::Wait,
    pub changed_at: DateTime,
    pub sent_at: DateTime,
    pub received_at: DateTime,
}

pub fn wait(row: db::Wait) -> Result<WaitRow, String> {
    Ok(WaitRow {
        changed_at: datetime(&row.changed_at)?,
        sent_at: datetime(&row.sent_at)?,
        received_at: datetime(&row.received_at)?,
        row,
    })
}

/// 探した model と effort の 1 行を、答えの形にする（model と effort の形に、セッションの名を足した物）。
pub fn setting_row(item: search::SettingItem) -> Result<SettingRow, String> {
    let s = setting(item.setting)?;
    Ok(SettingRow {
        id: s.id,
        session_id: s.session_id,
        session_name: item.session_name,
        model: s.model,
        effort: s.effort,
        source: s.source,
        sent_at: s.sent_at,
        received_at: s.received_at,
        clock_skew: s.clock_skew,
    })
}

/// 探した出来事の 1 行を、答えの形にする（出来事の形に、セッションの名を足した物）。
pub fn event_row(item: search::EventItem) -> Result<EventRow, String> {
    let e = event(item.event)?;
    Ok(EventRow {
        id: e.id,
        session_id: e.session_id,
        session_name: item.session_name,
        r#type: e.r#type,
        detail: e.detail,
        sent_at: e.sent_at,
        received_at: e.received_at,
        clock_skew: e.clock_skew,
    })
}
