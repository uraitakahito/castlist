//! セッションの名の操作（4.1.0。RegisterSession・GetSession・ListSessions・GetSessionLineage・ListSessionSettings・
//! GetSessionSettingAt・ResolveSessions）。中身は前の名（`actor`）の古い操作と同じなので、問いを古い形にして古い handler を呼び、
//! 答えを新しい形に写す。5.0.0 で古い操作を消す時に、古い handler の中身をここへ移す。
use std::sync::Arc;

use castlist_sdk::error::{
    GetActorError, GetActorSettingAtError, GetLineageError, GetSessionError,
    GetSessionLineageError, GetSessionSettingAtError, ListActorSettingsError, ListActorsError,
    ListSessionSettingsError, ListSessionsError, RegisterActorError, RegisterSessionError,
    ResolveActorsError, ResolveSessionsError,
};
use castlist_sdk::input::{
    GetActorInput, GetActorSettingAtInput, GetLineageInput, GetSessionInput,
    GetSessionLineageInput, GetSessionSettingAtInput, ListActorSettingsInput, ListActorsInput,
    ListSessionSettingsInput, ListSessionsInput, RegisterActorInput, RegisterSessionInput,
    ResolveActorsInput, ResolveSessionsInput,
};
use castlist_sdk::model::{
    ActorBinding, ActorRow, ActorState, ActorSummary, SessionBinding, SessionResolution,
    SessionRow, SessionState, SessionSummary,
};
use castlist_sdk::output::{
    GetSessionLineageOutput, GetSessionOutput, GetSessionSettingAtOutput,
    ListSessionSettingsOutput, ListSessionsOutput, RegisterSessionOutput, ResolveSessionsOutput,
};

use crate::db::Db;
use crate::{actor, actor_settings, lineage, list_actors, register, resolve};

/// 古い操作の誤りを、新しい操作の誤りにする（誤りの種類は同じ）。
macro_rules! same_errors {
    ($name:ident: $old:ident => $new:ident { $($variant:ident),* $(,)? }) => {
        fn $name(e: $old) -> $new {
            match e {
                $($old::$variant(x) => $new::$variant(x),)*
            }
        }
    };
}

same_errors!(register_error: RegisterActorError => RegisterSessionError {
    ValidationException, Unavailable, InternalError, Forbidden, PayloadTooLarge,
});
same_errors!(get_error: GetActorError => GetSessionError {
    NotFound, ValidationException, Unavailable, InternalError, Forbidden, PayloadTooLarge,
});
same_errors!(list_error: ListActorsError => ListSessionsError {
    ValidationException, Unavailable, InternalError, Forbidden, PayloadTooLarge,
});
same_errors!(lineage_error: GetLineageError => GetSessionLineageError {
    NotFound, ValidationException, Unavailable, InternalError, Forbidden, PayloadTooLarge,
});
same_errors!(settings_error: ListActorSettingsError => ListSessionSettingsError {
    NotFound, ValidationException, Unavailable, InternalError, Forbidden, PayloadTooLarge,
});
same_errors!(setting_at_error: GetActorSettingAtError => GetSessionSettingAtError {
    NotFound, ValidationException, Unavailable, InternalError, Forbidden, PayloadTooLarge,
});
same_errors!(resolve_error: ResolveActorsError => ResolveSessionsError {
    ValidationException, Unavailable, InternalError, Forbidden, PayloadTooLarge,
});

fn summary(a: ActorSummary) -> SessionSummary {
    SessionSummary {
        id: a.id,
        name: a.name,
        kind: a.kind,
    }
}

fn binding(b: ActorBinding) -> SessionBinding {
    SessionBinding {
        issuer: b.issuer,
        r#type: b.r#type,
        value: b.value,
        is_key: b.is_key,
        sent_at: b.sent_at,
        received_at: b.received_at,
    }
}

fn state(s: ActorState) -> SessionState {
    SessionState {
        presence: s.presence,
        present: s.present,
        inferred: s.inferred,
        entered_at: s.entered_at,
        exited_at: s.exited_at,
    }
}

fn row(a: ActorRow) -> SessionRow {
    SessionRow {
        id: a.id,
        name: a.name,
        kind: a.kind,
        issuer: a.issuer,
        sent_at: a.sent_at,
        received_at: a.received_at,
        clock_skew: a.clock_skew,
        labels: a.labels,
        first_entered_at: a.first_entered_at,
        last_exited_at: a.last_exited_at,
        last_exit_type: a.last_exit_type,
        present: a.present,
        inferred: a.inferred,
        presence: a.presence,
        skewed: a.skewed,
        model: a.model,
        effort: a.effort,
        url: a.url,
    }
}

pub async fn register_session(
    db: Arc<Db>,
    input: RegisterSessionInput,
) -> Result<RegisterSessionOutput, RegisterSessionError> {
    let input = RegisterActorInput {
        issuer: input.issuer,
        kind: input.kind,
        name_prefix: input.name_prefix,
        labels: input.labels,
        bindings: input.bindings,
        sent_at: input.sent_at,
        settings: input.settings,
    };
    let out = register::register(db, input)
        .await
        .map_err(register_error)?;
    Ok(RegisterSessionOutput {
        session: summary(out.actor),
        created: out.created,
        status: out.status,
    })
}

pub async fn get_session(
    db: Arc<Db>,
    input: GetSessionInput,
) -> Result<GetSessionOutput, GetSessionError> {
    let input = GetActorInput {
        actor_id: input.session_id,
    };
    let out = actor::get_actor(db, input).await.map_err(get_error)?;
    Ok(GetSessionOutput {
        id: out.id,
        name: out.name,
        kind: out.kind,
        issuer: out.issuer,
        sent_at: out.sent_at,
        received_at: out.received_at,
        clock_skew: out.clock_skew,
        labels: out.labels,
        bindings: out.bindings.into_iter().map(binding).collect(),
        current_bindings: out.current_bindings.into_iter().map(binding).collect(),
        events: out.events,
        settings: out.settings,
        current_settings: out.current_settings,
        links_in: out.links_in,
        links_out: out.links_out,
        state: state(out.state),
        as_of: out.as_of,
    })
}

pub async fn list_sessions(
    db: Arc<Db>,
    input: ListSessionsInput,
) -> Result<ListSessionsOutput, ListSessionsError> {
    let input = ListActorsInput {
        label: input.label,
        binding: input.binding,
        at: input.at,
        active_from: input.active_from,
        active_to: input.active_to,
        kind: input.kind,
        model: input.model,
        effort: input.effort,
        active: input.active,
        launched_by: input.launched_by,
        skewed: input.skewed,
        sort: input.sort,
        order: input.order,
        max_results: input.max_results,
        next_token: input.next_token,
    };
    let out = list_actors::list_actors(db, input)
        .await
        .map_err(list_error)?;
    Ok(ListSessionsOutput {
        as_of: out.as_of,
        sessions: out.actors.into_iter().map(row).collect(),
        next_token: out.next_token,
    })
}

pub async fn get_session_lineage(
    db: Arc<Db>,
    input: GetSessionLineageInput,
) -> Result<GetSessionLineageOutput, GetSessionLineageError> {
    let input = GetLineageInput {
        actor_id: input.session_id,
        direction: input.direction,
        depth: input.depth,
        r#type: input.r#type,
    };
    let out = lineage::get_lineage(db, input)
        .await
        .map_err(lineage_error)?;
    Ok(GetSessionLineageOutput {
        as_of: out.as_of,
        session_id: out.actor_id,
        nodes: out.nodes.into_iter().map(row).collect(),
        edges: out.edges,
    })
}

pub async fn list_session_settings(
    db: Arc<Db>,
    input: ListSessionSettingsInput,
) -> Result<ListSessionSettingsOutput, ListSessionSettingsError> {
    let input = ListActorSettingsInput {
        actor_id: input.session_id,
    };
    let out = actor_settings::list_actor_settings(db, input)
        .await
        .map_err(settings_error)?;
    Ok(ListSessionSettingsOutput {
        as_of: out.as_of,
        session_id: out.actor_id,
        settings: out.settings,
    })
}

pub async fn get_session_setting_at(
    db: Arc<Db>,
    input: GetSessionSettingAtInput,
) -> Result<GetSessionSettingAtOutput, GetSessionSettingAtError> {
    let input = GetActorSettingAtInput {
        actor_id: input.session_id,
        time: input.time,
    };
    let out = actor_settings::get_actor_setting_at(db, input)
        .await
        .map_err(setting_at_error)?;
    Ok(GetSessionSettingAtOutput {
        as_of: out.as_of,
        session_id: out.actor_id,
        at: out.at,
        setting: out.setting,
    })
}

pub async fn resolve_sessions(
    db: Arc<Db>,
    input: ResolveSessionsInput,
) -> Result<ResolveSessionsOutput, ResolveSessionsError> {
    let input = ResolveActorsInput {
        issuer: input.issuer,
        refs: input.refs,
    };
    let out = resolve::resolve(db, input).await.map_err(resolve_error)?;
    Ok(ResolveSessionsOutput {
        as_of: out.as_of,
        results: out
            .results
            .into_iter()
            .map(|r| SessionResolution {
                r#ref: r.r#ref,
                session: r.actor.map(summary),
            })
            .collect(),
    })
}
