use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Lock-free view of "may this plugin produce audio" for the audio thread.
///
/// Starts closed. Only a verified token opens it, so a missing or failed check
/// always leaves the output silenced.
#[derive(Debug, Clone)]
pub struct LicenseGate {
    pub(crate) licensed: Arc<AtomicBool>,
}
