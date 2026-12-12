use serde::{Deserialize, Serialize};

/// Contents of `license.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredLicense {
    pub(crate) license_key: String,
    pub(crate) token: String,
}
