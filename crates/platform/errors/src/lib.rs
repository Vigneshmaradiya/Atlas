use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

/// Error returned by every API handler. Renders as
/// `{"error": {"code": "...", "message": "..."}}` with a matching status. Optional extras: `field` (which input a 422 is
/// about) and `permission` (what a 403 lacks); the API's request middleware adds `request_id`.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("{0}")]
    Validation(String),
    /// A 422 about one input: `field` is the JSON key in the request body, so a form can mark that field.
    #[error("{message}")]
    Invalid { field: String, message: String },
    #[error("authentication required")]
    Unauthorized,
    /// Sign-in failed. One message for every cause (unknown email, wrong password, disabled account), so it reveals nothing.
    #[error("invalid email or password")]
    InvalidCredentials,
    /// The password is right but is a temporary one: the caller must send a new password too (ADR 0021).
    #[error("choose a new password to continue")]
    PasswordChangeRequired,
    /// The password is right and two-step verification is on: the caller must send `code` too (ADR 0047).
    #[error("enter your verification code to continue")]
    MfaRequired,
    /// Too many recent attempts (429).
    #[error("too many attempts, try again later")]
    TooManyRequests,
    /// The tenant used up its API allowance (429). Carries the seconds until a request would pass, sent as `Retry-After`.
    #[error("rate limit exceeded, try again later")]
    RateLimited(u64),
    /// The request body is over the limit (413).
    #[error("the request body is too large")]
    PayloadTooLarge,
    #[error("not permitted")]
    Forbidden,
    /// A 403 that names the permission the caller lacks (the caller can already read their own permission list).
    #[error("not permitted")]
    MissingPermission(String),
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("{0}")]
    Conflict(String),
    /// A dependency the request needs is not available or not configured (503). The message is safe to show.
    #[error("{0}")]
    Unavailable(String),
    /// Detail is logged, never sent to the client.
    #[error("internal error: {0}")]
    Internal(String),
}

impl ApiError {
    pub fn internal(e: impl std::fmt::Display) -> Self {
        Self::Internal(e.to_string())
    }

    pub fn invalid(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Invalid {
            field: field.into(),
            message: message.into(),
        }
    }

    fn parts(&self) -> (StatusCode, &'static str, String) {
        match self {
            Self::Invalid { message, .. } => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_failed",
                message.clone(),
            ),
            Self::Validation(m) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_failed",
                m.clone(),
            ),
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized", self.to_string()),
            Self::InvalidCredentials => (
                StatusCode::UNAUTHORIZED,
                "invalid_credentials",
                self.to_string(),
            ),
            Self::PasswordChangeRequired => (
                StatusCode::FORBIDDEN,
                "password_change_required",
                self.to_string(),
            ),
            Self::MfaRequired => (StatusCode::UNAUTHORIZED, "mfa_required", self.to_string()),
            Self::TooManyRequests => (
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                self.to_string(),
            ),
            Self::RateLimited(_) => (
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                self.to_string(),
            ),
            Self::PayloadTooLarge => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                self.to_string(),
            ),
            Self::Forbidden | Self::MissingPermission(_) => {
                (StatusCode::FORBIDDEN, "forbidden", self.to_string())
            }
            Self::NotFound(_) => (StatusCode::NOT_FOUND, "not_found", self.to_string()),
            Self::Conflict(m) => (StatusCode::CONFLICT, "conflict", m.clone()),
            Self::Unavailable(m) => (StatusCode::SERVICE_UNAVAILABLE, "unavailable", m.clone()),
            Self::Internal(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "internal server error".into(),
            ),
        }
    }
}

/// Database failures map in one place: constraint violations are the caller's problem (and say
/// nothing about our schema); anything else is internal.
impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        match e.as_database_error().and_then(|d| d.code()).as_deref() {
            Some("23505") => Self::Conflict("already exists".into()),
            Some("23503") => Self::Validation("a referenced record does not exist".into()),
            // Raised by our own trigger (demo organisations have a user ceiling, ADR 0042): its message is written to be shown.
            Some("53400") => Self::Conflict(
                e.as_database_error()
                    .map_or_else(String::new, |d| d.message().to_owned()),
            ),
            _ => Self::internal(e),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        if let Self::Internal(detail) = &self {
            tracing::error!(%detail, "internal error");
        }
        let (status, code, message) = self.parts();
        let mut error = json!({ "code": code, "message": message });
        match &self {
            Self::Invalid { field, .. } => error["field"] = field.as_str().into(),
            Self::MissingPermission(p) => error["permission"] = p.as_str().into(),
            _ => {}
        }
        let mut res = (status, Json(json!({ "error": error }))).into_response();
        if let Self::RateLimited(secs) = self {
            res.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                axum::http::HeaderValue::from(secs.max(1)),
            );
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_error_hides_detail() {
        let (status, code, message) = ApiError::internal("db password leaked").parts();
        assert_eq!(
            (status, code),
            (StatusCode::INTERNAL_SERVER_ERROR, "internal")
        );
        assert!(!message.contains("password"));
    }

    #[test]
    fn rate_limit_sends_retry_after() {
        let res = ApiError::RateLimited(7).into_response();
        assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(res.headers()["retry-after"], "7");
        assert_eq!(
            ApiError::PayloadTooLarge.parts().0,
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }

    #[tokio::test]
    async fn field_and_permission_are_extra_optional_keys() {
        async fn body(e: ApiError) -> serde_json::Value {
            let b = axum::body::to_bytes(e.into_response().into_body(), 4096)
                .await
                .unwrap();
            serde_json::from_slice(&b).unwrap()
        }
        let v = body(validate::code("bad code!", "supplier code", 20, true).unwrap_err()).await;
        assert_eq!(v["error"]["code"], "validation_failed");
        assert_eq!(v["error"]["field"], "code");
        let v = body(ApiError::MissingPermission("stock.write".into())).await;
        assert_eq!(v["error"]["code"], "forbidden");
        assert_eq!(v["error"]["permission"], "stock.write");
        // Plain errors keep exactly the old shape.
        assert_eq!(
            body(ApiError::NotFound("x")).await["error"]
                .as_object()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn not_found_maps_to_404() {
        assert_eq!(
            ApiError::NotFound("product").parts().0,
            StatusCode::NOT_FOUND
        );
    }
}

/// Input checks shared by every domain crate; each returns the cleaned value.
pub mod validate {
    /// `%q%` for an ILIKE search, with LIKE wildcards escaped so a search for "50%" finds "50%", not everything.
    /// Blank text means no search (`None`).
    pub fn like_pattern(q: Option<&str>) -> Option<String> {
        q.map(str::trim).filter(|q| !q.is_empty()).map(|q| {
            format!(
                "%{}%",
                q.replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            )
        })
    }

    use super::ApiError;

    /// Trimmed, 1..=max characters.
    pub fn name(raw: &str, max: usize) -> Result<String, ApiError> {
        name_in(raw, max, "name")
    }

    /// `name`, for a request whose key is not `name` (the 422 then marks that field).
    pub fn name_in(raw: &str, max: usize, field: &str) -> Result<String, ApiError> {
        let name = raw.trim();
        if name.is_empty() || name.chars().count() > max {
            return Err(ApiError::invalid(
                field,
                format!("name must be 1-{max} characters"),
            ));
        }
        Ok(name.to_owned())
    }

    /// Trimmed, upper-cased identifier: 1..=max characters, starting with a letter or digit, then
    /// letters, digits and (if `punct`) `.` `_` `-`.
    pub fn code(raw: &str, what: &str, max: usize, punct: bool) -> Result<String, ApiError> {
        let code = raw.trim().to_uppercase();
        let ok = !code.is_empty()
            && code.len() <= max
            && code
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric())
            && code
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || (punct && matches!(c, '.' | '_' | '-')));
        if ok {
            Ok(code)
        } else {
            let allowed = if punct {
                "letters, digits, '.', '_' or '-'"
            } else {
                "letters or digits"
            };
            // The request key is the last word of the label ("supplier code" is `code`, "sku" is `sku`).
            Err(ApiError::invalid(
                what.rsplit(' ').next().unwrap_or(what),
                format!(
                    "{what} must be 1-{max} characters: {allowed}, starting with a letter or digit"
                ),
            ))
        }
    }
}
