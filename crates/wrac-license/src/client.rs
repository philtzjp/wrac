//! License server calls. Blocking; run them only on worker threads.

use std::time::Duration;

use crate::config::{HTTP_TIMEOUT_SECONDS, license_server_url};
use crate::types::{
    DeregisterRequest, LicenseServerClient, LicenseServerError, ProblemDetails, RegisterRequest,
    RegisterResponse,
};

const MAX_RESPONSE_BYTES: u64 = 64 * 1024;

impl LicenseServerClient {
    pub(crate) fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(HTTP_TIMEOUT_SECONDS)))
            // Error statuses carry problem details that are mapped below.
            .http_status_as_error(false)
            .build()
            .new_agent();
        Self {
            base_url: license_server_url(),
            agent,
        }
    }

    /// Returns the issued token. The caller verifies it before trusting it.
    pub(crate) fn register(
        &self,
        request: &RegisterRequest<'_>,
    ) -> Result<String, LicenseServerError> {
        let body = self.post("/api/register", request)?;
        let response: RegisterResponse = serde_json::from_str(&body)
            .map_err(|error| LicenseServerError::InvalidResponse(error.to_string()))?;
        Ok(response.token)
    }

    pub(crate) fn deregister(
        &self,
        request: &DeregisterRequest<'_>,
    ) -> Result<(), LicenseServerError> {
        self.post("/api/deregister", request).map(|_| ())
    }

    fn post(
        &self,
        path: &str,
        request: &impl serde::Serialize,
    ) -> Result<String, LicenseServerError> {
        let request_body = serde_json::to_string(request)
            .map_err(|error| LicenseServerError::InvalidResponse(error.to_string()))?;
        let mut response = self
            .agent
            .post(format!("{}{path}", self.base_url))
            .header("content-type", "application/json")
            .header("accept", "application/json")
            .send(request_body)
            .map_err(|error| LicenseServerError::Transport(error.to_string()))?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_string()
            .map_err(|error| LicenseServerError::Transport(error.to_string()))?;
        if (200..300).contains(&status) {
            return Ok(body);
        }
        Err(map_error_status(status, &body))
    }
}

fn map_error_status(status: u16, body: &str) -> LicenseServerError {
    let detail = serde_json::from_str::<ProblemDetails>(body)
        .ok()
        .and_then(|problem| problem.detail)
        .unwrap_or_default();
    match status {
        400 => LicenseServerError::InvalidRequest { detail },
        403 => LicenseServerError::Forbidden { detail },
        404 => LicenseServerError::UnknownLicenseKey,
        409 => LicenseServerError::DeviceLimitReached,
        429 => LicenseServerError::RateLimited,
        _ => LicenseServerError::UnexpectedStatus { status, detail },
    }
}

#[cfg(test)]
mod tests {
    use super::map_error_status;
    use crate::types::LicenseServerError;

    #[test]
    fn maps_contract_statuses() {
        let problem = r#"{"type":"about:blank","title":"Forbidden","detail":"revoked"}"#;
        assert_eq!(
            map_error_status(403, problem),
            LicenseServerError::Forbidden {
                detail: "revoked".to_string()
            }
        );
        assert_eq!(
            map_error_status(404, ""),
            LicenseServerError::UnknownLicenseKey
        );
        assert_eq!(
            map_error_status(409, ""),
            LicenseServerError::DeviceLimitReached
        );
        assert_eq!(map_error_status(429, ""), LicenseServerError::RateLimited);
        assert!(matches!(
            map_error_status(500, "oops"),
            LicenseServerError::UnexpectedStatus { status: 500, .. }
        ));
    }
}
