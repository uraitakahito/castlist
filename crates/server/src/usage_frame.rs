//! GetUsageFrame: 使用量・出来事・仕事の表を、hexascope の受け渡しの形（`hexascope/1` の frame）で読む。
use std::sync::Arc;

use castlist_sdk::error::GetUsageFrameError;
use castlist_sdk::input::GetUsageFrameInput;
use castlist_sdk::model::FrameSource;
use castlist_sdk::output::GetUsageFrameOutput;
use serde_json::json;

use crate::db::{self, Db};
use crate::errors::Failure;
use crate::rows::document;

const OPERATION: &str = "GetUsageFrame";

pub async fn get_usage_frame(
    _db: Arc<Db>,
    input: GetUsageFrameInput,
) -> Result<GetUsageFrameOutput, GetUsageFrameError> {
    let as_of = db::now();
    Ok(GetUsageFrameOutput {
        protocol: "hexascope/1".to_owned(),
        source: FrameSource {
            name: "castlist".to_owned(),
            title: None,
        },
        table: "usage".to_owned(),
        from: input.from,
        to: input.to,
        as_of: crate::datetime(&as_of).map_err(|e| Failure::data(OPERATION, &e))?,
        fields: Vec::new(),
        values: Vec::new(),
        next: None,
        truncated: false,
        hints: document(json!({})),
    })
}
