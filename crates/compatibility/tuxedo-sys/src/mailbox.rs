//! Caller-backed Tuxedo mailbox for the single-core PowerPC scheduler.

use core::sync::atomic::{AtomicU32, Ordering};
use core::{cell::UnsafeCell, mem::ManuallyDrop};

pub use lwp::FutexError;
use ogc_lwp_driver as lwp;

/// FIFO mailbox over exclusively borrowed storage. Messages are machine words.
///
/// The Rust type does not expose or emulate the raw C struct layout.
pub struct KMailbox<'a> {
    ring: UnsafeCell<Ring<'a>>,
    pending: AtomicU32,
}

// SAFETY: Nintendo PowerPC targets have one CPU. All mutable ring access
// masks external interrupts and does not call into the scheduler or user code.
// The borrowed storage cannot be accessed elsewhere until the mailbox drops.
unsafe impl Sync for KMailbox<'_> {}

struct Ring<'a> {
    slots: &'a mut [usize],
    head: usize,
}

struct IrqMask(u32);

impl IrqMask {
    fn enter() -> Self {
        Self(lwp::critical_enter())
    }
}

impl Drop for IrqMask {
    fn drop(&mut self) {
        lwp::critical_exit(self.0);
    }
}

impl<'a> KMailbox<'a> {
    /// Prepare an empty mailbox without allocating or zeroing caller storage.
    ///
    /// Rejects zero capacity and sizes outside C's 16-bit capacity field.
    pub fn new(slots: &'a mut [usize]) -> Option<Self> {
        if slots.is_empty() || slots.len() > usize::from(u16::MAX) {
            return None;
        }
        Some(Self {
            ring: UnsafeCell::new(Ring { slots, head: 0 }),
            pending: AtomicU32::new(0),
        })
    }

    /// Try to send one word without waiting for space.
    ///
    /// Returns false without enqueuing if the ring is full. True means the
    /// word was accepted, not that a receiver ran.
    ///
    /// A successful send makes at most one waiting receiver runnable. In
    /// ordinary context with interrupts initially enabled, a selected strictly
    /// higher-priority receiver can run before this call returns. Calls from a
    /// maskable interrupt or with interrupts already masked do not switch inline.
    /// A send selects the waiting receiver with the highest effective priority.
    /// At equal priority, it selects the receiver that entered that priority
    /// first. A change moves a blocked receiver behind existing receivers at
    /// the new priority.
    #[must_use = "false means the mailbox was full and the word was not enqueued"]
    pub fn try_send(&self, message: usize) -> bool {
        let irq = IrqMask::enter();
        {
            // SAFETY: No other ring reference is live while IRQs are masked.
            let ring = unsafe { &mut *self.ring.get() };
            let pending = self.pending.load(Ordering::Relaxed) as usize;
            let capacity = ring.slots.len();
            if pending == capacity {
                return false;
            }
            // Both summands are below a validated 16-bit capacity.
            let tail = (ring.head + pending) % capacity;
            ring.slots[tail] = message;
            self.pending.store((pending + 1) as u32, Ordering::Relaxed);
        }
        let key = core::ptr::addr_of!(self.pending) as usize;
        let irq = ManuallyDrop::new(irq);
        // SAFETY: Publication and wake share the original IRQ mask. The ring
        // borrow has ended, the mailbox stays live, and this consumes the mask.
        unsafe { lwp::mailbox_wake_one_and_exit(key, irq.0) };
        true
    }

    /// Return the oldest queued word without waiting. May run in a maskable interrupt.
    pub fn try_recv(&self) -> Option<usize> {
        let _irq = IrqMask::enter();
        let pending = self.pending.load(Ordering::Relaxed);
        if pending == 0 {
            return None;
        }
        // SAFETY: No other ring reference is live while IRQs are masked.
        let ring = unsafe { &mut *self.ring.get() };
        let message = ring.slots[ring.head];
        ring.head = (ring.head + 1) % ring.slots.len();
        self.pending.store(pending - 1, Ordering::Relaxed);
        Some(message)
    }

    /// Receive the oldest queued word, waiting when empty.
    ///
    /// A receiver holds a borrow across the wait, so the mailbox and its
    /// storage cannot move or expire. If empty in an exception or with
    /// interrupts disabled, this returns an error rather than blocking.
    pub fn recv(&self) -> Result<usize, FutexError> {
        loop {
            if let Some(message) = self.try_recv() {
                return Ok(message);
            }
            // Another receiver can take the word after a wake. Test the
            // actual condition again rather than consuming an empty slot.
            lwp::mailbox_wait_for_word(&self.pending)?;
        }
    }
}
