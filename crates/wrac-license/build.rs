//! Embeds the license verification key and server URL at build time.
//!
//! `WRAC_LICENSE_PUBLIC_KEY` is required. A plugin built without it could never
//! verify a token, so the build fails instead of shipping a binary that silently
//! treats every user as unlicensed (or, worse, trusts an unverified default key).

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

const PUBLIC_KEY_ENV: &str = "WRAC_LICENSE_PUBLIC_KEY";
const SERVER_URL_ENV: &str = "WRAC_LICENSE_SERVER_URL";
const PLUGIN_VERSIONS_URL_ENV: &str = "WRAC_PLUGIN_VERSIONS_URL";
const DEFAULT_SERVER_URL: &str = "https://license.philtz.com";
const DEFAULT_PLUGIN_VERSIONS_URL: &str = "https://philtz.com/api/v1/plugins/versions";
const PUBLIC_KEY_LENGTH: usize = 32;

fn main() -> ExitCode {
    println!("cargo:rerun-if-env-changed={PUBLIC_KEY_ENV}");
    println!("cargo:rerun-if-env-changed={SERVER_URL_ENV}");
    println!("cargo:rerun-if-env-changed={PLUGIN_VERSIONS_URL_ENV}");
    println!("cargo:rerun-if-changed=build.rs");

    match generate_embedded_configuration() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn generate_embedded_configuration() -> Result<(), String> {
    let is_release = env::var("PROFILE").as_deref() == Ok("release");
    // An empty value (for example an unset CI variable) counts as missing.
    let public_key = match env::var(PUBLIC_KEY_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        Some(public_key_hex) => Some(decode_public_key(public_key_hex.trim())?),
        None if is_release => {
            return Err(format!(
                "{PUBLIC_KEY_ENV} が設定されていません。ライセンス検証の Ed25519 公開鍵を raw 32 byte の hex で渡してください"
            ));
        }
        None => {
            println!(
                "cargo:warning={PUBLIC_KEY_ENV} が未設定のため、ライセンス検証は無効状態（fail-closed）でビルドします"
            );
            None
        }
    };
    let server_url = match env::var(SERVER_URL_ENV) {
        Ok(value) => validate_server_url(value.trim())?,
        Err(env::VarError::NotPresent) => DEFAULT_SERVER_URL.to_string(),
        Err(env::VarError::NotUnicode(_)) => {
            return Err(format!("{SERVER_URL_ENV} が UTF-8 ではありません"));
        }
    };
    let plugin_versions_url = match env::var(PLUGIN_VERSIONS_URL_ENV) {
        Ok(value) => validate_server_url(value.trim())?,
        Err(env::VarError::NotPresent) => DEFAULT_PLUGIN_VERSIONS_URL.to_string(),
        Err(env::VarError::NotUnicode(_)) => {
            return Err(format!("{PLUGIN_VERSIONS_URL_ENV} が UTF-8 ではありません"));
        }
    };

    let out_dir =
        env::var("OUT_DIR").map_err(|error| format!("OUT_DIR is unavailable: {error}"))?;
    let generated = format!(
        "pub(crate) const EMBEDDED_PUBLIC_KEY_BYTES: Option<[u8; {PUBLIC_KEY_LENGTH}]> = {public_key:?};\n\
         pub(crate) const LICENSE_SERVER_URL: &str = {server_url:?};\n\
         pub(crate) const PLUGIN_VERSIONS_URL: &str = {plugin_versions_url:?};\n"
    );
    fs::write(
        PathBuf::from(out_dir).join("embedded_license_configuration.rs"),
        generated,
    )
    .map_err(|error| format!("failed to write the embedded license configuration: {error}"))
}

fn decode_public_key(public_key_hex: &str) -> Result<[u8; PUBLIC_KEY_LENGTH], String> {
    if public_key_hex.len() != PUBLIC_KEY_LENGTH * 2 {
        return Err(format!(
            "{PUBLIC_KEY_ENV} は 64 文字の hex にしてください。いまは {} 文字です",
            public_key_hex.len()
        ));
    }
    let mut public_key = [0_u8; PUBLIC_KEY_LENGTH];
    for (index, byte) in public_key.iter_mut().enumerate() {
        let pair = public_key_hex
            .get(index * 2..index * 2 + 2)
            .ok_or_else(|| format!("{PUBLIC_KEY_ENV} に hex でない文字があります"))?;
        *byte = u8::from_str_radix(pair, 16)
            .map_err(|_| format!("{PUBLIC_KEY_ENV} に hex でない文字があります"))?;
    }
    Ok(public_key)
}

fn validate_server_url(server_url: &str) -> Result<String, String> {
    let server_url = server_url.trim_end_matches('/');
    let is_https = server_url.starts_with("https://") && server_url.len() > "https://".len();
    // Plain HTTP is allowed only for a license server running on this machine
    // (for example `wrangler dev`), never for a remote host.
    let is_local_http = ["http://localhost", "http://127.0.0.1"]
        .iter()
        .any(|prefix| {
            server_url == *prefix
                || server_url
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with(':') || rest.starts_with('/'))
        });
    if is_https || is_local_http {
        Ok(server_url.to_string())
    } else {
        Err(format!(
            "{SERVER_URL_ENV} は https:// の URL か、手元の http://localhost か http://127.0.0.1 にしてください"
        ))
    }
}
