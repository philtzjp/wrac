//! Values fixed at build time. See `build.rs`.

use ed25519_dalek::VerifyingKey;

use crate::types::PublicKeyError;

include!(concat!(
    env!("OUT_DIR"),
    "/embedded_license_configuration.rs"
));

/// Issuer every token must carry, independent of which server URL the build talks to.
pub const TOKEN_ISSUER: &str = "https://license.philtz.com";
/// JOSE `typ` of license tokens.
pub const TOKEN_TYPE: &str = "wrac-license+jwt";
/// Refresh the token when it expires within this many seconds.
pub(crate) const REFRESH_WINDOW_SECONDS: u64 = 7 * 24 * 60 * 60;
/// Minimum interval between automatic refresh attempts after a failure.
pub(crate) const REFRESH_RETRY_INTERVAL_SECONDS: u64 = 10 * 60;
pub(crate) const HTTP_TIMEOUT_SECONDS: u64 = 15;
pub(crate) const UPDATE_CACHE_TTL_SECONDS: u64 = 24 * 60 * 60;
pub(crate) const UPDATE_RETRY_INTERVAL_SECONDS: u64 = 10 * 60;
pub(crate) const UPDATE_HTTP_TIMEOUT_SECONDS: u64 = 5;

pub(crate) fn embedded_public_key() -> Result<VerifyingKey, PublicKeyError> {
    let bytes = EMBEDDED_PUBLIC_KEY_BYTES.ok_or(PublicKeyError::NotConfigured)?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| PublicKeyError::InvalidPoint)
}

pub(crate) fn license_server_url() -> &'static str {
    LICENSE_SERVER_URL
}

pub(crate) fn plugin_versions_url() -> &'static str {
    PLUGIN_VERSIONS_URL
}
