//! Process-wide license state per plugin, background registration, and refresh.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::config::{REFRESH_RETRY_INTERVAL_SECONDS, REFRESH_WINDOW_SECONDS, embedded_public_key};
use crate::machine_id::machine_id;
use crate::store::{license_file_path, load_license, remove_license, save_license};
use crate::types::{
    DeregisterRequest, LicenseEnvironment, LicenseGate, LicenseManager, LicenseOperation,
    LicenseServerClient, LicenseServerError, LicenseStateSnapshot, LicenseStatus, LicensedPlugin,
    ManagerState, RegisterRequest, StoredLicense, TokenExpectation, TokenVerificationError,
    UnlicensedReason,
};
use crate::verify::verify_token;

static MANAGERS: OnceLock<Mutex<HashMap<LicensedPlugin, Arc<LicenseManager>>>> = OnceLock::new();

/// Seconds since the Unix epoch. A clock before 1970 yields `u64::MAX`, which makes every
/// token count as expired: a broken clock must not extend a license.
fn now_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(u64::MAX)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl LicenseEnvironment {
    fn detect(plugin: LicensedPlugin) -> Result<Self, UnlicensedReason> {
        let public_key = embedded_public_key().map_err(UnlicensedReason::PublicKeyInvalid)?;
        let machine_id = machine_id().map_err(UnlicensedReason::MachineIdUnavailable)?;
        let license_path = license_file_path(plugin).map_err(UnlicensedReason::StoreUnavailable)?;
        Ok(Self {
            machine_id,
            license_path,
            public_key,
            client: LicenseServerClient::new(),
        })
    }

    fn verify(
        &self,
        plugin: LicensedPlugin,
        stored: &StoredLicense,
        now_unix_seconds: u64,
    ) -> Result<(u64, Option<String>, Option<String>), TokenVerificationError> {
        verify_token(
            &stored.token,
            &TokenExpectation {
                public_key: &self.public_key,
                plugin,
                machine_id: &self.machine_id,
                license_key: &stored.license_key,
                now_unix_seconds,
            },
        )
        .map(|claims| {
            (
                claims.exp,
                claims.user_name.filter(|name| !name.trim().is_empty()),
                claims
                    .latest_version
                    .filter(|version| !version.trim().is_empty()),
            )
        })
    }

    fn evaluate(
        &self,
        plugin: LicensedPlugin,
        stored: Option<&StoredLicense>,
        now_unix_seconds: u64,
    ) -> LicenseStatus {
        match stored {
            None => LicenseStatus::Unlicensed(UnlicensedReason::NotRegistered),
            Some(stored) => match self.verify(plugin, stored, now_unix_seconds) {
                Ok((expires_at, registered_name, latest_version)) => LicenseStatus::Licensed {
                    expires_at,
                    registered_name,
                    latest_version,
                },
                Err(error) => LicenseStatus::Unlicensed(UnlicensedReason::TokenRejected(error)),
            },
        }
    }
}

fn refresh_is_due(status: &LicenseStatus, now_unix_seconds: u64) -> bool {
    match status {
        LicenseStatus::Licensed { expires_at, .. } => {
            expires_at.saturating_sub(now_unix_seconds) <= REFRESH_WINDOW_SECONDS
        }
        LicenseStatus::Unlicensed(UnlicensedReason::TokenRejected(
            TokenVerificationError::Expired,
        )) => true,
        LicenseStatus::Unlicensed(_) => false,
    }
}

impl LicenseManager {
    /// Returns the shared manager for `plugin`, loading and verifying the stored license
    /// the first time. Never fails: problems become an unlicensed status with a reason.
    pub fn for_plugin(plugin: LicensedPlugin) -> Arc<Self> {
        let registry = MANAGERS.get_or_init(|| Mutex::new(HashMap::new()));
        let manager = lock(registry)
            .entry(plugin)
            .or_insert_with(|| Arc::new(Self::load(plugin)))
            .clone();
        manager.refresh_if_due();
        manager
    }

    fn load(plugin: LicensedPlugin) -> Self {
        let environment = LicenseEnvironment::detect(plugin);
        let (status, stored) = match &environment {
            Err(reason) => (LicenseStatus::Unlicensed(reason.clone()), None),
            Ok(environment) => match load_license(&environment.license_path) {
                Ok(stored) => (
                    environment.evaluate(plugin, stored.as_ref(), now_unix_seconds()),
                    stored,
                ),
                Err(error) => (
                    LicenseStatus::Unlicensed(UnlicensedReason::StoreUnavailable(error)),
                    None,
                ),
            },
        };
        match &status {
            LicenseStatus::Licensed { expires_at, .. } => {
                log::info!(
                    "license verified: plugin={}, expires_at={expires_at}",
                    plugin.license_id()
                );
            }
            LicenseStatus::Unlicensed(reason) => {
                log::warn!(
                    "plugin is unlicensed: plugin={}, reason={}",
                    plugin.license_id(),
                    reason.code()
                );
            }
        }
        let gate = LicenseGate::new_closed();
        gate.set_licensed(status.is_licensed());
        Self {
            plugin,
            gate,
            environment,
            state: Mutex::new(ManagerState {
                status,
                stored,
                busy: false,
                last_error: None,
                last_refresh_attempt: None,
            }),
        }
    }

    pub fn plugin(&self) -> LicensedPlugin {
        self.plugin
    }

    /// Handle for the audio thread.
    pub fn gate(&self) -> LicenseGate {
        self.gate.clone()
    }

    /// Re-checks the stored token against the current time, closing the gate once it
    /// expires. Cheap enough for `activate()` and GUI calls; not for the audio thread.
    pub fn reevaluate(&self) {
        let Ok(environment) = &self.environment else {
            return;
        };
        let mut state = lock(&self.state);
        if state.stored.is_none() {
            return;
        }
        let status = environment.evaluate(self.plugin, state.stored.as_ref(), now_unix_seconds());
        self.gate.set_licensed(status.is_licensed());
        state.status = status;
    }

    /// Current state for the GUI. Also starts a refresh when one is due.
    pub fn snapshot(self: &Arc<Self>) -> LicenseStateSnapshot {
        self.reevaluate();
        self.refresh_if_due();
        lock(&self.state).snapshot()
    }

    /// Renews the token in the background when it expires within seven days or has
    /// expired, using the stored license key. Attempts are spaced out after failures.
    pub fn refresh_if_due(self: &Arc<Self>) {
        if self.environment.is_err() {
            return;
        }
        let license_key = {
            let mut state = lock(&self.state);
            let Some(stored) = state.stored.as_ref() else {
                return;
            };
            if state.busy || !refresh_is_due(&state.status, now_unix_seconds()) {
                return;
            }
            let retry_interval = Duration::from_secs(REFRESH_RETRY_INTERVAL_SECONDS);
            if state
                .last_refresh_attempt
                .is_some_and(|attempt| attempt.elapsed() < retry_interval)
            {
                return;
            }
            let license_key = stored.license_key.clone();
            state.busy = true;
            state.last_refresh_attempt = Some(Instant::now());
            license_key
        };

        log::info!(
            "refreshing license token: plugin={}",
            self.plugin.license_id()
        );
        let manager = self.clone();
        let spawned = std::thread::Builder::new()
            .name("wrac-license-refresh".to_string())
            .spawn(move || {
                manager.perform_register(&license_key, "License renewal failed");
            });
        if let Err(error) = spawned {
            log::error!("could not start the license refresh thread: {error}");
            lock(&self.state).busy = false;
        }
    }

    /// Registers `license_key` for this machine. The HTTP call runs on a worker thread;
    /// the returned future resolves with the resulting state.
    pub fn register(self: &Arc<Self>, license_key: &str) -> LicenseOperation {
        let license_key = license_key.trim().to_string();
        if license_key.is_empty() {
            return self.finished_with_error("Enter a license key.".to_string());
        }
        if let Some(operation) = self.begin_operation() {
            return operation;
        }
        let manager = self.clone();
        let failed_manager = self.clone();
        LicenseOperation::spawn(
            "wrac-license-register",
            move || manager.perform_register(&license_key, "Registration failed"),
            move |error| failed_manager.fail_operation(format!("Registration failed: {error}")),
        )
    }

    /// Releases this machine's registration on the server, then forgets the license.
    pub fn deregister(self: &Arc<Self>) -> LicenseOperation {
        if lock(&self.state).stored.is_none() {
            return self.finished_with_error("No license is registered.".to_string());
        }
        if let Some(operation) = self.begin_operation() {
            return operation;
        }
        let manager = self.clone();
        let failed_manager = self.clone();
        LicenseOperation::spawn(
            "wrac-license-deregister",
            move || manager.perform_deregister(),
            move |error| failed_manager.fail_operation(format!("Deregistration failed: {error}")),
        )
    }

    /// Marks the manager busy, or returns an already finished operation explaining why
    /// it cannot start.
    fn begin_operation(&self) -> Option<LicenseOperation> {
        if let Err(reason) = &self.environment {
            let message = reason.message();
            return Some(self.finished_with_error(message));
        }
        let mut state = lock(&self.state);
        if state.busy {
            let mut snapshot = state.snapshot();
            snapshot.error = Some("Another license operation is in progress.".to_string());
            return Some(LicenseOperation::ready(snapshot));
        }
        state.busy = true;
        state.last_error = None;
        None
    }

    fn finished_with_error(&self, message: String) -> LicenseOperation {
        let mut state = lock(&self.state);
        state.last_error = Some(message);
        LicenseOperation::ready(state.snapshot())
    }

    fn fail_operation(&self, message: String) -> LicenseStateSnapshot {
        log::error!("{message}");
        let mut state = lock(&self.state);
        state.busy = false;
        state.last_error = Some(message);
        state.snapshot()
    }

    fn perform_register(&self, license_key: &str, failure_prefix: &str) -> LicenseStateSnapshot {
        let Ok(environment) = &self.environment else {
            return self.fail_operation(format!("{failure_prefix}: licensing is unavailable"));
        };
        let result = environment
            .client
            .register(&RegisterRequest {
                license_key,
                plugin_id: self.plugin.license_id(),
                machine_id: &environment.machine_id,
            })
            .and_then(|token| {
                let stored = StoredLicense {
                    license_key: license_key.to_string(),
                    token,
                };
                // Never store a token this build would reject.
                environment
                    .verify(self.plugin, &stored, now_unix_seconds())
                    .map(|(expires_at, registered_name, latest_version)| {
                        (stored, expires_at, registered_name, latest_version)
                    })
                    .map_err(LicenseServerError::IssuedTokenRejected)
            });
        let (stored, expires_at, registered_name, latest_version) = match result {
            Ok(verified) => verified,
            Err(error) => return self.fail_operation(format!("{failure_prefix}: {error}")),
        };
        if let Err(error) = save_license(&environment.license_path, &stored) {
            return self.fail_operation(format!("{failure_prefix}: {error}"));
        }
        log::info!(
            "license registered: plugin={}, expires_at={expires_at}",
            self.plugin.license_id()
        );
        let mut state = lock(&self.state);
        state.stored = Some(stored);
        state.status = LicenseStatus::Licensed {
            expires_at,
            registered_name,
            latest_version,
        };
        state.busy = false;
        state.last_error = None;
        self.gate.set_licensed(true);
        state.snapshot()
    }

    fn perform_deregister(&self) -> LicenseStateSnapshot {
        let Ok(environment) = &self.environment else {
            return self
                .fail_operation("Deregistration failed: licensing is unavailable".to_string());
        };
        let Some(license_key) = lock(&self.state)
            .stored
            .as_ref()
            .map(|stored| stored.license_key.clone())
        else {
            return self.fail_operation("No license is registered.".to_string());
        };
        let result = environment.client.deregister(&DeregisterRequest {
            license_key: &license_key,
            machine_id: &environment.machine_id,
        });
        match result {
            // An unknown key has nothing left to release on the server.
            Ok(()) | Err(LicenseServerError::UnknownLicenseKey) => {}
            // Keep the local license: forgetting it would leave the device slot taken
            // with no key on this machine to release it.
            Err(error) => {
                return self.fail_operation(format!("Deregistration failed: {error}"));
            }
        }
        if let Err(error) = remove_license(&environment.license_path) {
            return self.fail_operation(format!("Deregistration failed: {error}"));
        }
        log::info!("license deregistered: plugin={}", self.plugin.license_id());
        let mut state = lock(&self.state);
        state.stored = None;
        state.status = LicenseStatus::Unlicensed(UnlicensedReason::NotRegistered);
        state.busy = false;
        state.last_error = None;
        self.gate.set_licensed(false);
        state.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::refresh_is_due;
    use crate::config::REFRESH_WINDOW_SECONDS;
    use crate::types::{LicenseStatus, TokenVerificationError, UnlicensedReason};

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn refreshes_within_seven_days_of_expiry() {
        let near = LicenseStatus::Licensed {
            expires_at: NOW + REFRESH_WINDOW_SECONDS,
            registered_name: None,
            latest_version: None,
        };
        let far = LicenseStatus::Licensed {
            expires_at: NOW + REFRESH_WINDOW_SECONDS + 1,
            registered_name: None,
            latest_version: None,
        };
        assert!(refresh_is_due(&near, NOW));
        assert!(!refresh_is_due(&far, NOW));
    }

    #[test]
    fn refreshes_an_expired_token_but_not_other_failures() {
        let expired = LicenseStatus::Unlicensed(UnlicensedReason::TokenRejected(
            TokenVerificationError::Expired,
        ));
        let wrong_machine = LicenseStatus::Unlicensed(UnlicensedReason::TokenRejected(
            TokenVerificationError::WrongMachine,
        ));
        assert!(refresh_is_due(&expired, NOW));
        assert!(!refresh_is_due(&wrong_machine, NOW));
        assert!(!refresh_is_due(
            &LicenseStatus::Unlicensed(UnlicensedReason::NotRegistered),
            NOW
        ));
    }
}
