//! Preflight validation for code-signing and notarization credentials.
//!
//! Signed release builds are long ─ build, Developer ID sign, notarytool submit,
//! staple ─ so a wrong credential should fail before the build, not after it.
//! `cargo xtask validate-secrets` reads the credentials from the environment
//! (locally from the encrypted `.env` via dotenvx, in CI from GitHub secrets)
//! and verifies them against the keychain and Apple's notary service.
//!
//! Notarization accepts either of notarytool's credential sets, auto-detected
//! from which env vars are present:
//!
//!   - App Store Connect API key: `.p8` + Key ID + Issuer ID
//!   - Apple ID: Apple ID + app-specific password + Team ID
//!
//! The same vars work identically on a developer machine and in CI.

use std::env;
use std::path::PathBuf;
use std::process::Command;

use crate::Result;

// Credential env var names. Shared verbatim between the local encrypted `.env`
// and CI secrets so validate-secrets, sign, and notarize all read one source.
const CODESIGN_IDENTITY: &str = "CODESIGN_IDENTITY";
// Notary method A ─ App Store Connect API key.
const NOTARY_API_KEY_ID: &str = "NOTARY_API_KEY_ID";
const NOTARY_API_ISSUER_ID: &str = "NOTARY_API_ISSUER_ID";
const NOTARY_API_KEY_PATH: &str = "NOTARY_API_KEY_PATH";
// Notary method B ─ Apple ID + app-specific password.
const NOTARY_APPLE_ID: &str = "NOTARY_APPLE_ID";
const NOTARY_PASSWORD: &str = "NOTARY_PASSWORD";
const NOTARY_TEAM_ID: &str = "NOTARY_TEAM_ID";

pub(crate) fn run_validate_secrets() -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Err(
            "validate-secrets checks macOS signing and notarization; run it on macOS. \
             Windows Authenticode validation is tracked separately."
                .into(),
        );
    }

    let mut failures = Vec::new();

    match check_codesign_identity() {
        Ok(identity) => println!("OK  codesign identity present: {identity}"),
        Err(error) => failures.push(error),
    }

    match check_notary_credentials() {
        Ok(method) => println!("OK  notary credentials accepted by Apple ({method})"),
        Err(error) => failures.push(error),
    }

    if failures.is_empty() {
        println!("\nAll signing and notarization secrets are valid.");
        return Ok(());
    }

    // Print the detailed report here with real newlines. The top-level error is
    // kept terse because main renders it with Debug formatting, which would
    // otherwise escape the newlines into one unreadable line.
    eprintln!("\nsecret validation failed:");
    for failure in &failures {
        eprintln!("  - {failure}");
    }
    Err("secret validation failed; see the report above".into())
}

fn required_env(name: &str) -> std::result::Result<String, String> {
    match env::var(name) {
        Ok(value) if !value.trim().is_empty() => Ok(value),
        _ => Err(format!(
            "{name} is not set (add it to the encrypted .env locally or to CI secrets)"
        )),
    }
}

fn check_codesign_identity() -> std::result::Result<String, String> {
    let identity = required_env(CODESIGN_IDENTITY)?;

    // `security find-identity` exits zero even with no identities, so inspect the
    // listing rather than the status. stdout lists local certificates only; it is
    // not echoed as a command line, so nothing sensitive leaks here.
    let output = Command::new("security")
        .args(["find-identity", "-v", "-p", "codesigning"])
        .output()
        .map_err(|error| format!("failed to run security find-identity: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "security find-identity exited with {}",
            output.status
        ));
    }

    let listing = String::from_utf8_lossy(&output.stdout);
    if listing.contains(&identity) {
        Ok(identity)
    } else {
        Err(format!(
            "CODESIGN_IDENTITY \"{identity}\" is not among the valid codesigning identities \
             in the keychain. Import the Developer ID Application certificate (with its private key) first"
        ))
    }
}

fn check_notary_credentials() -> std::result::Result<&'static str, String> {
    let credentials = NotaryCredentials::from_env()?;
    let method = credentials.method_label();

    // `notarytool history` authenticates without submitting anything, so a zero
    // exit confirms the credentials are valid. The args carry secrets, so this is
    // run directly instead of through the command-echoing helper to keep them out
    // of CI logs.
    let mut command = Command::new("xcrun");
    command.args(["notarytool", "history"]);
    credentials.apply(&mut command);
    let output = command
        .output()
        .map_err(|error| format!("failed to run xcrun notarytool: {error}"))?;

    if output.status.success() {
        Ok(method)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "notarytool rejected the {method} credentials (exit {}): {}",
            output.status,
            stderr.trim()
        ))
    }
}

/// notarytool credentials resolved from the environment. Shared by
/// validate-secrets (history) and notarize (submit) so credential resolution
/// lives in one place.
pub(crate) enum NotaryCredentials {
    ApiKey {
        key_path: PathBuf,
        key_id: String,
        issuer_id: String,
    },
    AppleId {
        apple_id: String,
        password: String,
        team_id: String,
    },
}

impl NotaryCredentials {
    pub(crate) fn from_env() -> std::result::Result<Self, String> {
        // Pick the method from whichever credential set the environment carries.
        // A primary var per method decides intent so a half-filled set still
        // reports its own missing vars instead of falling back to the other.
        let has_api = is_set(NOTARY_API_KEY_ID)
            || is_set(NOTARY_API_ISSUER_ID)
            || is_set(NOTARY_API_KEY_PATH);
        let has_apple_id =
            is_set(NOTARY_APPLE_ID) || is_set(NOTARY_PASSWORD) || is_set(NOTARY_TEAM_ID);

        match (has_api, has_apple_id) {
            (true, true) => Err(format!(
                "both notary methods are partially configured; set only one of the \
                 API key ({NOTARY_API_KEY_ID}/{NOTARY_API_ISSUER_ID}/{NOTARY_API_KEY_PATH}) \
                 or Apple ID ({NOTARY_APPLE_ID}/{NOTARY_PASSWORD}/{NOTARY_TEAM_ID}) credential sets"
            )),
            (true, false) => Self::api_key_from_env(),
            (false, true) => Self::apple_id_from_env(),
            (false, false) => Err(format!(
                "no notary credentials set; configure either the App Store Connect API key \
                 ({NOTARY_API_KEY_ID}/{NOTARY_API_ISSUER_ID}/{NOTARY_API_KEY_PATH}) or the Apple ID method \
                 ({NOTARY_APPLE_ID}/{NOTARY_PASSWORD}/{NOTARY_TEAM_ID})"
            )),
        }
    }

    fn api_key_from_env() -> std::result::Result<Self, String> {
        let (key_id, issuer_id, key_path) = match (
            required_env(NOTARY_API_KEY_ID),
            required_env(NOTARY_API_ISSUER_ID),
            required_env(NOTARY_API_KEY_PATH),
        ) {
            (Ok(key_id), Ok(issuer_id), Ok(key_path)) => {
                (key_id, issuer_id, PathBuf::from(key_path))
            }
            (key_id, issuer_id, key_path) => {
                return Err(collect_missing([key_id, issuer_id, key_path]));
            }
        };
        if !key_path.is_file() {
            return Err(format!(
                "NOTARY_API_KEY_PATH points to a missing file: {}",
                key_path.display()
            ));
        }
        Ok(Self::ApiKey {
            key_path,
            key_id,
            issuer_id,
        })
    }

    fn apple_id_from_env() -> std::result::Result<Self, String> {
        let (apple_id, password, team_id) = match (
            required_env(NOTARY_APPLE_ID),
            required_env(NOTARY_PASSWORD),
            required_env(NOTARY_TEAM_ID),
        ) {
            (Ok(apple_id), Ok(password), Ok(team_id)) => (apple_id, password, team_id),
            (apple_id, password, team_id) => {
                return Err(collect_missing([apple_id, password, team_id]));
            }
        };
        Ok(Self::AppleId {
            apple_id,
            password,
            team_id,
        })
    }

    /// Append the credential flags to a `xcrun notarytool` command.
    pub(crate) fn apply(&self, command: &mut Command) {
        match self {
            Self::ApiKey {
                key_path,
                key_id,
                issuer_id,
            } => {
                command
                    .arg("--key")
                    .arg(key_path)
                    .arg("--key-id")
                    .arg(key_id)
                    .arg("--issuer")
                    .arg(issuer_id);
            }
            Self::AppleId {
                apple_id,
                password,
                team_id,
            } => {
                command
                    .arg("--apple-id")
                    .arg(apple_id)
                    .arg("--password")
                    .arg(password)
                    .arg("--team-id")
                    .arg(team_id);
            }
        }
    }

    pub(crate) fn method_label(&self) -> &'static str {
        match self {
            Self::ApiKey { .. } => "API key",
            Self::AppleId { .. } => "Apple ID",
        }
    }
}

fn is_set(name: &str) -> bool {
    env::var(name).is_ok_and(|value| !value.trim().is_empty())
}

fn collect_missing(results: [std::result::Result<String, String>; 3]) -> String {
    // Report every missing var of the chosen method in one run, not one per re-run.
    results
        .into_iter()
        .filter_map(|result| result.err())
        .collect::<Vec<_>>()
        .join("; ")
}
