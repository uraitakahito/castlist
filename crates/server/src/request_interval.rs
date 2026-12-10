//! PutRequestInterval: リクエストの間隔と cache の行を 1 行足す。値の形（数は 0 以上・結果は hit か miss・model の名）は定義（model/）が見てあるので、
//! ここでは DB に渡し、答えの形に直す。リクエストの時刻が先すぎないかは、受けた時刻を決める DB の所が見る。
use std::sync::Arc;

use castlist_sdk::error::PutRequestIntervalError;
use castlist_sdk::input::PutRequestIntervalInput;
use castlist_sdk::output::PutRequestIntervalOutput;

use crate::db::{Db, NewRequestInterval, Put, Ref};
use crate::errors::{Failure, PutFailure};
use crate::{datetime, stored_time};

const OPERATION: &str = "PutRequestInterval";

pub async fn put_request_interval(
    db: Arc<Db>,
    input: PutRequestIntervalInput,
) -> Result<PutRequestIntervalOutput, PutRequestIntervalError> {
    Ok(put(&db, input).await?)
}

async fn put(
    db: &Db,
    input: PutRequestIntervalInput,
) -> Result<PutRequestIntervalOutput, PutFailure> {
    let sent_at = crate::sent_time(&input.sent_at).map_err(PutFailure::Invalid)?;
    let at = stored_time("at", &input.at).map_err(PutFailure::Invalid)?;
    let put = db
        .put_request_interval(
            &input.interval_id,
            &NewRequestInterval {
                issuer: &input.issuer,
                by: &Ref::parse(&input.by),
                at: &at,
                model: &input.model,
                agent: input.agent.as_deref(),
                interval_ms: input.interval_ms,
                context_tokens: input.context_tokens,
                cache_read_tokens: input.cache_read_tokens,
                cache_write_5m_tokens: input.cache_write5m_tokens,
                cache_write_1h_tokens: input.cache_write1h_tokens,
                result: &input.result,
                after_compaction: input.after_compaction,
                write_cost_micro_usd: input.write_cost_micro_usd,
                sent_at,
            },
        )
        .await
        .map_err(|e| PutFailure::write(OPERATION, e))?;
    let (g, status) = match put {
        Put::Created(row) => (row, 201),
        Put::Same(row) => (row, 200),
    };
    let data = |e: String| Failure::data(OPERATION, &e);
    Ok(PutRequestIntervalOutput {
        at: datetime(&g.at).map_err(data)?,
        sent_at: datetime(&g.sent_at).map_err(data)?,
        received_at: datetime(&g.received_at).map_err(data)?,
        id: g.id,
        session_id: g.actor_id.clone(),
        actor_id: g.actor_id,
        issuer: g.issuer,
        model: g.model,
        agent: g.agent,
        interval_ms: g.interval_ms,
        context_tokens: g.context_tokens,
        cache_read_tokens: g.cache_read_tokens,
        cache_write5m_tokens: g.cache_write_5m_tokens,
        cache_write1h_tokens: g.cache_write_1h_tokens,
        result: g.result,
        after_compaction: g.after_compaction,
        write_cost_micro_usd: g.write_cost_micro_usd,
        clock_skew: g.clock_skew,
        status,
    })
}
