//! Every type the crate defines lives under this directory.

mod client;
mod error;
mod gate;
mod manager;
mod operation;
mod plugin;
mod server;
mod state;
mod store;
mod token;
mod updates;

pub(crate) use client::LicenseServerClient;
pub use error::{
    LicenseServerError, LicenseStoreError, MachineIdError, PublicKeyError, TokenVerificationError,
};
pub use gate::LicenseGate;
pub use manager::LicenseManager;
pub(crate) use manager::{LicenseEnvironment, ManagerState};
pub use operation::LicenseOperation;
pub(crate) use operation::LicenseOperationSlot;
pub use plugin::LicensedPlugin;
pub(crate) use server::{DeregisterRequest, ProblemDetails, RegisterRequest, RegisterResponse};
pub use state::{LicenseStateSnapshot, LicenseStatus, UnlicensedReason};
pub(crate) use store::StoredLicense;
pub(crate) use token::TokenHeader;
pub use token::{TokenClaims, TokenExpectation};
pub use updates::{
    PluginUpdateChecker, PluginUpdateSnapshot, PluginVersionEntry, UpdateRefreshFuture,
};
pub(crate) use updates::{PluginVersionsResponse, StoredPluginVersionsCache, UpdateCacheState};
