//! `license.json` persistence.
//!
//! The file lives in the per-user, machine-local configuration directory
//! (`~/Library/Application Support` on macOS, `%LOCALAPPDATA%` on Windows) at
//! `Philtz/<plugin>/license.json`. The local rather than roaming directory is used on
//! Windows because a token is bound to one machine and must not follow a roaming profile.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use directories::BaseDirs;

use crate::types::{LicenseStoreError, LicensedPlugin, StoredLicense};

const VENDOR_DIRECTORY: &str = "Philtz";
const LICENSE_FILE_NAME: &str = "license.json";

pub fn license_file_path(plugin: LicensedPlugin) -> Result<PathBuf, LicenseStoreError> {
    let base_directories = BaseDirs::new().ok_or(LicenseStoreError::NoConfigDirectory)?;
    Ok(base_directories
        .config_local_dir()
        .join(VENDOR_DIRECTORY)
        .join(plugin.license_id())
        .join(LICENSE_FILE_NAME))
}

/// `Ok(None)` only when the file does not exist. A file that exists but cannot be read
/// or parsed is an error, so it is reported instead of being treated as "not registered".
pub(crate) fn load_license(path: &Path) -> Result<Option<StoredLicense>, LicenseStoreError> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(LicenseStoreError::Read(error.to_string())),
    };
    serde_json::from_str(&contents)
        .map(Some)
        .map_err(|error| LicenseStoreError::Corrupt(error.to_string()))
}

/// Writes through a temporary file and a rename so a crash never leaves half a file.
pub(crate) fn save_license(path: &Path, license: &StoredLicense) -> Result<(), LicenseStoreError> {
    let directory = path
        .parent()
        .ok_or_else(|| LicenseStoreError::Write("the license path has no parent".to_string()))?;
    fs::create_dir_all(directory).map_err(|error| LicenseStoreError::Write(error.to_string()))?;
    let contents = serde_json::to_string_pretty(license)
        .map_err(|error| LicenseStoreError::Write(error.to_string()))?;
    let temporary_path = path.with_extension("json.tmp");
    fs::write(&temporary_path, contents)
        .map_err(|error| LicenseStoreError::Write(error.to_string()))?;
    fs::rename(&temporary_path, path).map_err(|error| LicenseStoreError::Write(error.to_string()))
}

pub(crate) fn remove_license(path: &Path) -> Result<(), LicenseStoreError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(LicenseStoreError::Remove(error.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{license_file_path, load_license, remove_license, save_license};
    use crate::types::{LicenseStoreError, LicensedPlugin, StoredLicense};

    fn temporary_license_path(test_name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!(
                "wrac-license-test-{}-{test_name}",
                std::process::id()
            ))
            .join("license.json")
    }

    #[test]
    fn license_path_ends_with_vendor_and_plugin() {
        let path = license_file_path(LicensedPlugin::Roomy).expect("config dir");
        assert!(path.ends_with("Philtz/roomy/license.json"));
    }

    #[test]
    fn round_trips_and_removes_a_license() {
        let path = temporary_license_path("round-trip");
        let license = StoredLicense {
            license_key: "ABCD-EFGH".to_string(),
            token: "a.b.c".to_string(),
        };
        assert_eq!(load_license(&path), Ok(None));
        save_license(&path, &license).expect("save");
        assert_eq!(load_license(&path), Ok(Some(license)));
        remove_license(&path).expect("remove");
        assert_eq!(load_license(&path), Ok(None));
        remove_license(&path).expect("removing a missing file is not an error");
    }

    #[test]
    fn reports_a_corrupt_file() {
        let path = temporary_license_path("corrupt");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(&path, "{not json").expect("write");
        assert!(matches!(
            load_license(&path),
            Err(LicenseStoreError::Corrupt(_))
        ));
        remove_license(&path).expect("remove");
    }
}
