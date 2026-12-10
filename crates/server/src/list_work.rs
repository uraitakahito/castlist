//! ListWork: 仕事の出来事の行を、セッションをまたいで読む。値の形（時刻・`鍵:値`・ActorId・種類）と、from と to が在ることは
//! 定義（model/）が見てあるので、ここでは窓の長さと頁の印を見る。集計はしない（まとめるのは呼ぶ側）。
use std::sync::Arc;

use castlist_sdk::error::{ListWorkError, ValidationException};
use castlist_sdk::input::ListWorkInput;
use castlist_sdk::output::ListWorkOutput;

use crate::db::{self, Db, Ref};
use crate::errors::Failure;
use crate::i18n::text;
use crate::search::{LIMIT, WorkQuery};
use crate::token::Search;
use crate::{datetime, rows, stored_time, token};

const OPERATION: &str = "ListWork";

/// 頁の印の頭（ほかの検索の印と分ける）。
const TOKEN_KIND: &str = "work";

/// 窓（`to - from`）の上限。
const MAX_WINDOW: time::Duration = time::Duration::days(31);

fn invalid(message: impl Into<String>) -> ListWorkError {
    ValidationException {
        message: message.into(),
        field_list: None,
    }
    .into()
}

pub async fn list_work(db: Arc<Db>, input: ListWorkInput) -> Result<ListWorkOutput, ListWorkError> {
    let as_of = db::now();
    let query = query(input)?;
    let found = db
        .search_work(&query)
        .await
        .map_err(|e| Failure::db(OPERATION, e))?;
    let next_token = found
        .page
        .more
        .then(|| found.page.rows.last())
        .flatten()
        .map(|last| token::seq_token(TOKEN_KIND, last.seq));
    let data = |e: String| Failure::data(OPERATION, &e);
    Ok(ListWorkOutput {
        as_of: datetime(&as_of).map_err(data)?,
        work: found
            .page
            .rows
            .into_iter()
            .map(|w| rows::work(w).map_err(data))
            .collect::<Result<_, _>>()?,
        sessions: found
            .actors
            .iter()
            .cloned()
            .map(rows::work_session)
            .collect(),
        actors: found.actors.into_iter().map(rows::work_actor).collect(),
        next_token,
    })
}

/// 引数を探す条件にする。
fn query(input: ListWorkInput) -> Result<WorkQuery, ListWorkError> {
    if input.to.as_nanos() - input.from.as_nanos() > MAX_WINDOW.whole_nanoseconds() {
        return Err(invalid(text("work-span-too-long")));
    }
    Ok(WorkQuery {
        from: stored_time("from", &input.from).map_err(invalid)?,
        to: stored_time("to", &input.to).map_err(invalid)?,
        labels: input
            .label
            .unwrap_or_default()
            .iter()
            .map(|l| {
                let r = Ref::parse(l);
                (r.kind, r.value)
            })
            .collect(),
        actor: crate::same_query("actorId", input.actor_id, "sessionId", input.session_id)
            .map_err(invalid)?,
        kind: input.kind,
        after: input
            .next_token
            .as_deref()
            .map(|t| token::seq_after(t, TOKEN_KIND, Search::Work))
            .transpose()
            .map_err(invalid)?
            .unwrap_or(0),
        limit: input.max_results.map_or(LIMIT, i64::from),
    })
}
