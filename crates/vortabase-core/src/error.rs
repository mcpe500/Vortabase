use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::envelope::{ApiErrorBody, ApiErrorEnvelope};

pub type AppResult<T> = Result<T, HttpError>;

#[derive(Debug)]
pub struct HttpError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub hint: Option<String>,
    pub trace_id: String,
}

impl HttpError {
    pub fn new(
        status: StatusCode,
        code: &'static str,
        message: impl Into<String>,
        hint: Option<String>,
        trace_id: impl Into<String>,
    ) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            hint,
            trace_id: trace_id.into(),
        }
    }

    pub fn bad_request(
        code: &'static str,
        message: impl Into<String>,
        hint: Option<String>,
        trace_id: impl Into<String>,
    ) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message, hint, trace_id)
    }

    pub fn unauthorized(message: impl Into<String>, trace_id: impl Into<String>) -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "UNAUTHORIZED",
            message,
            Some("Provide a valid bearer token".to_string()),
            trace_id,
        )
    }

    pub fn forbidden(message: impl Into<String>, trace_id: impl Into<String>) -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            message,
            None,
            trace_id,
        )
    }

    pub fn not_found(message: impl Into<String>, trace_id: impl Into<String>) -> Self {
        Self::new(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            message,
            None,
            trace_id,
        )
    }

    pub fn conflict(message: impl Into<String>, trace_id: impl Into<String>) -> Self {
        Self::new(
            StatusCode::CONFLICT,
            "CONFLICT",
            message,
            None,
            trace_id,
        )
    }

    pub fn internal(message: impl Into<String>, trace_id: impl Into<String>) -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            message,
            Some("See server logs with trace_id".to_string()),
            trace_id,
        )
    }

    pub fn mode_unsupported(message: impl Into<String>, trace_id: impl Into<String>) -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "MODE_UNSUPPORTED",
            message,
            Some("Endpoint is unavailable in starter mode".to_string()),
            trace_id,
        )
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(ApiErrorEnvelope {
                error: ApiErrorBody {
                    code: self.code,
                    message: self.message,
                    hint: self.hint,
                    trace_id: self.trace_id,
                },
            }),
        )
            .into_response()
    }
}
