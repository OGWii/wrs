//! State owned by one USB disc. The caller serializes selection and close.
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

// IOS encodes USB v5 vendor identities with the sign bit set. Only the
// explicitly reserved value means that no device identity is present.
const NO_DEVICE_ID: i32 = -1;
// IOS OH0 reports zero for each legacy entry and opens it by VID/PID.
const LEGACY_OH0_DEVICE_ID: i32 = 0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MediaIdentity {
    pub device_id: i32,
    pub lun: u8,
    generation: u32,
}

/// Exact transport claim, including failed opens that never published media.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransportClaim(u32);

/// Failure of a session-bound sector transfer.
#[derive(Debug, Eq, PartialEq)]
pub enum SessionReadError<E> {
    InvalidRange,
    Stale,
    Transport(E),
}

pub struct DriveState {
    generation: AtomicU32,
    claim_epoch: AtomicU32,
    claim_active: AtomicBool,
    published: AtomicBool,
    pub mounted: AtomicBool,
    pub lun: AtomicU32,
    pub device_id: AtomicI32,
    pub vid: AtomicU32,
    pub pid: AtomicU32,
    pub last_used: AtomicU32,
    pub usb2_mode: AtomicBool,
    pub removed: AtomicBool,
}

impl Default for DriveState {
    fn default() -> Self {
        Self::new()
    }
}

impl DriveState {
    pub const fn new() -> Self {
        Self {
            generation: AtomicU32::new(0),
            claim_epoch: AtomicU32::new(0),
            claim_active: AtomicBool::new(false),
            published: AtomicBool::new(false),
            mounted: AtomicBool::new(false),
            lun: AtomicU32::new(0),
            device_id: AtomicI32::new(NO_DEVICE_ID),
            vid: AtomicU32::new(0),
            pid: AtomicU32::new(0),
            last_used: AtomicU32::new(0),
            usb2_mode: AtomicBool::new(false),
            removed: AtomicBool::new(false),
        }
    }

    /// Release identity only after the transport has actually closed.
    pub fn reset(&self) {
        self.claim_active.store(false, Ordering::Release);
        self.published.store(false, Ordering::Release);
        self.mounted.store(false, Ordering::Release);
        self.lun.store(0, Ordering::Release);
        self.device_id.store(NO_DEVICE_ID, Ordering::Release);
        self.vid.store(0, Ordering::Release);
        self.pid.store(0, Ordering::Release);
    }

    /// Reserve an identity before opening IOS, with the selection lock held.
    pub fn claim_transport(&self, device_id: i32, vid: u16, pid: u16) -> bool {
        if device_id == NO_DEVICE_ID || self.claim_active.load(Ordering::Acquire) {
            return false;
        }
        let Some(epoch) = self.claim_epoch.load(Ordering::Relaxed).checked_add(1) else {
            return false;
        };
        self.claim_epoch.store(epoch, Ordering::Release);
        self.device_id.store(device_id, Ordering::Release);
        self.vid.store(u32::from(vid), Ordering::Release);
        self.pid.store(u32::from(pid), Ordering::Release);
        self.claim_active.store(true, Ordering::Release);
        true
    }

    pub fn transport_claim(&self) -> Option<TransportClaim> {
        self.claim_active
            .load(Ordering::Acquire)
            .then(|| TransportClaim(self.claim_epoch.load(Ordering::Acquire)))
    }

    /// Allow retry without media geometry, but never act on a different open.
    pub fn close_if_claimed<T>(
        &self,
        claim: TransportClaim,
        close: impl FnOnce() -> T,
    ) -> Option<T> {
        (self.transport_claim() == Some(claim)).then(close)
    }

    /// Removal callbacks retain ownership until the next serialized close.
    pub fn remove(&self) {
        self.removed.store(true, Ordering::Release);
        self.mounted.store(false, Ordering::Release);
    }

    /// Test a candidate with the selection lock held, including unpublished claims.
    pub fn can_select(&self, candidate_id: i32, vid: u16, pid: u16) -> bool {
        if candidate_id == NO_DEVICE_ID {
            return false;
        }
        if self.device_id.load(Ordering::Acquire) != candidate_id {
            return true;
        }
        candidate_id == LEGACY_OH0_DEVICE_ID
            && (self.vid.load(Ordering::Acquire) != u32::from(vid)
                || self.pid.load(Ordering::Acquire) != u32::from(pid))
    }

    /// Snapshot the identity while the caller holds the selection and close lock.
    pub fn media_identity(&self) -> Option<MediaIdentity> {
        if !self.mounted.load(Ordering::Acquire) || self.removed.load(Ordering::Acquire) {
            return None;
        }
        self.cleanup_identity()
    }

    // A removed medium or a failed close may still own its IOS handle.
    // Reset clears this identity before a new open can reuse the same slot/ID.
    fn cleanup_identity(&self) -> Option<MediaIdentity> {
        if !self.published.load(Ordering::Acquire) {
            return None;
        }
        let generation = self.generation.load(Ordering::Acquire);
        let device_id = self.device_id.load(Ordering::Acquire);
        let lun = u8::try_from(self.lun.load(Ordering::Acquire)).ok()?;
        (generation != 0 && device_id != NO_DEVICE_ID).then_some(MediaIdentity {
            device_id,
            lun,
            generation,
        })
    }

    /// Run cleanup only for this identity. The caller must hold the lock
    /// that serializes device selection and transport close.
    pub fn close_if_current<T>(
        &self,
        identity: MediaIdentity,
        close: impl FnOnce() -> T,
    ) -> Option<T> {
        if self.cleanup_identity() == Some(identity) {
            Some(close())
        } else {
            None
        }
    }

    /// Validate the bound identity and geometry around one transport read.
    /// The caller serializes this operation against selection and close.
    pub fn read_if_current<E>(
        &self,
        identity: MediaIdentity,
        geometry: crate::geometry::DiscGeometry,
        first: u32,
        count: u16,
        destination: &mut [u8],
        read: impl FnOnce(&mut [u8]) -> Result<(), E>,
    ) -> Result<(), SessionReadError<E>> {
        if geometry.transfer_bytes(first, count) != Some(destination.len()) {
            return Err(SessionReadError::InvalidRange);
        }
        if self.media_identity() != Some(identity) {
            return Err(SessionReadError::Stale);
        }
        read(destination).map_err(SessionReadError::Transport)?;
        if self.media_identity() != Some(identity) {
            return Err(SessionReadError::Stale);
        }
        Ok(())
    }

    /// Publish only after LUN setup; a callback during setup wins.
    pub fn publish(&self) -> bool {
        // Never reuse a generation, even when IOS reuses a device ID and LUN.
        // The disc lock serializes publishers. The callback never changes
        // the generation; it invalidates the mount with the removal flag.
        let Some(next) = self.generation.load(Ordering::Relaxed).checked_add(1) else {
            self.mounted.store(false, Ordering::Release);
            return false;
        };
        self.generation.store(next, Ordering::Release);
        self.published.store(true, Ordering::Release);
        self.mounted.store(true, Ordering::Release);
        if self.removed.load(Ordering::Acquire) {
            self.mounted.store(false, Ordering::Release);
            false
        } else {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_unpublished_open_retains_only_its_own_cleanup_claim() {
        let drive = DriveState::new();
        assert!(drive.claim_transport(17, 0x1234, 0x5678));
        let old = drive.transport_claim().unwrap();
        assert!(drive.media_identity().is_none());
        assert_eq!(drive.close_if_claimed(old, || -7), Some(-7));
        assert!(!drive.claim_transport(17, 0x1234, 0x5678));
        assert_eq!(drive.close_if_claimed(old, || drive.reset()), Some(()));
        assert!(drive.claim_transport(17, 0x1234, 0x5678));
        assert_eq!(
            drive.close_if_claimed(old, || panic!("closed the replacement")),
            None::<()>
        );
        assert_ne!(drive.transport_claim(), Some(old));
    }

    #[test]
    fn conditional_close_never_closes_reselected_device() {
        let drive = DriveState::new();
        drive.device_id.store(17, Ordering::Release);
        assert!(drive.publish());
        let old = drive.media_identity().unwrap();
        drive.remove();
        drive.reset();
        drive.removed.store(false, Ordering::Release);
        drive.device_id.store(17, Ordering::Release);
        assert!(drive.publish());
        let mut calls = 0;
        assert_eq!(
            drive.close_if_current(old, || {
                calls += 1;
                Ok::<(), i32>(())
            }),
            None
        );
        assert_eq!(calls, 0);
        let current = drive.media_identity().unwrap();
        assert_eq!(
            drive.close_if_current(current, || {
                calls += 1;
                Err::<(), i32>(-7)
            }),
            Some(Err(-7))
        );
        assert_eq!(calls, 1);
    }
    #[test]
    fn owner_can_retry_failed_close_without_touching_replacement() {
        let drive = DriveState::new();
        drive.device_id.store(17, Ordering::Release);
        assert!(drive.publish());
        let owner = drive.media_identity().unwrap();
        assert_eq!(
            drive.close_if_current(owner, || {
                drive.mounted.store(false, Ordering::Release);
                Err::<(), _>(-7)
            }),
            Some(Err(-7))
        );
        assert_eq!(drive.media_identity(), None);
        drive.remove();
        assert_eq!(drive.close_if_current(owner, || drive.reset()), Some(()));
        drive.removed.store(false, Ordering::Release);
        drive.device_id.store(17, Ordering::Release);
        let mut closed = false;
        assert_eq!(drive.close_if_current(owner, || closed = true), None);
        assert!(drive.publish());
        assert_eq!(drive.close_if_current(owner, || closed = true), None);
        assert!(!closed);
    }

    #[test]
    fn session_reads_reject_removal_reselection_and_invalid_ranges() {
        use crate::geometry::DiscGeometry;
        let drives = [DriveState::new(), DriveState::new()];
        let geometries = [
            DiscGeometry::from_capacity10([0, 0, 0, 1, 0, 0, 2, 0], 0, 0).unwrap(),
            DiscGeometry::from_capacity10([0, 0, 0, 2, 0, 0, 16, 0], 0, 0).unwrap(),
        ];
        for (i, drive) in drives.iter().enumerate() {
            drive.device_id.store(41 + i as i32, Ordering::Release);
            assert!(drive.publish());
        }
        let old = drives[0].media_identity().unwrap();
        let second = drives[1].media_identity().unwrap();
        let mut calls = 0;
        assert_eq!(
            drives[0].read_if_current(old, geometries[0], 2, 1, &mut [0; 512], |_| {
                calls += 1;
                Ok::<_, ()>(())
            }),
            Err(SessionReadError::InvalidRange)
        );
        assert_eq!(calls, 0);
        let mut other = [0; 4096];
        assert_eq!(
            drives[1].read_if_current(second, geometries[1], 2, 1, &mut other, |out| {
                out.fill(0x5a);
                Ok::<_, ()>(())
            }),
            Ok(())
        );
        assert_eq!(other, [0x5a; 4096]);
        assert_eq!(
            drives[0].read_if_current(old, geometries[0], 0, 1, &mut [0; 512], |_| {
                drives[0].remove();
                Ok::<_, ()>(())
            }),
            Err(SessionReadError::Stale)
        );
        drives[0].reset();
        drives[0].removed.store(false, Ordering::Release);
        drives[0].device_id.store(41, Ordering::Release);
        assert!(drives[0].publish());
        let replacement = drives[0].media_identity().unwrap();
        assert_eq!(
            drives[0].read_if_current(old, geometries[0], 0, 1, &mut [0; 512], |_| {
                calls += 1;
                Ok::<_, ()>(())
            }),
            Err(SessionReadError::Stale)
        );
        assert_eq!(
            drives[0].close_if_current(old, || {
                calls += 1;
            }),
            None
        );
        assert_eq!(calls, 0);
        assert_eq!(
            drives[0].read_if_current(replacement, geometries[0], 0, 1, &mut [0; 512], |out| {
                out.fill(0x23);
                Ok::<_, ()>(())
            }),
            Ok(())
        );
        assert_eq!(
            drives[1].read_if_current(second, geometries[1], 0, 1, &mut other, |out| {
                out.fill(0x67);
                Ok::<_, ()>(())
            }),
            Ok(())
        );
        assert_eq!(other, [0x67; 4096]);
    }

    #[test]
    fn new_drive_starts_unmounted_and_unclaimed() {
        let drive = DriveState::new();
        assert!(!drive.mounted.load(Ordering::Acquire));
        assert_eq!(drive.device_id.load(Ordering::Acquire), -1);
        assert_eq!(drive.lun.load(Ordering::Acquire), 0);
        assert_eq!(drive.vid.load(Ordering::Acquire), 0);
        assert_eq!(drive.pid.load(Ordering::Acquire), 0);
        assert_eq!(drive.last_used.load(Ordering::Acquire), 0);
        assert!(!drive.usb2_mode.load(Ordering::Acquire));
        assert!(!drive.removed.load(Ordering::Acquire));
    }
    #[test]
    fn oh0_claim_keeps_other_models_eligible_through_unpublished_failure() {
        let first = DriveState::new();
        let second = DriveState::new();
        assert!(first.claim_transport(0, 0x1234, 0x5678));
        assert!(!first.can_select(0, 0x1234, 0x5678));
        assert!(first.can_select(0, 0x1234, 0x9012));
        assert!(first.can_select(0, 0x4321, 0x5678));
        assert!(second.claim_transport(0, 0x1234, 0x9012));
        first.remove();
        assert!(!first.can_select(0, 0x1234, 0x5678));
        first.reset();
        assert!(first.can_select(0, 0x1234, 0x5678));
        assert!(!second.can_select(0, 0x1234, 0x9012));
    }

    #[test]
    fn identical_models_remain_distinct_by_ios_id() {
        let first = DriveState::new();
        first.device_id.store(41, Ordering::Release);
        first.vid.store(0x1234, Ordering::Release);
        first.pid.store(0x5678, Ordering::Release);
        assert!(!first.can_select(41, 0x1234, 0x5678));
        assert!(first.can_select(42, 0x1234, 0x5678));
        assert!(!first.can_select(-1, 0x1234, 0x5678));
    }
    #[test]
    fn removing_or_closing_one_drive_preserves_the_other() {
        let drives = [DriveState::new(), DriveState::new()];
        for (index, drive) in drives.iter().enumerate() {
            drive.device_id.store(41 + index as i32, Ordering::Release);
            drive.last_used.store(100 + index as u32, Ordering::Release);
            drive.lun.store(index as u32, Ordering::Release);
            assert!(drive.publish());
        }
        drives[0].remove();
        assert!(!drives[0].mounted.load(Ordering::Acquire));
        assert!(!drives[0].can_select(41, 0x1234, 0x5678)); // failed close retains the claim
        assert!(drives[1].mounted.load(Ordering::Acquire));
        assert_eq!(drives[1].lun.load(Ordering::Acquire), 1);
        assert_eq!(drives[1].last_used.load(Ordering::Acquire), 101);
        drives[0].reset(); // successful close
        assert!(drives[0].can_select(41, 0x1234, 0x5678));
        assert_eq!(drives[1].device_id.load(Ordering::Acquire), 42);
        assert!(drives[1].mounted.load(Ordering::Acquire));
    }
    #[test]
    fn identity_follows_lun_and_is_not_reused_on_same_id_reinsert() {
        let drives = [DriveState::new(), DriveState::new()];
        for (i, drive) in drives.iter().enumerate() {
            drive.device_id.store(41 + i as i32, Ordering::Release);
            drive.lun.store(i as u32, Ordering::Release);
            assert!(drive.publish());
        }
        let first = drives[0].media_identity().unwrap();
        let second = drives[1].media_identity().unwrap();
        assert_eq!(second.lun, 1);
        assert_ne!(first, second);
        drives[0].remove();
        assert_eq!(drives[0].media_identity(), None);
        drives[0].reset();
        drives[0].removed.store(false, Ordering::Release);
        drives[0].device_id.store(41, Ordering::Release);
        assert!(drives[0].publish());
        assert_ne!(drives[0].media_identity(), Some(first));
        assert_eq!(drives[1].media_identity(), Some(second));
    }

    #[test]
    fn removal_during_mount_cannot_be_published_as_ready() {
        let drive = DriveState::new();
        drive.device_id.store(41, Ordering::Release);
        drive.remove();
        assert!(!drive.publish());
        assert!(!drive.mounted.load(Ordering::Acquire));
        assert!(!drive.can_select(41, 0x1234, 0x5678));
    }
}

#[cfg(test)]
mod signed_ios_device_tests {
    use super::*;
    #[test]
    fn vendor_id_is_opaque_and_survives_claim_publish_and_checked_cleanup() {
        let a = DriveState::new();
        let b = DriveState::new();
        let vendor = 0x8001_0101_u32 as i32;
        assert!(a.can_select(vendor, 0x1234, 0x5678));
        assert!(a.claim_transport(vendor, 0x1234, 0x5678));
        assert!(!b.claim_transport(-1, 0x1234, 0x5678));
        assert!(a.publish());
        let identity = a.media_identity().unwrap();
        assert_eq!(identity.device_id, vendor);
        assert!(!a.can_select(vendor, 0x1234, 0x5678));
        assert!(b.can_select(vendor, 0x1234, 0x5678));
        a.remove();
        assert!(a.media_identity().is_none());
        assert_eq!(a.close_if_current(identity, || 0), Some(0));
        a.reset();
        // The discovery path clears a latched removal before the new claim.
        a.removed.store(false, Ordering::Release);
        assert!(a.claim_transport(vendor, 0x1234, 0x5678));
        assert!(a.publish());
        assert_ne!(a.media_identity(), Some(identity));
        assert_eq!(
            a.close_if_current(identity, || panic!("stale close")),
            None::<()>
        );
    }
}
