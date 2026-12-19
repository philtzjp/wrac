//! WebView commands for the license sheet.
//!
//! - `get_license_state` returns the current [`LicenseStateSnapshot`].
//! - `register_license` with `{ licenseKey }` and `deregister_license` resolve with the
//!   snapshot after the server call. Server errors are reported in the snapshot's
//!   `error`, so the promise rejects only for malformed calls.
//!
//! The HTTP calls run on worker threads; the GUI run loop only awaits their futures.
//!
//! [`LicenseStateSnapshot`]: crate::LicenseStateSnapshot

use std::sync::Arc;

use wxp::WxpCommandHandler;

use crate::types::{LicenseManager, PluginUpdateChecker};

pub fn register_license_commands(
    command_handler: &WxpCommandHandler,
    manager: Arc<LicenseManager>,
) {
    {
        let manager = manager.clone();
        command_handler.register_sync("get_license_state", move |_| {
            Ok::<_, String>(manager.snapshot())
        });
    }

    {
        let manager = manager.clone();
        command_handler.register_async("refresh_license_state", move |_| {
            let manager = manager.clone();
            let wait = PluginUpdateChecker::shared().wait_for_refresh();
            async move {
                wait.await;
                Ok::<_, String>(manager.snapshot())
            }
        });
    }

    {
        let manager = manager.clone();
        command_handler.register_async("register_license", move |ctx| {
            let operation = ctx
                .arg::<String>("licenseKey")
                .map(|license_key| manager.register(&license_key))
                .map_err(|e| e.to_string());
            async move { Ok::<_, String>(operation?.await) }
        });
    }

    command_handler.register_async("deregister_license", move |_| {
        let operation = manager.deregister();
        async move { Ok::<_, String>(operation.await) }
    });
}

pub fn register_update_check_command(command_handler: &WxpCommandHandler, plugin_id: &'static str) {
    command_handler.register_sync("get_plugin_update_state", move |_| {
        Ok::<_, String>(PluginUpdateChecker::shared().snapshot(plugin_id))
    });
    command_handler.register_async("refresh_plugin_update_state", move |_| {
        let checker = PluginUpdateChecker::shared();
        let wait = checker.wait_for_refresh();
        async move {
            wait.await;
            Ok::<_, String>(checker.snapshot(plugin_id))
        }
    });
}
