//! Process-local BBA ownership, distinct from any individual EXI transaction.

use core::sync::atomic::{AtomicBool, Ordering};

static OWNED: AtomicBool = AtomicBool::new(false);

/// Exclusive lifetime token. This does not initialize the peripheral or
/// report link readiness.
pub(crate) struct BbaOwner(());

impl BbaOwner {
    pub(crate) fn acquire() -> Option<Self> {
        if OWNED
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            Some(Self(()))
        } else {
            None
        }
    }
}

impl Drop for BbaOwner {
    fn drop(&mut self) {
        OWNED.store(false, Ordering::Release);
    }
}
