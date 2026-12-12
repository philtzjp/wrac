use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use crate::types::{LicenseOperation, LicenseOperationSlot, LicenseStateSnapshot};

impl LicenseOperation {
    /// Runs `work` on a new thread and resolves with its snapshot.
    ///
    /// If the thread cannot be started, the future resolves immediately with
    /// `on_spawn_failure`, so the caller always receives a state to show.
    pub(crate) fn spawn(
        thread_name: &str,
        work: impl FnOnce() -> LicenseStateSnapshot + Send + 'static,
        on_spawn_failure: impl FnOnce(String) -> LicenseStateSnapshot,
    ) -> Self {
        let slot = Arc::new(Mutex::new(LicenseOperationSlot {
            result: None,
            waker: None,
        }));
        let worker_slot = slot.clone();
        let spawned = std::thread::Builder::new()
            .name(thread_name.to_string())
            .spawn(move || {
                let snapshot = work();
                let waker = {
                    let mut slot = worker_slot.lock().unwrap_or_else(PoisonError::into_inner);
                    slot.result = Some(snapshot);
                    slot.waker.take()
                };
                if let Some(waker) = waker {
                    waker.wake();
                }
            });
        if let Err(error) = spawned {
            let mut locked = slot.lock().unwrap_or_else(PoisonError::into_inner);
            locked.result = Some(on_spawn_failure(error.to_string()));
        }
        Self { slot }
    }
}

impl Future for LicenseOperation {
    type Output = LicenseStateSnapshot;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        match slot.result.take() {
            Some(snapshot) => Poll::Ready(snapshot),
            None => {
                slot.waker = Some(context.waker().clone());
                Poll::Pending
            }
        }
    }
}

impl LicenseOperation {
    pub(crate) fn ready(snapshot: LicenseStateSnapshot) -> Self {
        Self {
            slot: Arc::new(Mutex::new(LicenseOperationSlot {
                result: Some(snapshot),
                waker: None,
            })),
        }
    }
}
