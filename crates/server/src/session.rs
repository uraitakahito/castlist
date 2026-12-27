//! GetSession: 1 つのセッションの全部。DB の行を、答えの形に直す。
use std::sync::Arc;

use castlist_sdk::error::{GetSessionError, NotFound};
use castlist_sdk::input::GetSessionInput;
use castlist_sdk::model::{Event, Link, SessionBinding, Setting};
use castlist_sdk::output::GetSessionOutput;

use crate::db::{self, Db};
use crate::errors::Failure;
use crate::i18n::text_with;
use crate::rows;

const OPERATION: &str = "GetSession";

/// DB の字の時刻を、答えの時刻にする（読めなければ中の失敗）。
fn datetime(s: &str) -> Result<aws_smithy_types::DateTime, Failure> {
    crate::datetime(s).map_err(|e| Failure::data(OPERATION, &e))
}

pub async fn get_session(
    db: Arc<Db>,
    input: GetSessionInput,
) -> Result<GetSessionOutput, GetSessionError> {
    let as_of = datetime(&db::now())?;
    let Some(detail) = db
        .session(&input.session_id)
        .await
        .map_err(|e| Failure::db(OPERATION, e))?
    else {
        return Err(NotFound {
            message: text_with("session-not-found", &[("id", &input.session_id)]),
        }
        .into());
    };
    let session = detail.session;
    Ok(GetSessionOutput {
        sent_at: datetime(&session.sent_at)?,
        received_at: datetime(&session.received_at)?,
        id: session.id,
        name: session.name,
        kind: session.kind,
        issuer: session.issuer,
        clock_skew: session.clock_skew,
        labels: detail.labels.into_iter().collect(),
        bindings: bindings(detail.bindings)?,
        current_bindings: bindings(detail.current_bindings)?,
        events: detail
            .events
            .into_iter()
            .map(event)
            .collect::<Result<_, _>>()?,
        settings: detail
            .settings
            .into_iter()
            .map(setting)
            .collect::<Result<_, _>>()?,
        current_settings: detail.current_settings.map(setting).transpose()?,
        links_in: links(detail.links_in)?,
        links_out: links(detail.links_out)?,
        state: rows::state(detail.state).map_err(|e| Failure::data(OPERATION, &e))?,
        as_of,
        cli: session.cli,
        external_key: session.external_key,
    })
}

fn bindings(rows: Vec<db::Binding>) -> Result<Vec<SessionBinding>, Failure> {
    rows.into_iter()
        .map(|b| {
            Ok(SessionBinding {
                sent_at: datetime(&b.sent_at)?,
                received_at: datetime(&b.received_at)?,
                issuer: b.issuer,
                r#type: b.kind,
                value: b.value,
                is_key: b.is_key,
            })
        })
        .collect()
}

fn event(e: db::Event) -> Result<Event, Failure> {
    rows::event(e).map_err(|e| Failure::data(OPERATION, &e))
}

fn setting(s: db::Setting) -> Result<Setting, Failure> {
    rows::setting(s).map_err(|e| Failure::data(OPERATION, &e))
}

fn links(rows: Vec<db::Link>) -> Result<Vec<Link>, Failure> {
    rows.into_iter()
        .map(|l| rows::link(l).map_err(|e| Failure::data(OPERATION, &e)))
        .collect()
}
