use std::sync::{Arc, Mutex};
use std::task::Waker;

use super::LicenseStateSnapshot;

pub(crate) struct LicenseOperationSlot {
    pub(crate) result: Option<LicenseStateSnapshot>,
    pub(crate) waker: Option<Waker>,
}

/// Future resolved by a worker thread when a register or deregister call finishes.
///
/// The HTTP request runs on its own thread so the GUI run loop never blocks; the
/// run loop only polls this future and is woken from the worker thread.
pub struct LicenseOperation {
    pub(crate) slot: Arc<Mutex<LicenseOperationSlot>>,
}
