use clap_sys::ext::latency::{CLAP_EXT_LATENCY, clap_host_latency};
use clap_sys::host::clap_host;

use crate::HostLatencyNotifier;

pub(crate) struct HostLatencyNotification {
    host_latency: Option<HostLatencyChanged>,
}

impl HostLatencyNotification {
    pub(crate) fn new(host: *const clap_host) -> Self {
        Self {
            host_latency: host_latency_changed(host),
        }
    }
}

impl HostLatencyNotifier for HostLatencyNotification {
    fn latency_changed(&self) {
        let Some(host_latency) = self.host_latency else {
            log::debug!("host_latency.changed: host latency extension unavailable");
            return;
        };

        log::info!("host_latency.changed: notifying host");
        unsafe {
            (host_latency.changed)(host_latency.host);
        }
    }
}

#[derive(Clone, Copy)]
struct HostLatencyChanged {
    host: *const clap_host,
    changed: unsafe extern "C" fn(host: *const clap_host),
}

// The instance lifetime of the host pointer is the minimal unavoidable assumption of the
// CLAP ABI. The public trait contract, not this proxy, carries the `latency_changed`
// main-thread constraint, so products never receive the raw pointer.
unsafe impl Send for HostLatencyChanged {}
unsafe impl Sync for HostLatencyChanged {}

fn host_latency_changed(host: *const clap_host) -> Option<HostLatencyChanged> {
    if host.is_null() {
        return None;
    }

    unsafe {
        let get_extension = (*host).get_extension?;
        let latency = get_extension(host, CLAP_EXT_LATENCY.as_ptr()) as *const clap_host_latency;
        if latency.is_null() {
            return None;
        }
        let changed = (*latency).changed?;
        Some(HostLatencyChanged { host, changed })
    }
}
