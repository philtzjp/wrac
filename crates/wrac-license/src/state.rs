use crate::types::{
    LicenseStateSnapshot, LicenseStatus, ManagerState, PluginVersionEntry, TokenVerificationError,
    UnlicensedReason,
};

impl UnlicensedReason {
    /// Stable identifier for the GUI and logs.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotRegistered => "not-registered",
            Self::TokenRejected(TokenVerificationError::Expired) => "token-expired",
            Self::TokenRejected(TokenVerificationError::WrongMachine) => "other-machine",
            Self::TokenRejected(_) => "token-invalid",
            Self::MachineIdUnavailable(_) => "machine-id-unavailable",
            Self::StoreUnavailable(_) => "store-unavailable",
            Self::PublicKeyInvalid(_) => "public-key-invalid",
        }
    }

    /// Status line shown in the license sheet. GUI copy is English like the rest of the UI.
    pub fn message(&self) -> String {
        match self {
            Self::NotRegistered => {
                "Not registered. Output is muted until a license key is registered.".to_string()
            }
            Self::TokenRejected(TokenVerificationError::Expired) => {
                "The license has expired and could not be renewed. Output is muted.".to_string()
            }
            Self::TokenRejected(TokenVerificationError::WrongMachine) => {
                "This license was registered on another computer. Register it again here."
                    .to_string()
            }
            Self::TokenRejected(error) => {
                format!("The license could not be verified: {error}. Output is muted.")
            }
            Self::MachineIdUnavailable(error) => {
                format!("This computer could not be identified: {error}. Output is muted.")
            }
            Self::StoreUnavailable(error) => format!("{error}. Output is muted."),
            Self::PublicKeyInvalid(error) => format!("{error}. Output is muted."),
        }
    }
}

impl LicenseStatus {
    pub fn is_licensed(&self) -> bool {
        matches!(self, Self::Licensed { .. })
    }
}

impl ManagerState {
    pub(crate) fn snapshot(&self, update: Option<PluginVersionEntry>) -> LicenseStateSnapshot {
        let license_key = self
            .stored
            .as_ref()
            .map(|stored| stored.license_key.clone());
        let (latest_version, update_url) = match update {
            Some(entry) => (Some(entry.latest_version), Some(entry.url)),
            None => (None, None),
        };
        match &self.status {
            LicenseStatus::Licensed {
                expires_at,
                registered_name,
            } => LicenseStateSnapshot {
                licensed: true,
                reason: None,
                message: "Registered.".to_string(),
                license_key,
                registered_name: registered_name.clone(),
                latest_version,
                update_url,
                expires_at: Some(*expires_at),
                busy: self.busy,
                error: self.last_error.clone(),
            },
            LicenseStatus::Unlicensed(reason) => LicenseStateSnapshot {
                licensed: false,
                reason: Some(reason.code()),
                message: reason.message(),
                license_key,
                registered_name: None,
                latest_version,
                update_url,
                expires_at: None,
                busy: self.busy,
                error: self.last_error.clone(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::types::{LicenseStatus, ManagerState, PluginVersionEntry, UnlicensedReason};

    #[test]
    fn includes_update_info_even_when_unlicensed() {
        let state = ManagerState {
            status: LicenseStatus::Unlicensed(UnlicensedReason::NotRegistered),
            stored: None,
            busy: false,
            last_error: None,
            last_refresh_attempt: None,
        };
        let snapshot = state.snapshot(Some(PluginVersionEntry {
            latest_version: "1.2.1".to_string(),
            url: "https://philtz.com/products/pzde-00024".to_string(),
        }));
        assert!(!snapshot.licensed);
        assert_eq!(snapshot.latest_version.as_deref(), Some("1.2.1"));
        assert_eq!(
            snapshot.update_url.as_deref(),
            Some("https://philtz.com/products/pzde-00024")
        );
    }
}
