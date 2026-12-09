//! PutCacheGap: 取り置きの間を 1 行足す。値の形（数は 0 以上・結果は hit か miss・model の名）は定義（model/）が見てあるので、
//! ここでは DB に渡し、答えの形に直す。要求の時刻が先すぎないかは、受けた時刻を決める DB の所が見る。
use std::sync::Arc;

use castlist_sdk::error::PutCacheGapError;
use castlist_sdk::input::PutCacheGapInput;
use castlist_sdk::output::PutCacheGapOutput;

use crate::db::{Db, NewCacheGap, Put, Ref};
use crate::errors::{Failure, PutFailure};
use crate::{datetime, stored_time};

const OPERATION: &str = "PutCacheGap";

pub async fn put_cache_gap(
    db: Arc<Db>,
    input: PutCacheGapInput,
) -> Result<PutCacheGapOutput, PutCacheGapError> {
    Ok(put(&db, input).await?)
}

async fn put(db: &Db, input: PutCacheGapInput) -> Result<PutCacheGapOutput, PutFailure> {
    let sent_at = crate::sent_time(&input.sent_at).map_err(PutFailure::Invalid)?;
    let at = stored_time("at", &input.at).map_err(PutFailure::Invalid)?;
    let put = db
        .put_cache_gap(
            &input.gap_id,
            &NewCacheGap {
                issuer: &input.issuer,
                by: &Ref::parse(&input.by),
                at: &at,
                model: &input.model,
                agent: input.agent.as_deref(),
                gap_ms: input.gap_ms,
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
    Ok(PutCacheGapOutput {
        at: datetime(&g.at).map_err(data)?,
        sent_at: datetime(&g.sent_at).map_err(data)?,
        received_at: datetime(&g.received_at).map_err(data)?,
        id: g.id,
        actor_id: g.actor_id,
        issuer: g.issuer,
        model: g.model,
        agent: g.agent,
        gap_ms: g.gap_ms,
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
