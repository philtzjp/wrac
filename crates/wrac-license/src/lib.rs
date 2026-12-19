//! License verification, storage, and refresh shared by the WRAC plugins.
//!
//! - [`LicenseManager::for_plugin`] loads `license.json`, verifies the token, and keeps
//!   the result for every instance of the plugin in this process.
//! - [`LicenseGate`] tells the audio thread whether output is allowed, with one atomic load.
//! - Register, deregister, and refresh call the license server on worker threads.
//!
//! The verification key is embedded at build time from `WRAC_LICENSE_PUBLIC_KEY`; see
//! `build.rs`. Any failure to verify leaves the plugin unlicensed and its output muted.

mod client;
mod commands;
mod config;
mod gate;
mod hex;
mod machine_id;
mod manager;
mod operation;
mod plugin;
mod state;
mod store;
mod types;
mod updates;
mod verify;

pub use commands::{register_license_commands, register_update_check_command};
pub use config::{TOKEN_ISSUER, TOKEN_TYPE};
pub use machine_id::machine_id;
pub use store::license_file_path;
pub use types::{
    LicenseGate, LicenseManager, LicenseOperation, LicenseServerError, LicenseStateSnapshot,
    LicenseStatus, LicenseStoreError, LicensedPlugin, MachineIdError, PluginUpdateChecker,
    PluginUpdateSnapshot, PluginVersionEntry, PublicKeyError, TokenClaims, TokenExpectation,
    TokenVerificationError, UnlicensedReason, UpdateRefreshFuture,
};
pub use updates::update_cache_file_path;
pub use verify::{key_id, verify_token};
