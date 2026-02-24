use std::{cmp::Ordering, str::FromStr, time::Duration};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    FromRow, SqlitePool,
};
use thiserror::Error;
use uuid::Uuid;
use vortabase_core::config::StarterConfig;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("invalid database path")]
    InvalidPath,
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("invalid query: {0}")]
    InvalidQuery(String),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

#[derive(Debug, Clone)]
pub struct SqliteStore {
    pool: SqlitePool,
    default_project_id: String,
}

#[derive(Debug, Clone, FromRow)]
pub struct User {
    pub id: String,
    pub email: String,
    pub password_hash: String,
    pub role: String,
    pub project_id: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, FromRow)]
pub struct Session {
    pub id: String,
    pub family_id: String,
    pub user_id: String,
    pub project_id: String,
    pub refresh_token_hash: String,
    pub revoked_at: Option<String>,
    pub expires_at: String,
    pub created_at: String,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub schema_json: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, FromRow)]
pub struct Record {
    pub id: String,
    pub collection_name: String,
    pub project_id: String,
    pub owner_id: Option<String>,
    pub data_json: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct NewSession {
    pub id: String,
    pub family_id: String,
    pub user_id: String,
    pub project_id: String,
    pub refresh_token_hash: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SortSpec {
    pub field: String,
    pub direction: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RecordQuery {
    pub filter: Option<Value>,
    pub sort: Option<Vec<SortSpec>>,
    pub limit: Option<u32>,
    pub cursor: Option<String>,
    pub offset: Option<u32>,
    pub select: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct QueryRecordsResult {
    pub records: Vec<Record>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone)]
enum FilterExpr {
    And(Vec<FilterExpr>),
    Or(Vec<FilterExpr>),
    Predicate(FilterPredicate),
}

#[derive(Debug, Clone)]
struct FilterPredicate {
    field: String,
    op: FilterOp,
    value: Value,
}

#[derive(Debug, Clone, Copy)]
enum FilterOp {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
    In,
    Like,
    Contains,
}

const DEFAULT_LIMIT: u32 = 50;
const HARD_MAX_LIMIT: u32 = 200;
const MAX_FILTER_DEPTH: usize = 8;
const MAX_FILTER_PREDICATES: usize = 64;

impl SqliteStore {
    pub async fn connect(config: &StarterConfig) -> Result<Self, StoreError> {
        let db_url = format!("sqlite://{}", config.sqlite.path);
        let options = SqliteConnectOptions::from_str(&db_url)
            .map_err(|_| StoreError::InvalidPath)?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_millis(config.sqlite.busy_timeout_ms))
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(config.sqlite.max_connections)
            .connect_with(options)
            .await?;

        let store = Self {
            pool,
            default_project_id: config.app.default_project_id.clone(),
        };

        store.init_schema().await?;
        store.ensure_default_project().await?;

        Ok(store)
    }

    pub fn default_project_id(&self) -> &str {
        &self.default_project_id
    }

    pub async fn ping(&self) -> Result<(), StoreError> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    pub async fn is_initialized(&self) -> Result<bool, StoreError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(&self.pool)
            .await?;
        Ok(count > 0)
    }

    pub async fn create_bootstrap_token(
        &self,
        token_hash: &str,
        expires_at: &str,
    ) -> Result<(), StoreError> {
        let now = now_rfc3339();
        sqlx::query(
            "INSERT INTO bootstrap_tokens (token_hash, expires_at, used_at, created_at) VALUES (?, ?, NULL, ?)",
        )
        .bind(token_hash)
        .bind(expires_at)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn consume_bootstrap_token(&self, token_hash: &str) -> Result<bool, StoreError> {
        let now = now_rfc3339();
        let result = sqlx::query(
            "UPDATE bootstrap_tokens
             SET used_at = ?
             WHERE token_hash = ?
               AND used_at IS NULL
               AND expires_at > ?",
        )
        .bind(&now)
        .bind(token_hash)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() == 1)
    }

    pub async fn create_admin_user(
        &self,
        email: &str,
        password_hash: &str,
    ) -> Result<User, StoreError> {
        let now = now_rfc3339();
        let id = format!("usr_{}", Uuid::new_v4().simple());

        sqlx::query(
            "INSERT INTO users (id, email, password_hash, role, project_id, created_at, updated_at)
             VALUES (?, ?, ?, 'owner', ?, ?, ?)",
        )
        .bind(&id)
        .bind(email)
        .bind(password_hash)
        .bind(&self.default_project_id)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.find_user_by_id(&id)
            .await?
            .ok_or_else(|| sqlx::Error::RowNotFound.into())
    }

    pub async fn create_user(
        &self,
        email: &str,
        password_hash: &str,
        role: &str,
        project_id: &str,
    ) -> Result<User, StoreError> {
        if self.find_user_by_email(email).await?.is_some() {
            return Err(StoreError::Conflict(
                "user with this email already exists".to_string(),
            ));
        }

        let now = now_rfc3339();
        let id = format!("usr_{}", Uuid::new_v4().simple());

        sqlx::query(
            "INSERT INTO users (id, email, password_hash, role, project_id, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(email)
        .bind(password_hash)
        .bind(role)
        .bind(project_id)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.find_user_by_id(&id)
            .await?
            .ok_or_else(|| sqlx::Error::RowNotFound.into())
    }

    pub async fn find_user_by_email(&self, email: &str) -> Result<Option<User>, StoreError> {
        let user = sqlx::query_as::<_, User>(
            "SELECT id, email, password_hash, role, project_id, created_at, updated_at
             FROM users WHERE email = ?",
        )
        .bind(email)
        .fetch_optional(&self.pool)
        .await?;

        Ok(user)
    }

    pub async fn find_user_by_id(&self, user_id: &str) -> Result<Option<User>, StoreError> {
        let user = sqlx::query_as::<_, User>(
            "SELECT id, email, password_hash, role, project_id, created_at, updated_at
             FROM users WHERE id = ?",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(user)
    }

    pub async fn update_user_password_hash(
        &self,
        user_id: &str,
        password_hash: &str,
    ) -> Result<(), StoreError> {
        let now = now_rfc3339();
        sqlx::query("UPDATE users SET password_hash = ?, updated_at = ? WHERE id = ?")
            .bind(password_hash)
            .bind(now)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn create_session(&self, new_session: &NewSession) -> Result<(), StoreError> {
        let now = now_rfc3339();

        sqlx::query(
            "INSERT INTO sessions
             (id, family_id, user_id, project_id, refresh_token_hash, revoked_at, expires_at, created_at)
             VALUES (?, ?, ?, ?, ?, NULL, ?, ?)",
        )
        .bind(&new_session.id)
        .bind(&new_session.family_id)
        .bind(&new_session.user_id)
        .bind(&new_session.project_id)
        .bind(&new_session.refresh_token_hash)
        .bind(&new_session.expires_at)
        .bind(now)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn find_session_by_refresh_hash(
        &self,
        refresh_token_hash: &str,
    ) -> Result<Option<Session>, StoreError> {
        let session = sqlx::query_as::<_, Session>(
            "SELECT id, family_id, user_id, project_id, refresh_token_hash, revoked_at, expires_at, created_at
             FROM sessions
             WHERE refresh_token_hash = ?",
        )
        .bind(refresh_token_hash)
        .fetch_optional(&self.pool)
        .await?;

        Ok(session)
    }

    pub async fn find_session_by_id(&self, session_id: &str) -> Result<Option<Session>, StoreError> {
        let session = sqlx::query_as::<_, Session>(
            "SELECT id, family_id, user_id, project_id, refresh_token_hash, revoked_at, expires_at, created_at
             FROM sessions
             WHERE id = ?",
        )
        .bind(session_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(session)
    }

    pub async fn revoke_session(&self, session_id: &str) -> Result<(), StoreError> {
        let now = now_rfc3339();
        sqlx::query("UPDATE sessions SET revoked_at = COALESCE(revoked_at, ?) WHERE id = ?")
            .bind(now)
            .bind(session_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn revoke_family(&self, family_id: &str) -> Result<(), StoreError> {
        let now = now_rfc3339();
        sqlx::query("UPDATE sessions SET revoked_at = COALESCE(revoked_at, ?) WHERE family_id = ?")
            .bind(now)
            .bind(family_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn revoke_user_sessions(&self, user_id: &str) -> Result<(), StoreError> {
        let now = now_rfc3339();
        sqlx::query("UPDATE sessions SET revoked_at = COALESCE(revoked_at, ?) WHERE user_id = ?")
            .bind(now)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn create_password_reset_token(
        &self,
        user_id: &str,
        token_hash: &str,
        expires_at: &str,
    ) -> Result<(), StoreError> {
        let now = now_rfc3339();
        sqlx::query(
            "INSERT INTO password_reset_tokens (token_hash, user_id, expires_at, used_at, created_at)
             VALUES (?, ?, ?, NULL, ?)",
        )
        .bind(token_hash)
        .bind(user_id)
        .bind(expires_at)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn consume_password_reset_token(
        &self,
        token_hash: &str,
    ) -> Result<Option<String>, StoreError> {
        let now = now_rfc3339();
        let user_id = sqlx::query_scalar::<_, String>(
            "SELECT user_id
             FROM password_reset_tokens
             WHERE token_hash = ?
               AND used_at IS NULL
               AND expires_at > ?",
        )
        .bind(token_hash)
        .bind(&now)
        .fetch_optional(&self.pool)
        .await?;

        let Some(user_id) = user_id else {
            return Ok(None);
        };

        let result = sqlx::query(
            "UPDATE password_reset_tokens
             SET used_at = ?
             WHERE token_hash = ?
               AND used_at IS NULL",
        )
        .bind(&now)
        .bind(token_hash)
        .execute(&self.pool)
        .await?;

        if result.rows_affected() == 1 {
            Ok(Some(user_id))
        } else {
            Ok(None)
        }
    }

    pub async fn create_collection(
        &self,
        name: &str,
        schema_json: &str,
    ) -> Result<Collection, StoreError> {
        let now = now_rfc3339();
        let id = format!("col_{}", Uuid::new_v4().simple());

        sqlx::query(
            "INSERT INTO collections (id, name, schema_json, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(name)
        .bind(schema_json)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        let collection = sqlx::query_as::<_, Collection>(
            "SELECT id, name, schema_json, created_at, updated_at
             FROM collections WHERE id = ?",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await?;

        Ok(collection)
    }

    pub async fn list_collections(&self) -> Result<Vec<Collection>, StoreError> {
        let collections = sqlx::query_as::<_, Collection>(
            "SELECT id, name, schema_json, created_at, updated_at FROM collections ORDER BY created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(collections)
    }

    pub async fn collection_exists(&self, name: &str) -> Result<bool, StoreError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM collections WHERE name = ?")
            .bind(name)
            .fetch_one(&self.pool)
            .await?;

        Ok(count > 0)
    }

    pub async fn create_record(
        &self,
        collection_name: &str,
        project_id: &str,
        owner_id: Option<&str>,
        data_json: &str,
    ) -> Result<Record, StoreError> {
        let now = now_rfc3339();
        let id = format!("rec_{}", Uuid::new_v4().simple());

        sqlx::query(
            "INSERT INTO records (id, collection_name, project_id, owner_id, data_json, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(collection_name)
        .bind(project_id)
        .bind(owner_id)
        .bind(data_json)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.get_record(collection_name, &id, project_id)
            .await?
            .ok_or_else(|| sqlx::Error::RowNotFound.into())
    }

    pub async fn get_record(
        &self,
        collection_name: &str,
        id: &str,
        project_id: &str,
    ) -> Result<Option<Record>, StoreError> {
        let record = sqlx::query_as::<_, Record>(
            "SELECT id, collection_name, project_id, owner_id, data_json, created_at, updated_at
             FROM records
             WHERE collection_name = ? AND id = ? AND project_id = ?",
        )
        .bind(collection_name)
        .bind(id)
        .bind(project_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(record)
    }

    pub async fn update_record(
        &self,
        collection_name: &str,
        id: &str,
        project_id: &str,
        data_json: &str,
    ) -> Result<Option<Record>, StoreError> {
        let now = now_rfc3339();
        let result = sqlx::query(
            "UPDATE records
             SET data_json = ?, updated_at = ?
             WHERE collection_name = ? AND id = ? AND project_id = ?",
        )
        .bind(data_json)
        .bind(now)
        .bind(collection_name)
        .bind(id)
        .bind(project_id)
        .execute(&self.pool)
        .await?;

        if result.rows_affected() == 0 {
            return Ok(None);
        }

        self.get_record(collection_name, id, project_id).await
    }

    pub async fn delete_record(
        &self,
        collection_name: &str,
        id: &str,
        project_id: &str,
    ) -> Result<bool, StoreError> {
        let result = sqlx::query(
            "DELETE FROM records WHERE collection_name = ? AND id = ? AND project_id = ?",
        )
        .bind(collection_name)
        .bind(id)
        .bind(project_id)
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    pub async fn query_records(
        &self,
        collection_name: &str,
        project_id: &str,
        query: RecordQuery,
    ) -> Result<QueryRecordsResult, StoreError> {
        let mut records = sqlx::query_as::<_, Record>(
            "SELECT id, collection_name, project_id, owner_id, data_json, created_at, updated_at
             FROM records
             WHERE collection_name = ? AND project_id = ?",
        )
        .bind(collection_name)
        .bind(project_id)
        .fetch_all(&self.pool)
        .await?;

        if let Some(filter) = &query.filter {
            let expr = parse_filter_expr(filter)?;
            records.retain(|record| record_matches_expr(record, &expr));
        }

        let sorts = normalize_sorts(query.sort.unwrap_or_default())?;
        if !sorts.is_empty() {
            records.sort_by(|a, b| compare_records(a, b, &sorts));
        } else {
            records.sort_by(|a, b| {
                b.created_at
                    .cmp(&a.created_at)
                    .then_with(|| b.id.cmp(&a.id))
            });
        }

        let limit = query
            .limit
            .unwrap_or(DEFAULT_LIMIT)
            .clamp(1, HARD_MAX_LIMIT) as usize;

        let start = if let Some(cursor) = query.cursor.as_deref() {
            let index = records
                .iter()
                .position(|record| record.id == cursor)
                .ok_or_else(|| StoreError::InvalidQuery("invalid cursor".to_string()))?;
            index.saturating_add(1)
        } else {
            query.offset.unwrap_or(0) as usize
        };

        let mut sliced: Vec<Record> = records.into_iter().skip(start).take(limit + 1).collect();
        let has_more = sliced.len() > limit;
        if has_more {
            let _ = sliced.pop();
        }

        let next_cursor = if has_more {
            sliced.last().map(|last| last.id.clone())
        } else {
            None
        };

        Ok(QueryRecordsResult {
            records: sliced,
            next_cursor,
        })
    }

    async fn init_schema(&self) -> Result<(), StoreError> {
        let schema = r#"
        CREATE TABLE IF NOT EXISTS projects (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS users (
            id TEXT PRIMARY KEY,
            email TEXT NOT NULL UNIQUE,
            password_hash TEXT NOT NULL,
            role TEXT NOT NULL,
            project_id TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (project_id) REFERENCES projects(id)
        );

        CREATE TABLE IF NOT EXISTS sessions (
            id TEXT PRIMARY KEY,
            family_id TEXT NOT NULL,
            user_id TEXT NOT NULL,
            project_id TEXT NOT NULL,
            refresh_token_hash TEXT NOT NULL UNIQUE,
            revoked_at TEXT,
            expires_at TEXT NOT NULL,
            created_at TEXT NOT NULL,
            FOREIGN KEY (user_id) REFERENCES users(id)
        );

        CREATE INDEX IF NOT EXISTS idx_sessions_family_id ON sessions(family_id);

        CREATE TABLE IF NOT EXISTS collections (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL UNIQUE,
            schema_json TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS records (
            id TEXT PRIMARY KEY,
            collection_name TEXT NOT NULL,
            project_id TEXT NOT NULL,
            owner_id TEXT,
            data_json TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (collection_name) REFERENCES collections(name) ON DELETE CASCADE
        );

        CREATE INDEX IF NOT EXISTS idx_records_project_collection_created
            ON records(project_id, collection_name, created_at DESC);

        CREATE TABLE IF NOT EXISTS bootstrap_tokens (
            token_hash TEXT PRIMARY KEY,
            expires_at TEXT NOT NULL,
            used_at TEXT,
            created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS password_reset_tokens (
            token_hash TEXT PRIMARY KEY,
            user_id TEXT NOT NULL,
            expires_at TEXT NOT NULL,
            used_at TEXT,
            created_at TEXT NOT NULL,
            FOREIGN KEY (user_id) REFERENCES users(id)
        );

        CREATE INDEX IF NOT EXISTS idx_password_reset_user_id
            ON password_reset_tokens(user_id);

        CREATE TABLE IF NOT EXISTS audit_logs (
            id TEXT PRIMARY KEY,
            action TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        "#;

        for statement in schema.split(';') {
            let sql = statement.trim();
            if sql.is_empty() {
                continue;
            }
            sqlx::query(sql).execute(&self.pool).await?;
        }

        Ok(())
    }

    async fn ensure_default_project(&self) -> Result<(), StoreError> {
        let now = now_rfc3339();
        sqlx::query(
            "INSERT OR IGNORE INTO projects (id, name, created_at) VALUES (?, 'Default Project', ?)",
        )
        .bind(&self.default_project_id)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

fn now_rfc3339() -> String {
    Utc::now().to_rfc3339()
}

fn normalize_sorts(sorts: Vec<SortSpec>) -> Result<Vec<SortSpec>, StoreError> {
    let mut normalized = Vec::with_capacity(sorts.len());
    for mut spec in sorts {
        if spec.field.trim().is_empty() {
            return Err(StoreError::InvalidQuery(
                "sort field cannot be empty".to_string(),
            ));
        }

        let direction = spec
            .direction
            .as_deref()
            .unwrap_or("asc")
            .to_ascii_lowercase();

        if direction != "asc" && direction != "desc" {
            return Err(StoreError::InvalidQuery(format!(
                "invalid sort direction: {direction}"
            )));
        }

        spec.direction = Some(direction);
        normalized.push(spec);
    }

    Ok(normalized)
}

fn compare_records(a: &Record, b: &Record, sorts: &[SortSpec]) -> Ordering {
    let payload_a: Value = serde_json::from_str(&a.data_json).unwrap_or(Value::Null);
    let payload_b: Value = serde_json::from_str(&b.data_json).unwrap_or(Value::Null);

    for spec in sorts {
        let left = field_value(a, &payload_a, &spec.field);
        let right = field_value(b, &payload_b, &spec.field);

        let ord = compare_json_value(&left, &right);
        if ord != Ordering::Equal {
            let dir = spec
                .direction
                .as_deref()
                .unwrap_or("asc")
                .to_ascii_lowercase();
            return if dir == "desc" { ord.reverse() } else { ord };
        }
    }

    a.id.cmp(&b.id)
}

fn field_value(record: &Record, payload: &Value, field: &str) -> Value {
    match field {
        "id" => Value::String(record.id.clone()),
        "created_at" => Value::String(record.created_at.clone()),
        "updated_at" => Value::String(record.updated_at.clone()),
        "owner_id" => record
            .owner_id
            .clone()
            .map(Value::String)
            .unwrap_or(Value::Null),
        "project_id" => Value::String(record.project_id.clone()),
        _ => payload
            .pointer(&format!("/{}", field.replace('.', "/")))
            .cloned()
            .unwrap_or(Value::Null),
    }
}

fn compare_json_value(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Number(la), Value::Number(lb)) => {
            let la = la.as_f64().unwrap_or(0.0);
            let lb = lb.as_f64().unwrap_or(0.0);
            la.partial_cmp(&lb).unwrap_or(Ordering::Equal)
        }
        (Value::String(la), Value::String(lb)) => la.cmp(lb),
        (Value::Bool(la), Value::Bool(lb)) => la.cmp(lb),
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Less,
        (_, Value::Null) => Ordering::Greater,
        _ => a.to_string().cmp(&b.to_string()),
    }
}

fn parse_filter_expr(raw: &Value) -> Result<FilterExpr, StoreError> {
    let mut predicate_count = 0usize;
    let expr = parse_filter_expr_inner(raw, 0, &mut predicate_count)?;
    Ok(expr)
}

fn parse_filter_expr_inner(
    raw: &Value,
    depth: usize,
    predicate_count: &mut usize,
) -> Result<FilterExpr, StoreError> {
    if depth > MAX_FILTER_DEPTH {
        return Err(StoreError::InvalidQuery(format!(
            "filter depth exceeds max {MAX_FILTER_DEPTH}"
        )));
    }

    let obj = raw
        .as_object()
        .ok_or_else(|| StoreError::InvalidQuery("filter must be an object".to_string()))?;

    if obj.is_empty() {
        return Err(StoreError::InvalidQuery(
            "filter object cannot be empty".to_string(),
        ));
    }

    if obj.len() == 1 {
        if let Some(and_value) = obj.get("and") {
            return parse_logical_filter(and_value, depth, predicate_count, true);
        }
        if let Some(or_value) = obj.get("or") {
            return parse_logical_filter(or_value, depth, predicate_count, false);
        }
    }

    if obj.contains_key("field") || obj.contains_key("op") || obj.contains_key("value") {
        return parse_explicit_predicate(obj, predicate_count);
    }

    let mut predicates = Vec::new();
    for (field, condition) in obj {
        if field.trim().is_empty() {
            return Err(StoreError::InvalidQuery(
                "filter field cannot be empty".to_string(),
            ));
        }

        match condition {
            Value::Object(condition_obj) => {
                let mut field_predicates = Vec::new();
                for (op, value) in condition_obj {
                    let parsed_op = parse_filter_op(op).ok_or_else(|| {
                        StoreError::InvalidQuery(format!("unknown filter operator: {op}"))
                    })?;
                    field_predicates.push(build_predicate(field, parsed_op, value.clone(), predicate_count)?);
                }

                if field_predicates.is_empty() {
                    return Err(StoreError::InvalidQuery(format!(
                        "field '{field}' has empty operator object"
                    )));
                }

                if field_predicates.len() == 1 {
                    predicates.push(field_predicates.remove(0));
                } else {
                    predicates.push(FilterExpr::And(field_predicates));
                }
            }
            _ => {
                predicates.push(build_predicate(
                    field,
                    FilterOp::Eq,
                    condition.clone(),
                    predicate_count,
                )?);
            }
        }
    }

    if predicates.len() == 1 {
        Ok(predicates.remove(0))
    } else {
        Ok(FilterExpr::And(predicates))
    }
}

fn parse_logical_filter(
    raw: &Value,
    depth: usize,
    predicate_count: &mut usize,
    is_and: bool,
) -> Result<FilterExpr, StoreError> {
    let items = raw.as_array().ok_or_else(|| {
        StoreError::InvalidQuery("logical filter expects an array".to_string())
    })?;

    if items.is_empty() {
        return Err(StoreError::InvalidQuery(
            "logical filter cannot be empty".to_string(),
        ));
    }

    let mut nodes = Vec::with_capacity(items.len());
    for item in items {
        nodes.push(parse_filter_expr_inner(item, depth + 1, predicate_count)?);
    }

    if is_and {
        Ok(FilterExpr::And(nodes))
    } else {
        Ok(FilterExpr::Or(nodes))
    }
}

fn parse_explicit_predicate(
    obj: &Map<String, Value>,
    predicate_count: &mut usize,
) -> Result<FilterExpr, StoreError> {
    let field = obj
        .get("field")
        .and_then(Value::as_str)
        .ok_or_else(|| StoreError::InvalidQuery("filter.field must be a string".to_string()))?;

    let op = obj
        .get("op")
        .and_then(Value::as_str)
        .ok_or_else(|| StoreError::InvalidQuery("filter.op must be a string".to_string()))?;

    let value = obj.get("value").cloned().unwrap_or(Value::Null);
    let parsed_op = parse_filter_op(op)
        .ok_or_else(|| StoreError::InvalidQuery(format!("unknown filter operator: {op}")))?;
    build_predicate(field, parsed_op, value, predicate_count)
}

fn build_predicate(
    field: &str,
    op: FilterOp,
    value: Value,
    predicate_count: &mut usize,
) -> Result<FilterExpr, StoreError> {
    *predicate_count += 1;
    if *predicate_count > MAX_FILTER_PREDICATES {
        return Err(StoreError::InvalidQuery(format!(
            "predicate count exceeds max {MAX_FILTER_PREDICATES}"
        )));
    }

    Ok(FilterExpr::Predicate(FilterPredicate {
        field: field.to_string(),
        op,
        value,
    }))
}

fn parse_filter_op(raw: &str) -> Option<FilterOp> {
    match raw.to_ascii_lowercase().as_str() {
        "eq" => Some(FilterOp::Eq),
        "ne" => Some(FilterOp::Ne),
        "lt" => Some(FilterOp::Lt),
        "lte" => Some(FilterOp::Lte),
        "gt" => Some(FilterOp::Gt),
        "gte" => Some(FilterOp::Gte),
        "in" => Some(FilterOp::In),
        "like" => Some(FilterOp::Like),
        "contains" => Some(FilterOp::Contains),
        _ => None,
    }
}

fn record_matches_expr(record: &Record, expr: &FilterExpr) -> bool {
    let payload: Value = serde_json::from_str(&record.data_json).unwrap_or(Value::Null);
    record_matches_expr_with_payload(record, &payload, expr)
}

fn record_matches_expr_with_payload(record: &Record, payload: &Value, expr: &FilterExpr) -> bool {
    match expr {
        FilterExpr::And(items) => items
            .iter()
            .all(|item| record_matches_expr_with_payload(record, payload, item)),
        FilterExpr::Or(items) => items
            .iter()
            .any(|item| record_matches_expr_with_payload(record, payload, item)),
        FilterExpr::Predicate(predicate) => {
            let actual = field_value(record, payload, &predicate.field);
            match predicate.op {
                FilterOp::Eq => actual == predicate.value,
                FilterOp::Ne => actual != predicate.value,
                FilterOp::Lt => compare_json_value(&actual, &predicate.value) == Ordering::Less,
                FilterOp::Lte => {
                    let ord = compare_json_value(&actual, &predicate.value);
                    ord == Ordering::Less || ord == Ordering::Equal
                }
                FilterOp::Gt => compare_json_value(&actual, &predicate.value) == Ordering::Greater,
                FilterOp::Gte => {
                    let ord = compare_json_value(&actual, &predicate.value);
                    ord == Ordering::Greater || ord == Ordering::Equal
                }
                FilterOp::In => predicate
                    .value
                    .as_array()
                    .map(|items| items.iter().any(|candidate| candidate == &actual))
                    .unwrap_or(false),
                FilterOp::Like => match (actual.as_str(), predicate.value.as_str()) {
                    (Some(left), Some(pattern)) => like_match(left, pattern),
                    _ => false,
                },
                FilterOp::Contains => match &actual {
                    Value::String(text) => predicate
                        .value
                        .as_str()
                        .map(|needle| text.contains(needle))
                        .unwrap_or(false),
                    Value::Array(items) => items.iter().any(|item| item == &predicate.value),
                    _ => false,
                },
            }
        }
    }
}

fn like_match(value: &str, pattern: &str) -> bool {
    let value_chars = value.chars().collect::<Vec<_>>();
    let pattern_chars = pattern.chars().collect::<Vec<_>>();
    let mut dp = vec![vec![false; pattern_chars.len() + 1]; value_chars.len() + 1];
    dp[0][0] = true;

    for index in 1..=pattern_chars.len() {
        if pattern_chars[index - 1] == '%' {
            dp[0][index] = dp[0][index - 1];
        }
    }

    for i in 1..=value_chars.len() {
        for j in 1..=pattern_chars.len() {
            match pattern_chars[j - 1] {
                '%' => {
                    dp[i][j] = dp[i][j - 1] || dp[i - 1][j];
                }
                '_' => {
                    dp[i][j] = dp[i - 1][j - 1];
                }
                expected => {
                    dp[i][j] = dp[i - 1][j - 1] && value_chars[i - 1] == expected;
                }
            }
        }
    }

    dp[value_chars.len()][pattern_chars.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Utc};
    use serde_json::json;
    use vortabase_core::config::StarterConfig;

    fn test_config(test_name: &str) -> StarterConfig {
        let mut config = StarterConfig::new_with_secret("test-secret".to_string());
        let db_name = format!("vortabase_store_{test_name}_{}.db", Uuid::new_v4().simple());
        let db_path = std::env::temp_dir().join(db_name);
        config.sqlite.path = db_path.to_string_lossy().into_owned();
        config
    }

    #[tokio::test]
    async fn query_supports_operators_sort_and_cursor() {
        let config = test_config("query_supports_operators_sort_and_cursor");
        let store = SqliteStore::connect(&config).await.expect("store should connect");
        let project_id = store.default_project_id().to_string();

        store
            .create_collection("tasks", r#"{"fields":[]}"#)
            .await
            .expect("create collection should succeed");

        store
            .create_record(
                "tasks",
                &project_id,
                Some("usr_1"),
                &json!({"title":"Alpha","priority":1,"status":"open","note":"todo alpha","tags":["backend"]})
                    .to_string(),
            )
            .await
            .expect("create first record should succeed");
        store
            .create_record(
                "tasks",
                &project_id,
                Some("usr_1"),
                &json!({"title":"Beta","priority":3,"status":"open","note":"ship_beta","tags":["frontend","urgent"]})
                    .to_string(),
            )
            .await
            .expect("create second record should succeed");
        store
            .create_record(
                "tasks",
                &project_id,
                Some("usr_1"),
                &json!({"title":"Gamma","priority":2,"status":"closed","note":"gamma","tags":["backend"]})
                    .to_string(),
            )
            .await
            .expect("create third record should succeed");
        store
            .create_record(
                "tasks",
                &project_id,
                Some("usr_1"),
                &json!({"title":"Delta","priority":2,"status":"open","note":"task_delta","tags":["ops"]})
                    .to_string(),
            )
            .await
            .expect("create fourth record should succeed");

        let first_page = store
            .query_records(
                "tasks",
                &project_id,
                RecordQuery {
                    filter: Some(json!({
                        "and": [
                            {"status": {"eq": "open"}},
                            {"priority": {"gte": 2}},
                            {"note": {"like": "%ta%"}}
                        ]
                    })),
                    sort: Some(vec![
                        SortSpec {
                            field: "priority".to_string(),
                            direction: Some("desc".to_string()),
                        },
                        SortSpec {
                            field: "title".to_string(),
                            direction: Some("asc".to_string()),
                        },
                    ]),
                    limit: Some(1),
                    cursor: None,
                    offset: None,
                    select: None,
                },
            )
            .await
            .expect("query should succeed");

        assert_eq!(first_page.records.len(), 1);
        let first_payload: Value =
            serde_json::from_str(&first_page.records[0].data_json).expect("valid json payload");
        assert_eq!(first_payload["title"], "Beta");
        assert!(first_page.next_cursor.is_some());

        let second_page = store
            .query_records(
                "tasks",
                &project_id,
                RecordQuery {
                    filter: Some(json!({
                        "and": [
                            {"status": {"eq": "open"}},
                            {"priority": {"gte": 2}},
                            {"note": {"like": "%ta%"}}
                        ]
                    })),
                    sort: Some(vec![
                        SortSpec {
                            field: "priority".to_string(),
                            direction: Some("desc".to_string()),
                        },
                        SortSpec {
                            field: "title".to_string(),
                            direction: Some("asc".to_string()),
                        },
                    ]),
                    limit: Some(1),
                    cursor: first_page.next_cursor.clone(),
                    offset: None,
                    select: None,
                },
            )
            .await
            .expect("query with cursor should succeed");

        assert_eq!(second_page.records.len(), 1);
        let second_payload: Value =
            serde_json::from_str(&second_page.records[0].data_json).expect("valid json payload");
        assert_eq!(second_payload["title"], "Delta");
    }

    #[tokio::test]
    async fn query_rejects_invalid_sort_direction() {
        let config = test_config("query_rejects_invalid_sort_direction");
        let store = SqliteStore::connect(&config).await.expect("store should connect");
        let project_id = store.default_project_id().to_string();

        store
            .create_collection("tasks", r#"{"fields":[]}"#)
            .await
            .expect("create collection should succeed");

        let error = store
            .query_records(
                "tasks",
                &project_id,
                RecordQuery {
                    filter: None,
                    sort: Some(vec![SortSpec {
                        field: "title".to_string(),
                        direction: Some("up".to_string()),
                    }]),
                    limit: None,
                    cursor: None,
                    offset: None,
                    select: None,
                },
            )
            .await
            .expect_err("query should fail");

        assert!(matches!(error, StoreError::InvalidQuery(_)));
    }

    #[tokio::test]
    async fn password_reset_tokens_are_one_time_and_revoke_sessions() {
        let config = test_config("password_reset_tokens_are_one_time_and_revoke_sessions");
        let store = SqliteStore::connect(&config).await.expect("store should connect");
        let project_id = store.default_project_id().to_string();

        let user = store
            .create_user("u@example.com", "hash", "viewer", &project_id)
            .await
            .expect("create user should succeed");

        let session = NewSession {
            id: "ses_test".to_string(),
            family_id: "fam_test".to_string(),
            user_id: user.id.clone(),
            project_id,
            refresh_token_hash: "refresh_hash".to_string(),
            expires_at: (Utc::now() + Duration::hours(1)).to_rfc3339(),
        };
        store
            .create_session(&session)
            .await
            .expect("create session should succeed");

        store
            .create_password_reset_token(
                &user.id,
                "token_hash_1",
                &(Utc::now() + Duration::minutes(10)).to_rfc3339(),
            )
            .await
            .expect("create password token should succeed");

        let consumed_user = store
            .consume_password_reset_token("token_hash_1")
            .await
            .expect("consume token should succeed");
        assert_eq!(consumed_user.as_deref(), Some(user.id.as_str()));

        let consumed_again = store
            .consume_password_reset_token("token_hash_1")
            .await
            .expect("reconsume token should succeed");
        assert!(consumed_again.is_none());

        store
            .update_user_password_hash(&user.id, "next_hash")
            .await
            .expect("password update should succeed");
        store
            .revoke_user_sessions(&user.id)
            .await
            .expect("revoke user sessions should succeed");

        let session_after = store
            .find_session_by_id("ses_test")
            .await
            .expect("find session should succeed")
            .expect("session must exist");
        assert!(session_after.revoked_at.is_some());
    }
}
