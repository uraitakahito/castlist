//! ListSessions: セッションを条件で探す（監査の検索）。値の形は定義（model/）が見てあるので、ここでは組み合わせとページの印を見る。
use std::sync::Arc;

use castlist_sdk::error::{ListSessionsError, ValidationException};
use castlist_sdk::input::ListSessionsInput;
use castlist_sdk::output::ListSessionsOutput;

use crate::db::{self, Db, Ref};
use crate::errors::Failure;
use crate::i18n::text;
use crate::search::{LIMIT, Page, SessionItem, SessionQuery, Sort};
use crate::token::Search;
use crate::{datetime, only_true, rows, stored_time, token};

const OPERATION: &str = "ListSessions";

/// ページの印の頭（ほかの検索の印と分ける）。前の名「アクター」の頃の字のまま（呼ぶ側が印の頭を照らしているので替えない）。
const TOKEN_KIND: &str = "actors";

fn invalid(message: impl Into<String>) -> ListSessionsError {
    ValidationException {
        message: message.into(),
        field_list: None,
    }
    .into()
}

pub async fn list_sessions(
    db: Arc<Db>,
    input: ListSessionsInput,
) -> Result<ListSessionsOutput, ListSessionsError> {
    let as_of = db::now();
    let query = query(input, &as_of)?;
    if !query.narrowed() {
        return Err(invalid(text("sessions-need-filter")));
    }
    let page = db
        .search_sessions(&query)
        .await
        .map_err(|e| Failure::db(OPERATION, e))?;
    let next_token = next_token(&query, &page);
    Ok(ListSessionsOutput {
        as_of: datetime(&as_of).map_err(|e| Failure::data(OPERATION, &e))?,
        sessions: page
            .rows
            .into_iter()
            .map(|a| rows::session_row(a).map_err(|e| Failure::data(OPERATION, &e)))
            .collect::<Result<_, _>>()?,
        next_token,
    })
}

/// 引数を探す条件にする。`as_of` は `at` の無い `binding` の時刻。
fn query(input: ListSessionsInput, as_of: &str) -> Result<SessionQuery, ListSessionsError> {
    let time = |name: &str, t: Option<&aws_smithy_types::DateTime>| {
        t.map(|t| stored_time(name, t)).transpose().map_err(invalid)
    };
    let at = time("at", input.at.as_ref())?;
    let binding = match (&input.binding, at) {
        (Some(b), at) => Some((Ref::parse(b), at.unwrap_or_else(|| as_of.to_owned()))),
        (None, Some(_)) => {
            return Err(invalid(text("sessions-at-needs-binding")));
        }
        (None, None) => None,
    };
    let skewed = only_true("skewed", input.skewed).map_err(invalid)?;
    let sort = match input.sort.as_deref() {
        Some("exited") => Sort::Exited,
        _ => Sort::Entered,
    };
    let desc = input.order.as_deref() == Some("desc");
    let after = input
        .next_token
        .as_deref()
        .map(|t| after(t, sort, desc))
        .transpose()?;
    Ok(SessionQuery {
        labels: input
            .label
            .unwrap_or_default()
            .iter()
            .map(|l| {
                let r = Ref::parse(l);
                (r.kind, r.value)
            })
            .collect(),
        binding,
        active_from: time("activeFrom", input.active_from.as_ref())?,
        active_to: time("activeTo", input.active_to.as_ref())?,
        kind: input.kind,
        model: input.model,
        effort: input.effort,
        active: input.active,
        launched_by: input.launched_by,
        skewed,
        ids: None,
        sort,
        desc,
        after,
        limit: Some(input.max_results.map_or(LIMIT, i64::from)),
        include_wait: input
            .include
            .as_ref()
            .is_some_and(|names| names.iter().any(|n| n == "wait")),
    })
}

fn sort_name(sort: Sort) -> &'static str {
    match sort {
        Sort::Entered => "entered",
        Sort::Exited => "exited",
    }
}

fn order_name(desc: bool) -> &'static str {
    if desc { "desc" } else { "asc" }
}

/// 次のページの印（終わりなら無い）: 種類・sort・order・最後の行の並べる値と seq。ほかの条件は結ばない（0.4.x の server と同じ）。
fn next_token(query: &SessionQuery, page: &Page<SessionItem>) -> Option<String> {
    page.more.then(|| page.rows.last()).flatten().map(|last| {
        token::encode(&[
            TOKEN_KIND,
            sort_name(query.sort),
            order_name(query.desc),
            &last.sort_key,
            &last.seq.to_string(),
        ])
    })
}

/// ページの印を読む（前のページの最後の並べる値と seq）。崩れた物・ほかの検索の物・sort か order の違う物は 400。
fn after(token: &str, sort: Sort, desc: bool) -> Result<(String, i64), ListSessionsError> {
    let parts = token::read(token, TOKEN_KIND, 5, Search::Sessions).map_err(invalid)?;
    let [_, token_sort, token_order, value, seq] = &parts[..] else {
        return Err(invalid(token::broken()));
    };
    if token_sort != sort_name(sort) || token_order != order_name(desc) {
        return Err(invalid(text("sessions-token-other-order")));
    }
    let seq = seq.parse().map_err(|_| invalid(token::broken()))?;
    Ok((value.clone(), seq))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_reads_back_and_a_broken_or_other_one_is_refused() {
        let page = Page {
            rows: vec![SessionItem {
                seq: 7,
                id: "a".into(),
                name: "se.1".into(),
                kind: "ai".into(),
                issuer: "tpm".into(),
                sent_at: String::new(),
                received_at: String::new(),
                clock_skew: false,
                labels: Default::default(),
                first_entered_at: None,
                last_exited_at: None,
                last_exit_type: None,
                present: false,
                inferred: false,
                presence: None,
                skewed: false,
                model: None,
                effort: None,
                cli: None,
                external_key: None,
                sort_key: "2026-11-22T00:00:00.000Z".into(),
                wait: None,
                last_active_at: None,
            }],
            more: true,
        };
        let query = SessionQuery {
            sort: Sort::Exited,
            desc: true,
            ..SessionQuery::default()
        };
        let token = next_token(&query, &page).unwrap();
        assert_eq!(
            after(&token, Sort::Exited, true).ok(),
            Some(("2026-11-22T00:00:00.000Z".to_owned(), 7))
        );
        assert!(after(&token, Sort::Entered, true).is_err());
        assert!(after(&token, Sort::Exited, false).is_err());
        assert!(after("zz", Sort::Entered, false).is_err());
        assert!(after("abc", Sort::Entered, false).is_err());
        assert!(after("ff", Sort::Entered, false).is_err());
        assert!(
            next_token(
                &query,
                &Page {
                    rows: page.rows.clone(),
                    more: false
                }
            )
            .is_none()
        );
    }
}
