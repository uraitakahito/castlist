//! PutWork: 仕事の出来事を 1 行足す（まだ形だけ）。
use std::sync::Arc;

use castlist_sdk::error::{InternalError, PutWorkError};
use castlist_sdk::input::PutWorkInput;
use castlist_sdk::output::PutWorkOutput;

use crate::db::Db;
use crate::i18n::text;

pub async fn put_work(_db: Arc<Db>, _input: PutWorkInput) -> Result<PutWorkOutput, PutWorkError> {
    Err(InternalError {
        message: text("internal"),
    }
    .into())
}
