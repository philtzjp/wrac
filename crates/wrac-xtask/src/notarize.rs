//! `cargo xtask notarize`: submit signed release bundles to Apple's notary
//! service and staple the ticket on success.
//!
//! Notarization is the last step of a distributable macOS build. The bundles
//! must already be Developer ID signed with the hardened runtime (build with
//! `CODESIGN_IDENTITY` set); notarytool rejects ad-hoc or runtime-less code.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Result;
use crate::context::Context;
use crate::profile::BuildProfile;
use crate::secrets::NotaryCredentials;
use crate::targets::Platform;
use crate::util::run;

pub(crate) fn run_notarize(ctx: &Context) -> Result<()> {
    if ctx.platform != Platform::Macos {
        return Err("notarize is only supported on macOS".into());
    }

    let credentials = NotaryCredentials::from_env().map_err(into_error)?;

    // Distribution targets only: VST3 + AU. CLAP is not shipped.
    let profile = BuildProfile::Release;
    let mut bundles = vec![ctx.vst3_bundle(profile)];
    bundles.extend(ctx.au_bundles(profile));

    let mut notarized_any = false;
    for bundle in bundles {
        if !bundle.exists() {
            println!("Skipping (not built): {}", bundle.display());
            continue;
        }
        notarize_bundle(&credentials, &bundle)?;
        notarized_any = true;
    }

    if !notarized_any {
        return Err(format!(
            "no release VST3/AU bundles found for {}. Build them first, e.g. \
             `WRAC_MACOS_UNIVERSAL=1 dotenvx run -- cargo xtask build -p {} --release --target=vst3,au`",
            ctx.metadata.package_name, ctx.metadata.package_name
        )
        .into());
    }
    Ok(())
}

fn notarize_bundle(credentials: &NotaryCredentials, bundle: &Path) -> Result<()> {
    println!("Notarizing {}...", bundle.display());
    let zip_path = zip_for_submission(bundle)?;

    // Submit and wait. The credential flags carry secrets, so this is not run
    // through the command-echoing helper. stdio is inherited so notarytool's
    // submission id and status stream to the console; only the command line is
    // withheld.
    println!("Submitting to the notary service (this can take a few minutes)...");
    let mut submit = Command::new("xcrun");
    submit.args(["notarytool", "submit"]).arg(&zip_path);
    credentials.apply(&mut submit);
    submit.arg("--wait");
    let submit_status = submit
        .status()
        .map_err(|error| format!("failed to run xcrun notarytool submit: {error}"));
    let _ = fs::remove_file(&zip_path);
    let submit_status = submit_status.map_err(into_error)?;
    if !submit_status.success() {
        return Err(format!(
            "notarization was not accepted for {}. Inspect the log with \
             `xcrun notarytool log <submission-id> <credentials>`",
            bundle.display()
        )
        .into());
    }

    // Staple the ticket so the bundle validates offline, then confirm it took.
    run(Command::new("xcrun")
        .args(["stapler", "staple"])
        .arg(bundle))?;
    run(Command::new("xcrun")
        .args(["stapler", "validate"])
        .arg(bundle))?;
    println!("Notarized and stapled: {}", bundle.display());
    Ok(())
}

fn zip_for_submission(bundle: &Path) -> Result<PathBuf> {
    // notarytool accepts a zip/dmg/pkg, not a raw bundle directory. Name the zip
    // after the full bundle name (e.g. numsec.vst3.zip) so VST3 and AU do not
    // collide. ditto --keepParent preserves the bundle directory inside the zip.
    let file_name = bundle
        .file_name()
        .ok_or_else(|| format!("bundle path has no file name: {}", bundle.display()))?
        .to_string_lossy();
    let zip_path = bundle.with_file_name(format!("{file_name}.zip"));
    run(Command::new("ditto")
        .args(["-c", "-k", "--keepParent"])
        .arg(bundle)
        .arg(&zip_path))?;
    Ok(zip_path)
}

fn into_error(message: String) -> Box<dyn std::error::Error> {
    message.into()
}
