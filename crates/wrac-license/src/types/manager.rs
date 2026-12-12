use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use ed25519_dalek::VerifyingKey;

use super::{
    LicenseGate, LicenseServerClient, LicenseStatus, LicensedPlugin, StoredLicense,
    UnlicensedReason,
};

/// Everything that must be known before a token can be checked on this machine.
pub(crate) struct LicenseEnvironment {
    pub(crate) machine_id: String,
    pub(crate) license_path: PathBuf,
    pub(crate) public_key: VerifyingKey,
    pub(crate) client: LicenseServerClient,
}

pub(crate) struct ManagerState {
    pub(crate) status: LicenseStatus,
    pub(crate) stored: Option<StoredLicense>,
    pub(crate) busy: bool,
    pub(crate) last_error: Option<String>,
    pub(crate) last_refresh_attempt: Option<Instant>,
}

/// Process-wide license state of one plugin. Obtain it with
/// [`LicenseManager::for_plugin`]; every instance of the plugin shares it, so
/// registering from one window unmutes every instance.
pub struct LicenseManager {
    pub(crate) plugin: LicensedPlugin,
    pub(crate) gate: LicenseGate,
    /// `Err` when the machine cannot take part in licensing at all; the plugin then
    /// stays unlicensed with this reason.
    pub(crate) environment: Result<LicenseEnvironment, UnlicensedReason>,
    pub(crate) state: Mutex<ManagerState>,
}
