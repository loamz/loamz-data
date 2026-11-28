//! Admit one scoring call, hand it to its leased agent, and return the agent's answer.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use tokio::time::{Instant, sleep, timeout_at};

use super::{
    model::State,
    service::{authorize_run, decode, endpoint, queue_run},
    store::{self, calls, relay as queue},
};
use crate::{
    compute::{model::Target, service::serving_run},
    governance::{
        audit::{model::Who, service::Uow},
        catalogs::model::Securable,
        context::WsCtx,
        orgs::service as orgs,
    },
    kernel::{
        authz::Privilege,
        error::{Error, Result},
        new_id, now_ms,
        state::{App, Shared},
    },
};

const LIMIT: usize = 4 * 1024 * 1024;
const MAX_IN_FLIGHT: i64 = 8;
const CALL_WAIT_MS: i64 = 60_000;
const CALL_WAIT: Duration = Duration::from_millis(CALL_WAIT_MS.cast_unsigned());
const POLL: Duration = Duration::from_millis(150);

#[derive(Serialize)]
pub(super) struct Request {
    id: String,
    body: Box<RawValue>,
    content_type: &'static str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Answer {
    pub status: u16,
    pub body: Box<RawValue>,
    pub content_type: String,
}

fn unavailable() -> Error {
    Error::Unavailable("the model server is unavailable".into())
}

fn timed_out(ready: bool) -> Error {
    if ready {
        Error::GatewayTimeout("the model server did not answer in time".into())
    } else {
        Error::Unavailable("the model server is still starting".into())
    }
}

pub(super) fn json_content_type(value: &str) -> bool {
    let mut parts = value.split(';').map(str::trim);
    parts
        .next()
        .is_some_and(|kind| kind.eq_ignore_ascii_case("application/json"))
        && parts
            .next()
            .is_none_or(|charset| charset.eq_ignore_ascii_case("charset=utf-8"))
        && parts.next().is_none()
}

pub(super) async fn invoke(
    app: &Shared,
    ctx: &WsCtx,
    id: &str,
    body: &[u8],
) -> Result<(u16, String)> {
    let until = Instant::now() + CALL_WAIT;
    let at = now_ms();
    let expires = at + CALL_WAIT_MS;
    let entry = endpoint(app, ctx, id, Privilege::Execute).await?;
    if body.len() > LIMIT {
        return Err(Error::TooLarge);
    }
    let value: &RawValue = serde_json::from_slice(body)
        .ok()
        .filter(|value: &&RawValue| value.get().starts_with('{'))
        .ok_or_else(|| Error::Invalid("a scoring request must be a JSON object".into()))?;
    let request = new_id();
    let result = timeout_at(until, async {
        let mut uow = Uow::begin(app).await?;
        uow.audit(
            ctx.org(),
            &Who::of(&ctx.identity),
            "serving.invoke",
            &format!("endpoint {id} request {request}"),
            "accepted",
        )
        .await?;
        let principal = match ctx.identity.kind {
            crate::kernel::auth::Kind::Person => format!("user:{}", ctx.identity.subject),
            crate::kernel::auth::Kind::Service => format!("sp:{}", ctx.identity.subject),
        };
        if orgs::is_erasing_in(&mut uow.tx, ctx.org(), &principal).await? {
            return Err(Error::NotFound("not found".into()));
        }
        calls::begin(
            &mut uow.tx,
            &request,
            id,
            &ctx.identity.subject,
            at,
            expires,
            byte_count(body.len()),
        )
        .await?;
        uow.commit().await?;
        admit(app, ctx, &entry, &request, value, expires).await
    })
    .await
    .unwrap_or_else(|_| Err(unavailable()));

    let result = match result {
        Ok(run) => {
            let mut ready = false;
            timeout_at(until, wait_answer(app, ctx, id, &request, &run, &mut ready))
                .await
                .unwrap_or_else(|_| Err(timed_out(ready)))
        }
        Err(error) => Err(error),
    };
    if let Err(error) = &result {
        calls::finish(
            app.db.pool(),
            &request,
            now_ms(),
            error.status().as_u16(),
            0,
        )
        .await?;
    }
    result
}

fn byte_count(size: usize) -> i64 {
    i64::try_from(size).unwrap_or(i64::MAX)
}

async fn admit(
    app: &App,
    ctx: &WsCtx,
    entry: &Securable,
    request: &str,
    value: &RawValue,
    expires: i64,
) -> Result<String> {
    let id = &entry.id;
    let run = ensure_run(app, ctx, entry).await?;
    let mut uow = Uow::begin(app).await?;
    if !queue::lock_run(&mut uow.tx, &run, now_ms(), true).await? {
        return Err(unavailable());
    }
    let now = now_ms();
    if now >= expires {
        return Err(timed_out(false));
    }
    if queue::count(&mut uow.tx, id, now).await? >= MAX_IN_FLIGHT {
        return Err(Error::TooManyRequests(
            "this endpoint already has eight scoring calls in flight".into(),
        ));
    }
    uow.audit(
        ctx.org(),
        &Who::of(&ctx.identity),
        "serving.queue",
        &format!("endpoint {id} request {request}"),
        "queued",
    )
    .await?;
    queue::insert(&mut uow.tx, id, &run, request, value.get(), now, expires).await?;
    queue::activity(&mut uow.tx, &run, now).await?;
    uow.commit().await?;
    Ok(run)
}

async fn ensure_run(app: &App, ctx: &WsCtx, entry: &Securable) -> Result<String> {
    let current = store::runtime(app.db.pool(), &entry.id).await?;
    if !current.active() && current.state() == State::Stopped {
        match queue_run(app, ctx, entry).await {
            Ok(()) | Err(Error::Conflict(_)) => {}
            Err(error @ (Error::TooManyRequests(_) | Error::Internal(_))) => return Err(error),
            Err(_) => return Err(unavailable()),
        }
    }
    let current = store::runtime(app.db.pool(), &entry.id).await?;
    if !current.active() || current.cancel {
        return Err(unavailable());
    }
    Ok(current.run_id)
}

async fn wait_answer(
    app: &Shared,
    ctx: &WsCtx,
    id: &str,
    request: &str,
    run: &str,
    ready: &mut bool,
) -> Result<(u16, String)> {
    loop {
        let runtime = store::runtime(app.db.pool(), id).await?;
        let current = runtime.run_id == run && runtime.active() && !runtime.cancel;
        *ready |= runtime.run_id == run && runtime.state() == State::Ready;
        let Some(row) = queue::answer(app.db.pool(), request).await? else {
            return Err(timed_out(*ready));
        };
        if row.deadline_ms <= now_ms() {
            queue::discard(app.db.pool(), request).await?;
            return Err(timed_out(*ready));
        }
        if row.status != 0 {
            let allowed = may_release(app, ctx, id).await;
            queue::discard(app.db.pool(), request).await?;
            allowed?;
            let status = u16::try_from(row.status)
                .map_err(|_| Error::Internal("invalid saved scoring response status".into()))?;
            return Ok((status, row.body));
        }
        if !current {
            queue::discard(app.db.pool(), request).await?;
            return Err(unavailable());
        }
        sleep(POLL).await;
    }
}

async fn may_release(app: &Shared, ctx: &WsCtx, id: &str) -> Result<()> {
    let fresh = WsCtx::open(app, ctx.identity.clone(), &ctx.workspace.id).await?;
    if !fresh.standing.role().allows("/serving", false) {
        return Err(Error::NotFound("not found".into()));
    }
    endpoint(app, &fresh, id, Privilege::Execute).await?;
    Ok(())
}

pub(super) async fn next(
    app: &App,
    target: &Target,
    id: &str,
    wait_s: u64,
) -> Result<Option<Request>> {
    let until = Instant::now() + Duration::from_secs(wait_s.min(20));
    serving_run(app, target, id).await?;
    loop {
        if queue::queued(app.db.pool(), id, now_ms()).await?.is_some()
            && let Some(request) = claim(app, target, id).await?
        {
            return Ok(Some(request));
        }
        if Instant::now() >= until {
            serving_run(app, target, id).await?;
            return Ok(None);
        }
        tokio::time::sleep_until((Instant::now() + POLL).min(until)).await;
    }
}

async fn claim(app: &App, target: &Target, id: &str) -> Result<Option<Request>> {
    let run = serving_run(app, target, id).await?;
    authorize_run(app, target, &run).await?;
    let spec = decode(&run)?;
    let mut uow = Uow::begin(app).await?;
    if !queue::lock_run(&mut uow.tx, id, now_ms(), false).await? {
        return Err(Error::NotFound("no such serving run".into()));
    }
    let now = now_ms();
    let Some(request) = queue::queued(&mut *uow.tx, id, now).await? else {
        return Ok(None);
    };
    let Some(body) = queue::claim(&mut uow.tx, id, &request, now).await? else {
        return Ok(None);
    };
    let body = RawValue::from_string(body)
        .map_err(|_| Error::Internal("invalid saved scoring request".into()))?;
    uow.audit(
        &run.org_id,
        &Who::system(""),
        "serving.claim",
        &format!("endpoint {} request {request}", spec.endpoint_id),
        "ok",
    )
    .await?;
    queue::activity(&mut uow.tx, id, now).await?;
    uow.commit().await?;
    Ok(Some(Request {
        id: request,
        body,
        content_type: "application/json",
    }))
}

pub(super) async fn respond(
    app: &App,
    target: &Target,
    run_id: &str,
    request: &str,
    answer: Answer,
) -> Result<()> {
    let run = serving_run(app, target, run_id).await?;
    authorize_run(app, target, &run).await?;
    if answer.body.get().len() > LIMIT {
        return Err(Error::TooLarge);
    }
    if !json_content_type(&answer.content_type)
        || !matches!(answer.status, 200..=203 | 207..=299 | 400..=599)
    {
        return Err(Error::Invalid(
            "a scoring response needs a JSON content type and a final HTTP status with a body"
                .into(),
        ));
    }
    let spec = decode(&run)?;
    let mut uow = Uow::begin(app).await?;
    let hidden = || Error::NotFound("no such scoring request".into());
    if !queue::lock_run(&mut uow.tx, run_id, now_ms(), false).await? {
        return Err(hidden());
    }
    let now = now_ms();
    if !queue::respond(
        &mut uow.tx,
        run_id,
        request,
        answer.status,
        answer.body.get(),
        now,
    )
    .await?
    {
        return Err(hidden());
    }
    uow.audit(
        &run.org_id,
        &Who::system(""),
        "serving.respond",
        &format!("endpoint {} request {request}", spec.endpoint_id),
        "ok",
    )
    .await?;
    calls::finish(
        &mut *uow.tx,
        request,
        now,
        answer.status,
        byte_count(answer.body.get().len()),
    )
    .await?;
    queue::activity(&mut uow.tx, run_id, now).await?;
    uow.commit().await
}
