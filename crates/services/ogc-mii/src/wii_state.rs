//! Host-testable state for the platform backends.
use core::sync::atomic::{AtomicU32, Ordering};

use crate::error::{MiiError, MiiResult};
use crate::record::{MiiCreationId, get_be32, put_be32};
use crate::resource::AlignedBuf;

/// Reserve a controller across both copies and the final readback.
pub(super) struct RemoteSession(u32);

static ACTIVE_CHANNELS: AtomicU32 = AtomicU32::new(0);

impl RemoteSession {
    pub(super) fn acquire(chan: i32) -> MiiResult<Self> {
        if !(0..=3).contains(&chan) {
            return Err(MiiError::Arg);
        }
        let bit = 1 << chan;
        if ACTIVE_CHANNELS.fetch_or(bit, Ordering::Acquire) & bit != 0 {
            return Err(MiiError::Io);
        }
        Ok(Self(bit))
    }
}

impl Drop for RemoteSession {
    fn drop(&mut self) {
        ACTIVE_CHANNELS.fetch_and(!self.0, Ordering::Release);
    }
}

const TIME_MASK: u32 = 0x0fff_ffff;
const UNUSED: u32 = u32::MAX;

pub(super) struct CreationClock(AtomicU32);

impl CreationClock {
    pub(super) const fn new() -> Self {
        Self(AtomicU32::new(UNUSED))
    }

    /// Reserve one four-second step per caller without changing flag or home bits.
    /// Unlike C's static last value, zero is valid both at startup and after wrap.
    pub(super) fn reserve(&self, id: &mut MiiCreationId) {
        let word = get_be32(id, 0);
        let sample = word & TIME_MASK;
        let mut last = self.0.load(Ordering::Relaxed);
        loop {
            // Treat jumps of half the 28-bit period or more as stale readings.
            // A delayed pre-wrap sample must not reissue an earlier ID.
            let delta = sample.wrapping_sub(last) & TIME_MASK;
            let next = if last == UNUSED || (1..=TIME_MASK / 2).contains(&delta) {
                sample
            } else {
                (last + 1) & TIME_MASK
            };
            // Only this counter is shared. No external data is published.
            match self
                .0
                .compare_exchange_weak(last, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => {
                    put_be32(id, 0, (word & !TIME_MASK) | next);
                    return;
                }
                Err(current) => last = current,
            }
        }
    }
}

/// C uses one static aligned buffer. Each Rust storage handle owns a lazy
/// allocation so concurrent transfers do not alias or consume 8 KiB of stack.
pub(super) struct NandBuffer(Option<AlignedBuf>);

impl NandBuffer {
    pub(super) const fn new() -> Self {
        Self(None)
    }

    pub(super) fn get(&mut self) -> MiiResult<&mut [u8]> {
        let buf = match &mut self.0 {
            Some(buf) => buf,
            slot @ None => slot.insert(AlignedBuf::new_zeroed(8 * 1024)?),
        };
        Ok(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    #[test]
    fn exclusive_remote_session_releases_on_drop() {
        assert!(matches!(RemoteSession::acquire(4), Err(MiiError::Arg)));
        let guard = RemoteSession::acquire(0).unwrap();
        assert!(matches!(RemoteSession::acquire(0), Err(MiiError::Io)));
        let _other = RemoteSession::acquire(1).unwrap();
        drop(guard);
        let _again = RemoteSession::acquire(0).unwrap();
    }

    fn reserve(clock: &CreationClock, sample: u32) -> u32 {
        let mut id = [0xaa; 8];
        put_be32(&mut id, 0, 0x9000_0000 | sample);
        clock.reserve(&mut id);
        assert_eq!(id[0] >> 4, 9);
        assert_eq!(id[4..], [0xaa; 4]);
        get_be32(&id, 0) & TIME_MASK
    }

    #[test]
    fn zero_rollback_and_rollover() {
        let clock = CreationClock::new();
        assert_eq!(
            [0, 0, 20, 5, 21].map(|t| reserve(&clock, t)),
            [0, 1, 20, 21, 22]
        );
        let clock = CreationClock::new();
        assert_eq!(
            [TIME_MASK, TIME_MASK, TIME_MASK, 0, 5].map(|t| reserve(&clock, t)),
            [TIME_MASK, 0, 1, 2, 5]
        );
    }

    #[test]
    fn simultaneous_callers_reserve_distinct_steps() {
        let clock = CreationClock::new();
        let barrier = std::sync::Barrier::new(8);
        let mut steps = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        reserve(&clock, 0)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .collect::<Vec<_>>()
        });
        steps.sort_unstable();
        assert_eq!(steps, [0, 1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn transfer_buffer_is_aligned_private_and_reused() {
        let mut a = NandBuffer::new();
        let mut b = NandBuffer::new();
        assert!(a.0.is_none());
        let ptr = a.get().unwrap().as_ptr();
        assert_eq!(ptr as usize % 32, 0);
        assert_eq!(a.get().unwrap().len(), 8192);
        assert_eq!(a.get().unwrap().as_ptr(), ptr);
        assert_ne!(b.get().unwrap().as_ptr(), ptr);
    }
}
