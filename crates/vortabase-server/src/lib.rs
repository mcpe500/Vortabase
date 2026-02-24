use std::collections::BTreeMap;

use axum::{
    extract::{Path, Request, State},
    http::HeaderMap,
    middleware::{from_fn, Next},
    response::Response,
    routing::{get, post},
    Extension, Json, Router,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use uuid::Uuid;
use vortabase_auth::{AuthService, TokenPair};
use vortabase_core::{
    envelope::{ApiSuccess, Meta},
    error::{AppResult, HttpError},
    runtime::RuntimeMode,
};
use vortabase_store_sqlite::{Collection, NewSession, Record, RecordQuery, Session, SqliteStore, StoreError};

#[derive(Clone)]
pub struct AppState {
    pub store: SqliteStore,
    pub auth: AuthService,
    pub mode: RuntimeMode,
}

#[derive(Debug, Clone)]
pub struct TraceId(pub String);

#[derive(Debug, Clone)]
struct AuthContext {
    user_id: String,
    project_id: String,
    role: String,
    session_id: String,
}

#[derive(Debug, Deserialize)]
struct BootstrapCompleteRequest {
    bootstrap_token: String,
    email: String,
    password: String,
    #[allow(dead_code)]
    display_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LoginRequest {
    email: String,
    password: String,
    project_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SignupRequest {
    email: String,
    password: String,
    #[allow(dead_code)]
    metadata: Option<Value>,
    project_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RefreshRequest {
    refresh_token: String,
}

#[derive(Debug, Default, Deserialize)]
struct LogoutRequest {
    session_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PasswordResetRequest {
    email: String,
}

#[derive(Debug, Deserialize)]
struct PasswordResetConfirmRequest {
    token: String,
    new_password: String,
}

#[derive(Debug, Deserialize)]
struct CreateCollectionRequest {
    name: String,
    #[serde(default)]
    fields: Value,
    #[serde(default)]
    indexes: Value,
    #[serde(default)]
    rules: Value,
}

#[derive(Debug, Deserialize)]
struct RecordWriteRequest {
    #[serde(flatten)]
    data: Map<String, Value>,
}

#[derive(Debug, Serialize)]
struct AuthResponseData {
    access_token: String,
    refresh_token: String,
    token_type: String,
    expires_in: i64,
}

#[derive(Debug, Serialize)]
struct BootstrapStatusData {
    initialized: bool,
    mode: String,
}

#[derive(Debug, Serialize)]
struct CollectionResponse {
    id: String,
    name: String,
    schema: Value,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Serialize)]
struct RecordResponse {
    id: String,
    collection: String,
    project_id: String,
    owner_id: Option<String>,
    data: Value,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Serialize)]
struct QueryResponse {
    items: Vec<RecordResponse>,
    next_cursor: Option<String>,
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health/live", get(health_live))
        .route("/health/ready", get(health_ready))
        .route("/v1/system/bootstrap/status", get(bootstrap_status))
        .route("/v1/system/bootstrap/complete", post(bootstrap_complete))
        .route("/v1/auth/signup", post(signup))
        .route("/v1/auth/login", post(login))
        .route("/v1/auth/refresh", post(refresh))
        .route("/v1/auth/logout", post(logout))
        .route(
            "/v1/auth/password/reset/request",
            post(password_reset_request),
        )
        .route(
            "/v1/auth/password/reset/confirm",
            post(password_reset_confirm),
        )
        .route("/v1/projects", get(projects_unsupported))
        .route("/v1/collections", get(list_collections).post(create_collection))
        .route(
            "/v1/collections/:name/records",
            post(create_record),
        )
        .route("/v1/collections/:name/records/query", post(query_records))
        .route(
            "/v1/collections/:name/records/:id",
            get(get_record).patch(update_record).delete(delete_record),
        )
        .layer(from_fn(trace_middleware))
        .with_state(state)
}

async fn trace_middleware(mut request: Request, next: Next) -> Response {
    let trace_id = format!("trc_{}", Uuid::new_v4().simple());
    request.extensions_mut().insert(TraceId(trace_id.clone()));
    let mut response = next.run(request).await;
    if let Ok(value) = trace_id.parse() {
        response.headers_mut().insert("x-trace-id", value);
    }
    response
}

async fn health_live(Extension(trace): Extension<TraceId>) -> Json<ApiSuccess<Value>> {
    success(&trace.0, json!({"status": "live"}))
}

async fn health_ready(
    State(state): State<AppState>,
    Extension(trace): Extension<TraceId>,
) -> AppResult<Json<ApiSuccess<Value>>> {
    state
        .store
        .ping()
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    Ok(success(&trace.0, json!({"status": "ready"})))
}

async fn bootstrap_status(
    State(state): State<AppState>,
    Extension(trace): Extension<TraceId>,
) -> AppResult<Json<ApiSuccess<BootstrapStatusData>>> {
    let initialized = state
        .store
        .is_initialized()
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    Ok(success(
        &trace.0,
        BootstrapStatusData {
            initialized,
            mode: state.mode.as_str().to_string(),
        },
    ))
}

async fn bootstrap_complete(
    State(state): State<AppState>,
    Extension(trace): Extension<TraceId>,
    Json(payload): Json<BootstrapCompleteRequest>,
) -> AppResult<Json<ApiSuccess<Value>>> {
    if payload.email.trim().is_empty() {
        return Err(HttpError::bad_request(
            "BAD_REQUEST",
            "email is required",
            Some("Provide a valid email".to_string()),
            &trace.0,
        ));
    }

    if payload.password.len() < 8 {
        return Err(HttpError::bad_request(
            "BAD_REQUEST",
            "password must be at least 8 characters",
            Some("Use a stronger password".to_string()),
            &trace.0,
        ));
    }

    let initialized = state
        .store
        .is_initialized()
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    if initialized {
        return Err(HttpError::conflict("system is already initialized", &trace.0));
    }

    let token_hash = state.auth.hash_token(&payload.bootstrap_token);
    let consumed = state
        .store
        .consume_bootstrap_token(&token_hash)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    if !consumed {
        return Err(HttpError::unauthorized(
            "invalid or expired bootstrap token",
            &trace.0,
        ));
    }

    let password_hash = state
        .auth
        .hash_password(&payload.password)
        .map_err(|_| HttpError::internal("failed to hash password", &trace.0))?;

    let user = state
        .store
        .create_admin_user(&payload.email, &password_hash)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    Ok(success(
        &trace.0,
        json!({
            "initialized": true,
            "user_id": user.id,
            "email": user.email,
            "project_id": user.project_id
        }),
    ))
}

async fn signup(
    State(state): State<AppState>,
    Extension(trace): Extension<TraceId>,
    Json(payload): Json<SignupRequest>,
) -> AppResult<Json<ApiSuccess<AuthResponseData>>> {
    validate_email_and_password(&payload.email, &payload.password, &trace.0)?;

    if payload
        .project_id
        .as_deref()
        .is_some_and(|project_id| !project_id.trim().is_empty())
    {
        return Err(HttpError::bad_request(
            "BAD_REQUEST",
            "project_id must be empty in starter mode",
            Some("Remove project_id from signup request".to_string()),
            &trace.0,
        ));
    }

    let password_hash = state
        .auth
        .hash_password(&payload.password)
        .map_err(|_| HttpError::internal("failed to hash password", &trace.0))?;

    let project_id = state.store.default_project_id().to_string();
    let user = state
        .store
        .create_user(&payload.email, &password_hash, "viewer", &project_id)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    let session_id = format!("ses_{}", Uuid::new_v4().simple());
    let (token_pair, refresh) = state
        .auth
        .build_token_pair(&user.id, &user.project_id, &user.role, &session_id)
        .map_err(|_| HttpError::internal("failed to issue tokens", &trace.0))?;

    let new_session = NewSession {
        id: session_id.clone(),
        family_id: session_id,
        user_id: user.id,
        project_id: user.project_id,
        refresh_token_hash: refresh.token_hash,
        expires_at: refresh.expires_at.to_rfc3339(),
    };

    state
        .store
        .create_session(&new_session)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    Ok(success(&trace.0, token_pair_to_response(token_pair)))
}

async fn login(
    State(state): State<AppState>,
    Extension(trace): Extension<TraceId>,
    Json(payload): Json<LoginRequest>,
) -> AppResult<Json<ApiSuccess<AuthResponseData>>> {
    validate_email_and_password(&payload.email, &payload.password, &trace.0)?;

    let user = state
        .store
        .find_user_by_email(&payload.email)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?
        .ok_or_else(|| HttpError::unauthorized("invalid credentials", &trace.0))?;

    state
        .auth
        .verify_password(&payload.password, &user.password_hash)
        .map_err(|_| HttpError::unauthorized("invalid credentials", &trace.0))?;

    if let Some(project_id) = payload
        .project_id
        .as_deref()
        .filter(|project_id| !project_id.trim().is_empty())
    {
        if project_id != user.project_id {
            return Err(HttpError::forbidden(
                "requested project is not accessible for user",
                &trace.0,
            ));
        }
    }

    let session_id = format!("ses_{}", Uuid::new_v4().simple());
    let (token_pair, refresh) = state
        .auth
        .build_token_pair(&user.id, &user.project_id, &user.role, &session_id)
        .map_err(|_| HttpError::internal("failed to issue tokens", &trace.0))?;

    let new_session = NewSession {
        id: session_id.clone(),
        family_id: session_id,
        user_id: user.id,
        project_id: user.project_id,
        refresh_token_hash: refresh.token_hash,
        expires_at: refresh.expires_at.to_rfc3339(),
    };

    state
        .store
        .create_session(&new_session)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    Ok(success(&trace.0, token_pair_to_response(token_pair)))
}

async fn refresh(
    State(state): State<AppState>,
    Extension(trace): Extension<TraceId>,
    Json(payload): Json<RefreshRequest>,
) -> AppResult<Json<ApiSuccess<AuthResponseData>>> {
    let refresh_hash = state.auth.hash_token(&payload.refresh_token);
    let session = state
        .store
        .find_session_by_refresh_hash(&refresh_hash)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?
        .ok_or_else(|| HttpError::unauthorized("invalid refresh token", &trace.0))?;

    if is_session_expired(&session) {
        state
            .store
            .revoke_session(&session.id)
            .await
            .map_err(|e| map_store_error(e, &trace.0))?;
        return Err(HttpError::unauthorized("refresh token expired", &trace.0));
    }

    if session.revoked_at.is_some() {
        state
            .store
            .revoke_family(&session.family_id)
            .await
            .map_err(|e| map_store_error(e, &trace.0))?;

        return Err(HttpError::unauthorized(
            "refresh token reuse detected; session family revoked",
            &trace.0,
        ));
    }

    let user = state
        .store
        .find_user_by_id(&session.user_id)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?
        .ok_or_else(|| HttpError::unauthorized("session user not found", &trace.0))?;

    state
        .store
        .revoke_session(&session.id)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    let new_session_id = format!("ses_{}", Uuid::new_v4().simple());
    let (token_pair, refresh) = state
        .auth
        .build_token_pair(&user.id, &session.project_id, &user.role, &new_session_id)
        .map_err(|_| HttpError::internal("failed to issue refreshed tokens", &trace.0))?;

    let rotated = NewSession {
        id: new_session_id,
        family_id: session.family_id,
        user_id: user.id,
        project_id: session.project_id,
        refresh_token_hash: refresh.token_hash,
        expires_at: refresh.expires_at.to_rfc3339(),
    };

    state
        .store
        .create_session(&rotated)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    Ok(success(&trace.0, token_pair_to_response(token_pair)))
}

async fn logout(
    State(state): State<AppState>,
    Extension(trace): Extension<TraceId>,
    headers: HeaderMap,
    payload: Option<Json<LogoutRequest>>,
) -> AppResult<Json<ApiSuccess<Value>>> {
    let auth = require_auth(&headers, &state, &trace.0).await?;

    let requested = payload
        .as_ref()
        .and_then(|body| body.session_id.clone())
        .unwrap_or(auth.session_id);

    if let Some(session) = state
        .store
        .find_session_by_id(&requested)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?
    {
        if session.user_id != auth.user_id {
            return Err(HttpError::forbidden(
                "cannot revoke a session owned by another user",
                &trace.0,
            ));
        }

        state
            .store
            .revoke_session(&requested)
            .await
            .map_err(|e| map_store_error(e, &trace.0))?;
    }

    Ok(success(&trace.0, json!({"revoked": true})))
}

async fn password_reset_request(
    State(state): State<AppState>,
    Extension(trace): Extension<TraceId>,
    Json(payload): Json<PasswordResetRequest>,
) -> AppResult<Json<ApiSuccess<Value>>> {
    if payload.email.trim().is_empty() {
        return Err(HttpError::bad_request(
            "BAD_REQUEST",
            "email is required",
            Some("Provide a valid email".to_string()),
            &trace.0,
        ));
    }

    if let Some(user) = state
        .store
        .find_user_by_email(&payload.email)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?
    {
        let reset_token = state.auth.generate_one_time_token();
        let reset_hash = state.auth.hash_token(&reset_token);
        let expires_at = (Utc::now() + Duration::minutes(15)).to_rfc3339();

        state
            .store
            .create_password_reset_token(&user.id, &reset_hash, &expires_at)
            .await
            .map_err(|e| map_store_error(e, &trace.0))?;
    }

    Ok(success(&trace.0, json!({"accepted": true})))
}

async fn password_reset_confirm(
    State(state): State<AppState>,
    Extension(trace): Extension<TraceId>,
    Json(payload): Json<PasswordResetConfirmRequest>,
) -> AppResult<Json<ApiSuccess<Value>>> {
    if payload.token.trim().is_empty() {
        return Err(HttpError::bad_request(
            "BAD_REQUEST",
            "reset token is required",
            Some("Provide token from password reset flow".to_string()),
            &trace.0,
        ));
    }

    if payload.new_password.len() < 8 {
        return Err(HttpError::bad_request(
            "BAD_REQUEST",
            "new_password must be at least 8 characters",
            Some("Use a stronger password".to_string()),
            &trace.0,
        ));
    }

    let token_hash = state.auth.hash_token(&payload.token);
    let user_id = state
        .store
        .consume_password_reset_token(&token_hash)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?
        .ok_or_else(|| HttpError::unauthorized("invalid or expired reset token", &trace.0))?;

    let password_hash = state
        .auth
        .hash_password(&payload.new_password)
        .map_err(|_| HttpError::internal("failed to hash password", &trace.0))?;

    state
        .store
        .update_user_password_hash(&user_id, &password_hash)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    state
        .store
        .revoke_user_sessions(&user_id)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    Ok(success(&trace.0, json!({"updated": true})))
}

async fn projects_unsupported(Extension(trace): Extension<TraceId>) -> AppResult<Json<ApiSuccess<Value>>> {
    Err(HttpError::mode_unsupported(
        "projects API is disabled in starter mode",
        &trace.0,
    ))
}

async fn create_collection(
    State(state): State<AppState>,
    Extension(trace): Extension<TraceId>,
    headers: HeaderMap,
    Json(payload): Json<CreateCollectionRequest>,
) -> AppResult<Json<ApiSuccess<CollectionResponse>>> {
    let _auth = require_auth(&headers, &state, &trace.0).await?;

    if payload.name.trim().is_empty() {
        return Err(HttpError::bad_request(
            "BAD_REQUEST",
            "collection name is required",
            Some("Provide a non-empty collection name".to_string()),
            &trace.0,
        ));
    }

    if state
        .store
        .collection_exists(&payload.name)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?
    {
        return Err(HttpError::conflict("collection already exists", &trace.0));
    }

    let schema = json!({
        "fields": payload.fields,
        "indexes": payload.indexes,
        "rules": payload.rules,
    });

    let collection = state
        .store
        .create_collection(&payload.name, &schema.to_string())
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    Ok(success(&trace.0, collection_to_response(collection)))
}

async fn list_collections(
    State(state): State<AppState>,
    Extension(trace): Extension<TraceId>,
    headers: HeaderMap,
) -> AppResult<Json<ApiSuccess<Vec<CollectionResponse>>>> {
    let _auth = require_auth(&headers, &state, &trace.0).await?;

    let collections = state
        .store
        .list_collections()
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    let items = collections
        .into_iter()
        .map(collection_to_response)
        .collect::<Vec<_>>();

    Ok(success(&trace.0, items))
}

async fn create_record(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Extension(trace): Extension<TraceId>,
    headers: HeaderMap,
    Json(payload): Json<RecordWriteRequest>,
) -> AppResult<Json<ApiSuccess<RecordResponse>>> {
    let auth = require_auth(&headers, &state, &trace.0).await?;

    if payload.data.contains_key("project_id") {
        return Err(HttpError::bad_request(
            "BAD_REQUEST",
            "project_id cannot be set by client",
            Some("Remove project_id from payload".to_string()),
            &trace.0,
        ));
    }

    if !state
        .store
        .collection_exists(&name)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?
    {
        return Err(HttpError::not_found("collection not found", &trace.0));
    }

    let data_json = Value::Object(payload.data).to_string();
    let record = state
        .store
        .create_record(&name, &auth.project_id, Some(&auth.user_id), &data_json)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    Ok(success(&trace.0, record_to_response(record, None)))
}

async fn get_record(
    State(state): State<AppState>,
    Path((name, id)): Path<(String, String)>,
    Extension(trace): Extension<TraceId>,
    headers: HeaderMap,
) -> AppResult<Json<ApiSuccess<RecordResponse>>> {
    let auth = require_auth(&headers, &state, &trace.0).await?;

    let record = state
        .store
        .get_record(&name, &id, &auth.project_id)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?
        .ok_or_else(|| HttpError::not_found("record not found", &trace.0))?;

    Ok(success(&trace.0, record_to_response(record, None)))
}

async fn update_record(
    State(state): State<AppState>,
    Path((name, id)): Path<(String, String)>,
    Extension(trace): Extension<TraceId>,
    headers: HeaderMap,
    Json(payload): Json<RecordWriteRequest>,
) -> AppResult<Json<ApiSuccess<RecordResponse>>> {
    let auth = require_auth(&headers, &state, &trace.0).await?;

    if payload.data.contains_key("project_id") {
        return Err(HttpError::bad_request(
            "BAD_REQUEST",
            "project_id cannot be updated",
            Some("Remove project_id from payload".to_string()),
            &trace.0,
        ));
    }

    let existing = state
        .store
        .get_record(&name, &id, &auth.project_id)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?
        .ok_or_else(|| HttpError::not_found("record not found", &trace.0))?;

    let mut current_data = parse_record_data(&existing.data_json);
    for (key, value) in payload.data {
        current_data.insert(key, value);
    }

    let updated = state
        .store
        .update_record(
            &name,
            &id,
            &auth.project_id,
            &Value::Object(current_data).to_string(),
        )
        .await
        .map_err(|e| map_store_error(e, &trace.0))?
        .ok_or_else(|| HttpError::not_found("record not found", &trace.0))?;

    Ok(success(&trace.0, record_to_response(updated, None)))
}

async fn delete_record(
    State(state): State<AppState>,
    Path((name, id)): Path<(String, String)>,
    Extension(trace): Extension<TraceId>,
    headers: HeaderMap,
) -> AppResult<Json<ApiSuccess<Value>>> {
    let auth = require_auth(&headers, &state, &trace.0).await?;

    let deleted = state
        .store
        .delete_record(&name, &id, &auth.project_id)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    if !deleted {
        return Err(HttpError::not_found("record not found", &trace.0));
    }

    Ok(success(&trace.0, json!({"deleted": true})))
}

async fn query_records(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Extension(trace): Extension<TraceId>,
    headers: HeaderMap,
    Json(query): Json<RecordQuery>,
) -> AppResult<Json<ApiSuccess<QueryResponse>>> {
    let auth = require_auth(&headers, &state, &trace.0).await?;

    if query.offset.is_some() && !matches!(auth.role.as_str(), "owner" | "admin") {
        return Err(HttpError::forbidden(
            "offset pagination is restricted to admin/debug access",
            &trace.0,
        ));
    }

    if !state
        .store
        .collection_exists(&name)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?
    {
        return Err(HttpError::not_found("collection not found", &trace.0));
    }

    let selection = query.select.clone();
    let result = state
        .store
        .query_records(&name, &auth.project_id, query)
        .await
        .map_err(|e| map_store_error(e, &trace.0))?;

    let items = result
        .records
        .into_iter()
        .map(|record| record_to_response(record, selection.clone()))
        .collect::<Vec<_>>();

    Ok(success(
        &trace.0,
        QueryResponse {
            items,
            next_cursor: result.next_cursor,
        },
    ))
}

fn success<T: Serialize>(trace_id: &str, data: T) -> Json<ApiSuccess<T>> {
    Json(ApiSuccess {
        data,
        meta: Meta {
            trace_id: trace_id.to_string(),
        },
    })
}

async fn require_auth(headers: &HeaderMap, state: &AppState, trace_id: &str) -> AppResult<AuthContext> {
    let bearer = headers
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .ok_or_else(|| HttpError::unauthorized("missing authorization header", trace_id))?;

    let token = bearer
        .strip_prefix("Bearer ")
        .ok_or_else(|| HttpError::unauthorized("invalid bearer token format", trace_id))?;

    let claims = state
        .auth
        .verify_access_token(token)
        .map_err(|_| HttpError::unauthorized("invalid or expired access token", trace_id))?;

    let session = state
        .store
        .find_session_by_id(&claims.session_id)
        .await
        .map_err(|e| map_store_error(e, trace_id))?
        .ok_or_else(|| HttpError::unauthorized("session not found", trace_id))?;

    if session.revoked_at.is_some() || is_session_expired(&session) {
        return Err(HttpError::unauthorized("session is no longer valid", trace_id));
    }

    if session.project_id != claims.project_id {
        return Err(HttpError::unauthorized("token project context is invalid", trace_id));
    }

    Ok(AuthContext {
        user_id: claims.sub,
        project_id: claims.project_id,
        role: claims.role,
        session_id: claims.session_id,
    })
}

fn is_session_expired(session: &Session) -> bool {
    DateTime::parse_from_rfc3339(&session.expires_at)
        .map(|dt| dt.with_timezone(&Utc) <= Utc::now())
        .unwrap_or(true)
}

fn map_store_error(error: StoreError, trace_id: &str) -> HttpError {
    match error {
        StoreError::Conflict(message) => HttpError::conflict(message, trace_id),
        StoreError::InvalidQuery(message) => HttpError::bad_request(
            "BAD_REQUEST",
            message,
            Some("Fix query/filter input and retry".to_string()),
            trace_id,
        ),
        other => HttpError::internal(format!("store error: {other}"), trace_id),
    }
}

fn token_pair_to_response(pair: TokenPair) -> AuthResponseData {
    AuthResponseData {
        access_token: pair.access_token,
        refresh_token: pair.refresh_token,
        token_type: pair.token_type,
        expires_in: pair.expires_in,
    }
}

fn validate_email_and_password(email: &str, password: &str, trace_id: &str) -> AppResult<()> {
    if email.trim().is_empty() {
        return Err(HttpError::bad_request(
            "BAD_REQUEST",
            "email is required",
            Some("Provide a valid email".to_string()),
            trace_id,
        ));
    }

    if password.len() < 8 {
        return Err(HttpError::bad_request(
            "BAD_REQUEST",
            "password must be at least 8 characters",
            Some("Use a stronger password".to_string()),
            trace_id,
        ));
    }

    Ok(())
}

fn collection_to_response(collection: Collection) -> CollectionResponse {
    let schema = serde_json::from_str(&collection.schema_json).unwrap_or(Value::Null);
    CollectionResponse {
        id: collection.id,
        name: collection.name,
        schema,
        created_at: collection.created_at,
        updated_at: collection.updated_at,
    }
}

fn parse_record_data(data_json: &str) -> Map<String, Value> {
    serde_json::from_str::<Map<String, Value>>(data_json).unwrap_or_default()
}

fn record_to_response(record: Record, select: Option<Vec<String>>) -> RecordResponse {
    let mut data = parse_record_data(&record.data_json);

    if let Some(selected_fields) = select {
        let allowed = selected_fields.into_iter().collect::<std::collections::BTreeSet<_>>();
        data.retain(|key, _| allowed.contains(key));
    }

    let ordered: BTreeMap<_, _> = data.into_iter().collect();

    RecordResponse {
        id: record.id,
        collection: record.collection_name,
        project_id: record.project_id,
        owner_id: record.owner_id,
        data: Value::Object(ordered.into_iter().collect()),
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}
