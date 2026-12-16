use serde::Serialize;

use super::{LicenseStoreError, MachineIdError, PublicKeyError, TokenVerificationError};

/// Why the plugin is currently not allowed to produce audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnlicensedReason {
    NotRegistered,
    TokenRejected(TokenVerificationError),
    MachineIdUnavailable(MachineIdError),
    StoreUnavailable(LicenseStoreError),
    PublicKeyInvalid(PublicKeyError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LicenseStatus {
    Licensed {
        expires_at: u64,
        registered_name: Option<String>,
        latest_version: Option<String>,
    },
    Unlicensed(UnlicensedReason),
}

/// What the GUI receives from `get_license_state`, `register_license`, and
/// `deregister_license`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseStateSnapshot {
    pub licensed: bool,
    /// Stable machine-readable reason, `None` when licensed.
    pub reason: Option<&'static str>,
    /// Human-readable status line for the license sheet.
    pub message: String,
    pub license_key: Option<String>,
    pub registered_name: Option<String>,
    pub latest_version: Option<String>,
    pub expires_at: Option<u64>,
    pub busy: bool,
    /// Error of the last register, deregister, or refresh attempt, if it failed.
    pub error: Option<String>,
}
