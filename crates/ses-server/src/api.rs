//! HTTP routes for sign-in and the people directory, plus the auth layer that
//! every suite route sits behind.

use std::sync::Arc;

use axum::extract::{Path, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Extension, Json, Router};
use ses_ports::auth::{
    LoginRequest, LoginResponse, NewPerson, PayRate, PersonDto, Prefs, RefreshRequest, SetPassword, TokenPair,
    UpdatePerson,
};
use ses_ports::http::{blocking, blocking_raw};
use ses_ports::{ExpectVersion, NodeRef, Principal, SesError, spaces};

use crate::auth::{Auth, Authed};

/// Routes anyone may call.
pub fn public_routes(auth: Arc<Auth>) -> Router {
    Router::new()
        .route("/auth/login", post(login))
        .route("/auth/refresh", post(refresh))
        .with_state(auth)
}

/// Routes that need a signed-in caller (the caller adds the auth layer).
pub fn private_routes(auth: Arc<Auth>) -> Router {
    Router::new()
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me))
        .route("/me/prefs", get(my_prefs).put(save_my_prefs))
        .route("/me/pay-rate", get(my_pay_rate).put(save_my_pay_rate))
        .route("/people", get(list_people).post(create_person))
        .route("/people/{id}", patch(update_person))
        .route("/people/{id}/password", post(set_password))
        .with_state(auth)
}

/// Reject requests without a valid bearer token; otherwise attach the
/// `Principal` (what suites read) and `Authed` (what the shell reads).
///
/// With `SES_AUTH_DISABLED` set, every request is treated as the first
/// administrator. Development only.
pub async fn require_auth(
    State(auth): State<Arc<Auth>>,
    mut request: Request,
    next: Next,
) -> Response {
    let authed = if auth.dev_bypass() {
        auth.dev_login().map(|l| Authed {
            principal: l.principal,
            session: NodeRef::new(spaces::SESSION.id, 0),
        })
    } else {
        request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::trim)
            .and_then(|t| auth.authenticate(t))
    };
    let Some(authed) = authed else {
        return SesError::Unauthorized("Please sign in.".into()).into_response();
    };
    request.extensions_mut().insert(authed.principal.clone());
    request.extensions_mut().insert(authed);
    next.run(request).await
}

async fn login(
    State(auth): State<Arc<Auth>>,
    Json(body): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, SesError> {
    if auth.dev_bypass() {
        // Any credentials are accepted; the caller is the first administrator.
        return auth
            .dev_login()
            .map(Json)
            .ok_or_else(|| SesError::Internal("there is no administrator yet".into()));
    }
    blocking(auth, move |a| a.login(&body.email, &body.password)).await
}

async fn refresh(
    State(auth): State<Arc<Auth>>,
    Json(body): Json<RefreshRequest>,
) -> Result<Json<TokenPair>, SesError> {
    if auth.dev_bypass() {
        return auth
            .dev_login()
            .map(|l| Json(l.tokens))
            .ok_or_else(|| SesError::Internal("there is no administrator yet".into()));
    }
    blocking(auth, move |a| a.refresh(&body.refresh)).await
}

async fn logout(
    State(auth): State<Arc<Auth>>,
    Extension(who): Extension<Authed>,
) -> Result<StatusCode, SesError> {
    blocking_raw(auth, move |a| a.logout(who.session)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn me(Extension(p): Extension<Principal>) -> Json<Principal> {
    Json(p)
}

async fn my_prefs(
    State(auth): State<Arc<Auth>>,
    Extension(p): Extension<Principal>,
) -> Result<Json<Prefs>, SesError> {
    blocking(auth, move |a| a.prefs(p.person)).await
}

async fn save_my_prefs(
    State(auth): State<Arc<Auth>>,
    Extension(p): Extension<Principal>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<Prefs>,
) -> Result<Json<Prefs>, SesError> {
    blocking(auth, move |a| a.set_prefs(p.person, body, expect)).await
}

async fn my_pay_rate(
    State(auth): State<Arc<Auth>>,
    Extension(p): Extension<Principal>,
) -> Result<Json<PayRate>, SesError> {
    blocking(auth, move |a| a.pay_rate(p.person)).await
}

async fn save_my_pay_rate(
    State(auth): State<Arc<Auth>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<PayRate>,
) -> Result<Json<PayRate>, SesError> {
    blocking(auth, move |a| a.set_pay_rate(p.person, body)).await
}

async fn list_people(
    State(auth): State<Arc<Auth>>,
    Extension(p): Extension<Principal>,
) -> Json<Vec<PersonDto>> {
    Json(auth.list_people(&p))
}

fn require_admin(p: &Principal) -> Result<(), SesError> {
    if p.is_admin() {
        Ok(())
    } else {
        Err(SesError::Forbidden(
            "Only an administrator can manage people.".into(),
        ))
    }
}

async fn create_person(
    State(auth): State<Arc<Auth>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<NewPerson>,
) -> Result<(StatusCode, Json<PersonDto>), SesError> {
    require_admin(&p)?;
    let out = blocking_raw(auth, move |a| a.create_person(body)).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn update_person(
    State(auth): State<Arc<Auth>>,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Json(body): Json<UpdatePerson>,
) -> Result<Json<PersonDto>, SesError> {
    require_admin(&p)?;
    blocking(auth, move |a| a.update_person(id, body)).await
}

async fn set_password(
    State(auth): State<Arc<Auth>>,
    Extension(who): Extension<Authed>,
    Path(id): Path<NodeRef>,
    Json(body): Json<SetPassword>,
) -> Result<StatusCode, SesError> {
    blocking_raw(auth, move |a| a.set_password(&who, id, body)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// How long `GET /api/changes` holds a request open when nothing has changed.
const CHANGES_WAIT: std::time::Duration = std::time::Duration::from_secs(25);

#[derive(serde::Deserialize)]
struct ChangesQuery {
    after: Option<String>,
}

/// Saved-document keys since `after` (see `ses_ports::changes`). Waits up to
/// 25 s for the next one, so an idle client costs one request per 25 s.
pub fn change_routes(feed: Arc<ses_ports::LedgerFeed>) -> Router {
    Router::new()
        .route(
            "/changes",
            get(
                |State(feed): State<Arc<ses_ports::LedgerFeed>>,
                 Extension(p): Extension<Principal>,
                 axum::extract::Query(q): axum::extract::Query<ChangesQuery>| async move {
                    Json(feed.wait(&p, q.after, CHANGES_WAIT).await)
                },
            ),
        )
        .with_state(feed)
}
