//! PutWait: メンバーの待ちを 1 行足す（t-5f7p）。まだ作っていない（試験を先に書く）。
use std::sync::Arc;

use castlist_sdk::error::PutWaitError;
use castlist_sdk::input::PutWaitInput;
use castlist_sdk::output::PutWaitOutput;

use crate::db::Db;
use crate::errors::PutFailure;

pub async fn put_wait(_db: Arc<Db>, _input: PutWaitInput) -> Result<PutWaitOutput, PutWaitError> {
    Err(PutFailure::Invalid("PutWait is not implemented yet".to_owned()).into())
}
