//! ResolveSessions: 鍵の付随する id から、出し手の中のセッションを引く。参照の形は定義（SessionRef）が見てある。
use std::sync::Arc;

use castlist_sdk::error::ResolveSessionsError;
use castlist_sdk::input::ResolveSessionsInput;
use castlist_sdk::model::{SessionResolution, SessionSummary};
use castlist_sdk::output::ResolveSessionsOutput;

use crate::datetime;
use crate::db::{self, Db, Ref};
use crate::errors::Failure;

const OPERATION: &str = "ResolveSessions";

pub async fn resolve_sessions(
    db: Arc<Db>,
    input: ResolveSessionsInput,
) -> Result<ResolveSessionsOutput, ResolveSessionsError> {
    let refs: Vec<Ref> = input.refs.iter().map(|r| Ref::parse(r)).collect();
    let as_of = datetime(&db::now()).map_err(|e| Failure::data(OPERATION, &e))?;
    let found = db
        .resolve(&input.issuer, &refs)
        .await
        .map_err(|e| Failure::db(OPERATION, e))?;
    Ok(ResolveSessionsOutput {
        as_of,
        results: input
            .refs
            .into_iter()
            .zip(found)
            .map(|(r, session)| SessionResolution {
                r#ref: r,
                session: session.map(|a| SessionSummary {
                    id: a.id,
                    name: a.name,
                    kind: a.kind,
                }),
            })
            .collect(),
    })
}
