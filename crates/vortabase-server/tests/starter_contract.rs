use axum::{
    body::{to_bytes, Body},
    http::{Method, Request, StatusCode},
    Router,
};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;
use vortabase_auth::AuthService;
use vortabase_core::{config::StarterConfig, runtime::RuntimeMode};
use vortabase_server::{build_router, AppState};
use vortabase_store_sqlite::SqliteStore;

fn test_config(test_name: &str) -> StarterConfig {
    let mut config = StarterConfig::new_with_secret("integration-secret".to_string());
    let db_name = format!(
        "vortabase_server_{test_name}_{}.db",
        Uuid::new_v4().simple()
    );
    let db_path = std::env::temp_dir().join(db_name);
    config.sqlite.path = db_path.to_string_lossy().into_owned();
    config
}

async fn test_app(test_name: &str) -> Router {
    let config = test_config(test_name);
    let store = SqliteStore::connect(&config)
        .await
        .expect("store should initialize");
    let auth = AuthService::new(&config.auth);
    build_router(AppState {
        store,
        auth,
        mode: RuntimeMode::Starter,
    })
}

async fn call_json(
    app: &Router,
    method: Method,
    path: &str,
    bearer_token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(token) = bearer_token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }

    let request = if let Some(payload) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(payload.to_string()))
            .expect("request should build")
    } else {
        builder.body(Body::empty()).expect("request should build")
    };

    let response = app.clone().oneshot(request).await.expect("request should run");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body should be readable");
    if bytes.is_empty() {
        return (status, Value::Null);
    }

    let value = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        json!({
            "_raw": String::from_utf8_lossy(&bytes).to_string()
        })
    });
    (status, value)
}

#[tokio::test]
async fn projects_endpoint_is_mode_unsupported_in_starter() {
    let app = test_app("projects_endpoint_is_mode_unsupported_in_starter").await;

    let (status, body) = call_json(&app, Method::GET, "/v1/projects", None, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "MODE_UNSUPPORTED");
    assert!(body["error"]["trace_id"].as_str().is_some());
}

#[tokio::test]
async fn signup_refresh_and_logout_enforce_session_validity() {
    let app = test_app("signup_refresh_and_logout_enforce_session_validity").await;

    let (signup_status, signup_body) = call_json(
        &app,
        Method::POST,
        "/v1/auth/signup",
        None,
        Some(json!({
            "email": "alice@example.com",
            "password": "password123"
        })),
    )
    .await;
    assert_eq!(signup_status, StatusCode::OK);

    let refresh_token = signup_body["data"]["refresh_token"]
        .as_str()
        .expect("refresh token should exist")
        .to_string();

    let (refresh_status, refresh_body) = call_json(
        &app,
        Method::POST,
        "/v1/auth/refresh",
        None,
        Some(json!({
            "refresh_token": refresh_token
        })),
    )
    .await;
    assert_eq!(refresh_status, StatusCode::OK);

    let access_token = refresh_body["data"]["access_token"]
        .as_str()
        .expect("access token should exist")
        .to_string();

    let (list_status_before_logout, _) =
        call_json(&app, Method::GET, "/v1/collections", Some(&access_token), None).await;
    assert_eq!(list_status_before_logout, StatusCode::OK);

    let (logout_status, logout_body) = call_json(
        &app,
        Method::POST,
        "/v1/auth/logout",
        Some(&access_token),
        Some(json!({})),
    )
    .await;
    assert_eq!(logout_status, StatusCode::OK);
    assert_eq!(logout_body["data"]["revoked"], true);

    let (list_status_after_logout, after_logout_body) =
        call_json(&app, Method::GET, "/v1/collections", Some(&access_token), None).await;
    assert_eq!(list_status_after_logout, StatusCode::UNAUTHORIZED);
    assert_eq!(after_logout_body["error"]["code"], "UNAUTHORIZED");
}

#[tokio::test]
async fn query_enforces_offset_restriction_and_supports_operator_filters() {
    let app = test_app("query_enforces_offset_restriction_and_supports_operator_filters").await;

    let (signup_status, signup_body) = call_json(
        &app,
        Method::POST,
        "/v1/auth/signup",
        None,
        Some(json!({
            "email": "viewer@example.com",
            "password": "password123"
        })),
    )
    .await;
    assert_eq!(signup_status, StatusCode::OK);
    let access_token = signup_body["data"]["access_token"]
        .as_str()
        .expect("access token should exist")
        .to_string();

    let (create_collection_status, _) = call_json(
        &app,
        Method::POST,
        "/v1/collections",
        Some(&access_token),
        Some(json!({
            "name": "tasks",
            "fields": [],
            "indexes": [],
            "rules": {}
        })),
    )
    .await;
    assert_eq!(create_collection_status, StatusCode::OK);

    let (create_a_status, create_a_body) = call_json(
        &app,
        Method::POST,
        "/v1/collections/tasks/records",
        Some(&access_token),
        Some(json!({"title": "A", "priority": 1})),
    )
    .await;
    assert_eq!(create_a_status, StatusCode::OK, "{create_a_body:?}");

    let (create_b_status, create_b_body) = call_json(
        &app,
        Method::POST,
        "/v1/collections/tasks/records",
        Some(&access_token),
        Some(json!({"title": "B", "priority": 3})),
    )
    .await;
    assert_eq!(create_b_status, StatusCode::OK, "{create_b_body:?}");

    let (create_c_status, create_c_body) = call_json(
        &app,
        Method::POST,
        "/v1/collections/tasks/records",
        Some(&access_token),
        Some(json!({"title": "C", "priority": 2})),
    )
    .await;
    assert_eq!(create_c_status, StatusCode::OK, "{create_c_body:?}");

    let (offset_status, offset_body) = call_json(
        &app,
        Method::POST,
        "/v1/collections/tasks/records/query",
        Some(&access_token),
        Some(json!({
            "offset": 1
        })),
    )
    .await;
    assert_eq!(offset_status, StatusCode::FORBIDDEN);
    assert_eq!(offset_body["error"]["code"], "FORBIDDEN");

    let (query_status, query_body) = call_json(
        &app,
        Method::POST,
        "/v1/collections/tasks/records/query",
        Some(&access_token),
        Some(json!({
            "filter": {"priority": {"gt": 1}},
            "sort": [{"field": "priority", "direction": "desc"}],
            "limit": 1
        })),
    )
    .await;
    assert_eq!(query_status, StatusCode::OK);
    assert_eq!(
        query_body["data"]["items"][0]["data"]["priority"],
        Value::from(3)
    );
    let cursor = query_body["data"]["next_cursor"]
        .as_str()
        .expect("cursor should exist")
        .to_string();

    let (query_page_2_status, query_page_2_body) = call_json(
        &app,
        Method::POST,
        "/v1/collections/tasks/records/query",
        Some(&access_token),
        Some(json!({
            "filter": {"priority": {"gt": 1}},
            "sort": [{"field": "priority", "direction": "desc"}],
            "limit": 1,
            "cursor": cursor
        })),
    )
    .await;
    assert_eq!(query_page_2_status, StatusCode::OK);
    assert_eq!(
        query_page_2_body["data"]["items"][0]["data"]["priority"],
        Value::from(2)
    );
}
