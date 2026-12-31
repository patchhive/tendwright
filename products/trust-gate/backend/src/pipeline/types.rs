// types.rs — Helpers that the route handlers share

pub type ApiError = (axum::http::StatusCode, axum::Json<serde_json::Value>);

pub fn api_error(status: axum::http::StatusCode, message: impl Into<String>) -> ApiError {
    (
        status,
        axum::Json(serde_json::json!({ "error": message.into() })),
    )
}

pub fn normalize_ai_source(value: &str, fallback: &str) -> String {
    if value.trim().is_empty() {
        fallback.into()
    } else {
        value.trim().to_string()
    }
}
