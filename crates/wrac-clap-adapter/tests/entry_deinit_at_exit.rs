use std::process::Command;

use wrac_clap_adapter::{PluginEntry, PluginFactory};

const CHILD_ENV: &str = "WRAC_ENTRY_DEINIT_AT_EXIT_CHILD";
const TEST_NAME: &str = "entry_deinit_survives_destroyed_thread_locals";

struct EmptyEntry;

impl PluginEntry for EmptyEntry {
    fn plugin_factory(&self) -> Option<&dyn PluginFactory> {
        None
    }
}

wrac_clap_adapter::export_clap_entry! {
    entry: &super::EmptyEntry,
}

unsafe extern "C" {
    fn atexit(callback: extern "C" fn()) -> i32;
}

extern "C" fn deinit_entry() {
    let deinit = __wrac_clap_export::clap_entry.deinit.unwrap();
    unsafe { deinit() };
}

fn run_host() -> ! {
    wrac_log::init_with_version_impl(None, Some("0.0.0"), "Philtz", "wrac-entry-deinit-test");
    let init = __wrac_clap_export::clap_entry.init.unwrap();
    assert!(unsafe { init(0) });
    log::warn!("entry initialized");
    assert_eq!(unsafe { atexit(deinit_entry) }, 0);
    std::process::exit(0);
}

#[test]
fn entry_deinit_survives_destroyed_thread_locals() {
    if std::env::var_os(CHILD_ENV).is_some() {
        run_host();
    }

    let home_dir = std::env::temp_dir().join(format!("wrac-entry-deinit-{}", std::process::id()));
    std::fs::create_dir_all(&home_dir).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", TEST_NAME, "--nocapture"])
        .env(CHILD_ENV, "1")
        .env("HOME", &home_dir)
        .env("WRAC_SENTRY_DSN", "http://public@127.0.0.1:9/1")
        .env_remove("WRAC_TELEMETRY_DISABLED")
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&home_dir);

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Sentry is enabled"), "{stderr}");
    assert!(output.status.success(), "{:?}\n{stderr}", output.status);
}
