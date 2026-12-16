use ed25519_dalek::VerifyingKey;
use serde::Deserialize;

use super::LicensedPlugin;

#[derive(Debug, Deserialize)]
pub(crate) struct TokenHeader {
    pub(crate) alg: String,
    pub(crate) typ: Option<String>,
    pub(crate) kid: Option<String>,
}

/// Claims of a verified license token.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TokenClaims {
    pub license_key: String,
    pub plugin_id: String,
    pub machine_id: String,
    #[serde(default)]
    pub user_name: Option<String>,
    #[serde(default, alias = "latestVersion")]
    pub latest_version: Option<String>,
    pub iss: String,
    pub aud: String,
    pub iat: u64,
    pub exp: u64,
}

/// What a token must match to be accepted on this machine for this plugin.
#[derive(Debug, Clone, Copy)]
pub struct TokenExpectation<'a> {
    pub public_key: &'a VerifyingKey,
    pub plugin: LicensedPlugin,
    pub machine_id: &'a str,
    pub license_key: &'a str,
    pub now_unix_seconds: u64,
}
