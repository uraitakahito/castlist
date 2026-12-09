//! ListWork: 仕事の出来事の行を、アクターをまたいで読む（まだ形だけ）。
use std::sync::Arc;

use castlist_sdk::error::{InternalError, ListWorkError};
use castlist_sdk::input::ListWorkInput;
use castlist_sdk::output::ListWorkOutput;

use crate::db::Db;
use crate::i18n::text;

pub async fn list_work(
    _db: Arc<Db>,
    _input: ListWorkInput,
) -> Result<ListWorkOutput, ListWorkError> {
    Err(InternalError {
        message: text("internal"),
    }
    .into())
}
