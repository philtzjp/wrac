use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
pub(crate) struct RegisterRequest<'a> {
    pub(crate) license_key: &'a str,
    pub(crate) plugin_id: &'a str,
    pub(crate) machine_id: &'a str,
}

/// `expires_at` is also returned, but the verified `exp` claim is the only expiry the
/// plugin trusts, so it is not read here.
#[derive(Debug, Deserialize)]
pub(crate) struct RegisterResponse {
    pub(crate) token: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct DeregisterRequest<'a> {
    pub(crate) license_key: &'a str,
    pub(crate) machine_id: &'a str,
}

/// RFC 9457 problem details returned by the server on errors.
#[derive(Debug, Deserialize)]
pub(crate) struct ProblemDetails {
    pub(crate) detail: Option<String>,
}
