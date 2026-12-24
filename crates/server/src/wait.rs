//! PutWait: メンバーの待ちを 1 行足す（t-5f7p）。値の形（種類の字・n は 1 から・字は 1〜256 字で制御文字なし）は定義（model/）が
//! 見てあるので、ここでは時刻を DB の字に直して DB に渡し、答えの形に直す。替えた時刻は先でも断らない（送り直しは長く遅れて届く）。
use std::sync::Arc;

use castlist_sdk::error::PutWaitError;
use castlist_sdk::input::PutWaitInput;
use castlist_sdk::output::PutWaitOutput;

use crate::db::{Db, NewWait, Put, Ref};
use crate::errors::{Failure, PutFailure};
use crate::{rows, stored_time};

const OPERATION: &str = "PutWait";

pub async fn put_wait(db: Arc<Db>, input: PutWaitInput) -> Result<PutWaitOutput, PutWaitError> {
    Ok(put(&db, input).await?)
}

async fn put(db: &Db, input: PutWaitInput) -> Result<PutWaitOutput, PutFailure> {
    let sent_at = crate::sent_time(&input.sent_at).map_err(PutFailure::Invalid)?;
    let changed_at = stored_time("changedAt", &input.changed_at).map_err(PutFailure::Invalid)?;
    let put = db
        .put_wait(
            &input.wait_id,
            &NewWait {
                issuer: &input.issuer,
                by: &Ref::parse(&input.by),
                n: input.n,
                kind: &input.kind,
                text: input.text.as_deref(),
                hand: input.hand,
                changed_at: &changed_at,
                sent_at,
            },
        )
        .await
        .map_err(|e| PutFailure::write(OPERATION, e))?;
    let (row, status) = match put {
        Put::Created(row) => (row, 201),
        Put::Same(row) => (row, 200),
    };
    let w = rows::wait(row).map_err(|e| Failure::data(OPERATION, &e))?;
    Ok(PutWaitOutput {
        id: w.row.id,
        session_id: w.row.session_id,
        issuer: w.row.issuer,
        n: i32::try_from(w.row.n).map_err(|e| Failure::data(OPERATION, &e.to_string()))?,
        kind: w.row.kind,
        text: w.row.text,
        hand: w.row.hand,
        changed_at: w.changed_at,
        sent_at: w.sent_at,
        received_at: w.received_at,
        clock_skew: w.row.clock_skew,
        status,
    })
}
