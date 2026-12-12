use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::types::LicenseGate;

impl LicenseGate {
    pub(crate) fn new_closed() -> Self {
        Self {
            licensed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Realtime-safe: a single atomic load, no allocation, no lock.
    #[inline]
    pub fn is_licensed(&self) -> bool {
        self.licensed.load(Ordering::Acquire)
    }

    pub(crate) fn set_licensed(&self, licensed: bool) {
        self.licensed.store(licensed, Ordering::Release);
    }
}
