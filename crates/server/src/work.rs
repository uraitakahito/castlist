//! PutWork: 仕事の出来事を 1 行足す。値の形（種類・答え・先の種類・件の種類の字、round は 1 以上、印は 1〜32 個）は
//! 定義（model/）が見てあるので、ここでは種類ごとの欄の決まり（要る欄・付けない欄・targetKind は target と一緒に）を見て
//! DB に渡し、答えの形に直す。起きた時刻が先すぎないかは、受けた時刻を決める DB の所が見る。
use std::sync::Arc;

use castlist_sdk::error::PutWorkError;
use castlist_sdk::input::PutWorkInput;
use castlist_sdk::output::PutWorkOutput;

use crate::db::{Db, NewWork, Put, Ref};
use crate::errors::{Failure, PutFailure};
use crate::i18n::{text, text_with};
use crate::{rows, stored_time};

const OPERATION: &str = "PutWork";

pub async fn put_work(db: Arc<Db>, input: PutWorkInput) -> Result<PutWorkOutput, PutWorkError> {
    Ok(put(&db, input).await?)
}

async fn put(db: &Db, input: PutWorkInput) -> Result<PutWorkOutput, PutFailure> {
    let sent_at = crate::sent_time(&input.sent_at).map_err(PutFailure::Invalid)?;
    let occurred_at = stored_time("occurredAt", &input.occurred_at).map_err(PutFailure::Invalid)?;
    fields(&input).map_err(PutFailure::Invalid)?;
    let put = db
        .put_work(
            &input.work_id,
            &NewWork {
                issuer: &input.issuer,
                by: &Ref::parse(&input.by),
                kind: &input.kind,
                occurred_at: &occurred_at,
                key: &input.key,
                verdict: input.verdict.as_deref(),
                round: input.round,
                light: input.light,
                target: input.target.as_deref(),
                target_kind: input.target_kind.as_deref(),
                incident_type: input.incident_type.as_deref(),
                tags: input.tags.as_deref(),
                sent_at,
            },
        )
        .await
        .map_err(|e| PutFailure::write(OPERATION, e))?;
    let (row, status) = match put {
        Put::Created(row) => (row, 201),
        Put::Same(row) => (row, 200),
    };
    let w = rows::work(row).map_err(|e| Failure::data(OPERATION, &e))?;
    Ok(PutWorkOutput {
        id: w.id,
        session_id: w.actor_id.clone(),
        actor_id: w.actor_id,
        issuer: w.issuer,
        kind: w.kind,
        occurred_at: w.occurred_at,
        key: w.key,
        verdict: w.verdict,
        round: w.round,
        light: w.light,
        target: w.target,
        target_kind: w.target_kind,
        incident_type: w.incident_type,
        tags: w.tags,
        sent_at: w.sent_at,
        received_at: w.received_at,
        clock_skew: w.clock_skew,
        status,
    })
}

/// 種類ごとの欄の決まり。外れれば、その訳（欄の名を入れる）。
/// - `verdict` は review に要り、ほかには付けない。`incidentType` は incident に要り、ほかには付けない。
/// - `round`・`light` は review だけ、`target` は review・merged だけ、`tags` は incident だけ。
/// - `targetKind` は `target` と一緒にだけ。
fn fields(input: &PutWorkInput) -> Result<(), String> {
    let kind = input.kind.as_str();
    // 欄の名・在るか・付けてよい種類・その種類で要るか。
    let rules: [(&str, bool, &[&str], bool); 6] = [
        ("verdict", input.verdict.is_some(), &["review"], true),
        ("round", input.round.is_some(), &["review"], false),
        ("light", input.light.is_some(), &["review"], false),
        (
            "target",
            input.target.is_some(),
            &["review", "merged"],
            false,
        ),
        (
            "incidentType",
            input.incident_type.is_some(),
            &["incident"],
            true,
        ),
        ("tags", input.tags.is_some(), &["incident"], false),
    ];
    for (field, present, allowed, required) in rules {
        let fits = allowed.contains(&kind);
        if present && !fits {
            return Err(text_with(
                "work-field-not-allowed",
                &[
                    ("field", &field),
                    ("allowed", &allowed.join(", ")),
                    ("kind", &kind),
                ],
            ));
        }
        if required && fits && !present {
            return Err(text_with(
                "work-field-required",
                &[("kind", &kind), ("field", &field)],
            ));
        }
    }
    if input.target_kind.is_some() && input.target.is_none() {
        return Err(text("work-target-kind-without-target"));
    }
    Ok(())
}
