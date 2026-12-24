//! PutUsage: セッションのトークンの使用量を 1 行足す。値の形（名・0 以上の数・段は 0〜40）は定義（model/）が見てあるので、
//! ここでは区間（同じ UTC の時の内）と段の並び（同じ段は 1 度だけ・和が行の数と合う）と額の内訳（5 つみな在るか、みな無い・
//! 和が行の額と合う）と長い入力の割増（数と額は 2 つとも在るか無いか・行の数と額を越えない・境は数と一緒）を見て DB に渡し、答えの形に直す。
use std::collections::HashSet;
use std::sync::Arc;

use castlist_sdk::error::PutUsageError;
use castlist_sdk::input::PutUsageInput;
use castlist_sdk::model::UsageBucket;
use castlist_sdk::output::PutUsageOutput;

use crate::db::{Bucket, CostParts, Db, LongInput, NewUsage, Put, Ref};
use crate::errors::{Failure, PutFailure};
use crate::i18n::text_with;
use crate::{rows, stored_time};

const OPERATION: &str = "PutUsage";

/// DB に残す時刻の字（`2026-11-24T10:05:00.000Z`）のうち、年月日と時までの長さ。
const HOUR: usize = "2026-11-24T10".len();

pub async fn put_usage(db: Arc<Db>, input: PutUsageInput) -> Result<PutUsageOutput, PutUsageError> {
    Ok(put(&db, input).await?)
}

async fn put(db: &Db, input: PutUsageInput) -> Result<PutUsageOutput, PutFailure> {
    let sent_at = crate::sent_time(&input.sent_at).map_err(PutFailure::Invalid)?;
    let (from_at, to_at) = span(&input).map_err(PutFailure::Invalid)?;
    let buckets = buckets(&input).map_err(PutFailure::Invalid)?;
    let cost_parts = cost_parts(&input).map_err(PutFailure::Invalid)?;
    let long = long_input(&input).map_err(PutFailure::Invalid)?;
    let put = db
        .put_usage(
            &input.usage_id,
            &NewUsage {
                issuer: &input.issuer,
                by: &Ref::parse(&input.by),
                model: &input.model,
                agent: input.agent.as_deref(),
                effort: input.effort.as_deref(),
                speed: &input.speed,
                service_tier: &input.service_tier,
                from_at: &from_at,
                to_at: &to_at,
                api_request_count: input.api_request_count,
                input_tokens: input.input_tokens,
                output_tokens: input.output_tokens,
                cache_read_tokens: input.cache_read_tokens,
                cache_write_5m_tokens: input.cache_write5m_tokens,
                cache_write_1h_tokens: input.cache_write1h_tokens,
                web_search_requests: input.web_search_requests,
                web_fetch_requests: input.web_fetch_requests,
                cost_micro_usd: input.cost_micro_usd,
                cost_parts,
                peak_total_input_tokens: input.peak_total_input_tokens,
                buckets: &buckets,
                sent_at,
                long,
            },
        )
        .await
        .map_err(|e| PutFailure::write(OPERATION, e))?;
    let (row, status) = match put {
        Put::Created(row) => (row, 201),
        Put::Same(row) => (row, 200),
    };
    let u = rows::usage(row).map_err(|e| Failure::data(OPERATION, &e))?;
    Ok(PutUsageOutput {
        id: u.id,
        session_id: u.session_id,
        model: u.model,
        agent: u.agent,
        speed: u.speed,
        service_tier: u.service_tier,
        from_at: u.from_at,
        to_at: u.to_at,
        api_request_count: u.api_request_count,
        input_tokens: u.input_tokens,
        output_tokens: u.output_tokens,
        cache_read_tokens: u.cache_read_tokens,
        cache_write5m_tokens: u.cache_write5m_tokens,
        cache_write1h_tokens: u.cache_write1h_tokens,
        web_search_requests: u.web_search_requests,
        web_fetch_requests: u.web_fetch_requests,
        cost_micro_usd: u.cost_micro_usd,
        input_cost_micro_usd: u.input_cost_micro_usd,
        output_cost_micro_usd: u.output_cost_micro_usd,
        cache_read_cost_micro_usd: u.cache_read_cost_micro_usd,
        cache_write5m_cost_micro_usd: u.cache_write5m_cost_micro_usd,
        cache_write1h_cost_micro_usd: u.cache_write1h_cost_micro_usd,
        peak_total_input_tokens: u.peak_total_input_tokens,
        total_input_tokens: u.total_input_tokens,
        buckets: u.buckets,
        sent_at: u.sent_at,
        received_at: u.received_at,
        clock_skew: u.clock_skew,
        effort: u.effort,
        long_request_count: u.long_request_count,
        long_extra_cost_micro_usd: u.long_extra_cost_micro_usd,
        long_threshold_tokens: u.long_threshold_tokens,
        status,
    })
}

/// 長い入力の割増。数と額が 2 つとも無ければ無い（境だけの物は、その訳）。一方だけの物・数が行の apiRequestCount を越える物・
/// 額が行の costMicroUsd を越える物・数が 0 なのに額が 0 でない物・数が 1 以上なのに境の無い物は、その訳。
fn long_input(input: &PutUsageInput) -> Result<Option<LongInput>, String> {
    let (count, extra) = match (input.long_request_count, input.long_extra_cost_micro_usd) {
        (Some(count), Some(extra)) => (count, extra),
        (None, None) => {
            if input.long_threshold_tokens.is_some() {
                return Err(text_with("usage-long-threshold-alone", &[]));
            }
            return Ok(None);
        }
        (Some(_), None) => {
            return Err(text_with(
                "usage-long-partial",
                &[("missing", &"longExtraCostMicroUsd")],
            ));
        }
        (None, Some(_)) => {
            return Err(text_with(
                "usage-long-partial",
                &[("missing", &"longRequestCount")],
            ));
        }
    };
    if count > input.api_request_count {
        return Err(text_with(
            "usage-long-over-row",
            &[
                ("name", &"longRequestCount"),
                ("value", &count),
                ("rowName", &"apiRequestCount"),
                ("row", &input.api_request_count),
            ],
        ));
    }
    if extra > input.cost_micro_usd {
        return Err(text_with(
            "usage-long-over-row",
            &[
                ("name", &"longExtraCostMicroUsd"),
                ("value", &extra),
                ("rowName", &"costMicroUsd"),
                ("row", &input.cost_micro_usd),
            ],
        ));
    }
    if count == 0 && extra != 0 {
        return Err(text_with(
            "usage-long-extra-without-count",
            &[("extra", &extra)],
        ));
    }
    if count > 0 && input.long_threshold_tokens.is_none() {
        return Err(text_with(
            "usage-long-threshold-missing",
            &[("count", &count)],
        ));
    }
    Ok(Some(LongInput {
        request_count: count,
        extra_cost_micro_usd: extra,
        threshold_tokens: input.long_threshold_tokens,
    }))
}

/// 区間の始めと終わりを、DB に残す字（UTC・ミリ秒まで・24 字。字の順が時刻の順）にする。始めが終わりより後の物と、
/// 同じ UTC の時（年月日と時が同じ）の内でない物は、その訳。
fn span(input: &PutUsageInput) -> Result<(String, String), String> {
    let from_at = stored_time("fromAt", &input.from_at)?;
    let to_at = stored_time("toAt", &input.to_at)?;
    if from_at > to_at {
        return Err(text_with(
            "usage-from-after-to",
            &[("fromAt", &from_at), ("toAt", &to_at)],
        ));
    }
    if from_at[..HOUR] != to_at[..HOUR] {
        return Err(text_with(
            "usage-not-same-hour",
            &[("fromAt", &from_at), ("toAt", &to_at)],
        ));
    }
    Ok((from_at, to_at))
}

/// 段の並びを bucket の順にする。同じ段が 2 つある物と、和が行の apiRequestCount・costMicroUsd と合わない物は、その訳。
fn buckets(input: &PutUsageInput) -> Result<Vec<Bucket>, String> {
    let mut seen = HashSet::new();
    if let Some(twice) = input.buckets.iter().find(|b| !seen.insert(b.bucket)) {
        return Err(text_with(
            "usage-bucket-twice",
            &[("bucket", &twice.bucket)],
        ));
    }
    let sum = |f: fn(&UsageBucket) -> i64| -> i128 {
        input.buckets.iter().map(|b| i128::from(f(b))).sum()
    };
    for (name, sum, row) in [
        (
            "apiRequestCount",
            sum(|b| b.api_request_count),
            input.api_request_count,
        ),
        (
            "costMicroUsd",
            sum(|b| b.cost_micro_usd),
            input.cost_micro_usd,
        ),
    ] {
        if sum != i128::from(row) {
            return Err(text_with(
                "usage-bucket-sum",
                &[("name", &name), ("sum", &sum), ("row", &row)],
            ));
        }
    }
    let mut buckets: Vec<Bucket> = input
        .buckets
        .iter()
        .map(|b| Bucket {
            bucket: i64::from(b.bucket),
            api_request_count: b.api_request_count,
            cost_micro_usd: b.cost_micro_usd,
        })
        .collect();
    buckets.sort_by_key(|b| b.bucket);
    Ok(buckets)
}

/// 額の内訳。5 つみな無ければ無い。一部だけの物と、和が行の costMicroUsd と合わない物は、その訳。
fn cost_parts(input: &PutUsageInput) -> Result<Option<CostParts>, String> {
    let parts = [
        ("inputCostMicroUsd", input.input_cost_micro_usd),
        ("outputCostMicroUsd", input.output_cost_micro_usd),
        ("cacheReadCostMicroUsd", input.cache_read_cost_micro_usd),
        (
            "cacheWrite5mCostMicroUsd",
            input.cache_write5m_cost_micro_usd,
        ),
        (
            "cacheWrite1hCostMicroUsd",
            input.cache_write1h_cost_micro_usd,
        ),
    ];
    let [Some(i), Some(o), Some(r), Some(w5), Some(w1)] = parts.map(|(_, v)| v) else {
        if parts.iter().all(|(_, v)| v.is_none()) {
            return Ok(None);
        }
        let missing: Vec<&str> = parts
            .iter()
            .filter(|(_, v)| v.is_none())
            .map(|(name, _)| *name)
            .collect();
        return Err(text_with(
            "usage-cost-parts-partial",
            &[("missing", &missing.join(", "))],
        ));
    };
    let sum: i128 = [i, o, r, w5, w1].into_iter().map(i128::from).sum();
    if sum != i128::from(input.cost_micro_usd) {
        return Err(text_with(
            "usage-cost-parts-sum",
            &[("sum", &sum), ("row", &input.cost_micro_usd)],
        ));
    }
    Ok(Some(CostParts {
        input: i,
        output: o,
        cache_read: r,
        cache_write_5m: w5,
        cache_write_1h: w1,
    }))
}
