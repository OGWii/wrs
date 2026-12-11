//! Read-only exFAT access bound to a USB media session.
use crate::{DirectoryHandle, Error, FileInfo, ReadHandle, Volume};
use ogc_usbstorage_lifecycle::session::{CheckedSessionBackend, DiscReadSession, SessionBackend};

#[cfg(target_arch = "powerpc")]
pub type UsbVolume = SessionVolume<ogc_usbstorage_sys::WiiSessionBackend>;

/// A read-only exFAT volume. It borrows the USB drive session and never
/// shuts down a USB slot, including when mounting fails or the value drops.
pub struct SessionVolume<B: SessionBackend> {
    session: DiscReadSession<B>,
    volume: Volume,
}

impl<B: CheckedSessionBackend + Send + 'static> SessionVolume<B> {
    pub fn mount(session: DiscReadSession<B>) -> Result<Self, Error> {
        Self::validate(&session)?;
        let geometry = session.geometry();
        let reader_session = session.clone();
        let volume = Volume::mount_with_reader(
            u64::from(geometry.sector_count()),
            geometry.sector_size() as usize,
            move |first, count, output| {
                reader_session
                    .read_sectors(first, count, output)
                    .map_err(|_| Error::Io)
            },
        )?;
        Self::validate(&session)?;
        Ok(Self { session, volume })
    }

    // Verify the identity even on cache hits, seek and EOF. Never read sector
    // zero to validate a handle, and never replace a filesystem error.
    fn checked<T>(&mut self, op: impl FnOnce(&mut Volume) -> Result<T, Error>) -> Result<T, Error> {
        Self::validate(&self.session)?;
        let value = op(&mut self.volume)?;
        Self::validate(&self.session)?;
        Ok(value)
    }

    fn validate(session: &DiscReadSession<B>) -> Result<(), Error> {
        match session.is_current() {
            Ok(true) => Ok(()),
            _ => Err(Error::Io),
        }
    }

    pub fn open(&mut self, path: &str) -> Result<ReadHandle, Error> {
        self.checked(|volume| volume.open_handle(path))
    }

    /// Advance only on success. On error, discard the output buffer contents.
    pub fn read(&mut self, handle: &mut ReadHandle, output: &mut [u8]) -> Result<usize, Error> {
        handle.try_advance(|file| self.checked(|volume| volume.read_handle(file, output)))
    }

    /// File length in bytes on this mount, without changing the current position.
    pub fn handle_len(&mut self, handle: &mut ReadHandle) -> Result<u64, Error> {
        self.checked(|volume| volume.handle_len(handle))
    }

    /// Set the absolute byte offset. Reads at or beyond EOF return zero.
    pub fn seek_handle(&mut self, handle: &mut ReadHandle, position: u64) -> Result<(), Error> {
        handle.try_advance(|file| self.checked(|volume| volume.seek_handle(file, position)))
    }

    /// Start an independent directory cursor on the bound read-only volume.
    pub fn open_dir_handle(&mut self, path: &str) -> Result<DirectoryHandle, Error> {
        self.checked(|volume| volume.open_dir_handle(path))
    }

    /// Return the next entry. Only a successful end of directory returns None.
    pub fn next_dir_handle(
        &mut self,
        handle: &mut DirectoryHandle,
    ) -> Result<Option<FileInfo>, Error> {
        handle.try_advance(|dir| self.checked(|volume| volume.next_dir_handle(dir)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ogc_usbstorage_lifecycle::{
        drives::{DriveState, SessionReadError},
        geometry::DiscGeometry,
    };
    use std::{
        sync::{Arc, Mutex, atomic::Ordering},
        vec,
        vec::Vec,
    };

    struct Slot {
        drive: DriveState,
        image: Vec<u8>,
    }
    struct State {
        slots: [Slot; 2],
        reads: Vec<(usize, u32)>,
        closes: Vec<usize>,
        remove_on_data: Option<u32>,
        fail_check: Option<usize>,
    }
    #[derive(Clone)]
    struct Fake(Arc<Mutex<State>>);
    impl CheckedSessionBackend for Fake {
        fn is_current(&self, session: &DiscReadSession<Self>) -> Result<bool, i32> {
            let mut state = self.0.lock().unwrap();
            if let Some(remaining) = state.fail_check.as_mut() {
                if *remaining == 0 {
                    state.fail_check = None;
                    return Err(-1);
                }
                *remaining -= 1;
            }
            Ok(state.slots[session.slot()].drive.media_identity() == Some(session.identity()))
        }
    }
    impl SessionBackend for Fake {
        type Error = i32;
        fn read(
            &self,
            session: &DiscReadSession<Self>,
            first: u32,
            count: u16,
            out: &mut [u8],
        ) -> Result<(), i32> {
            let mut state = self.0.lock().unwrap();
            let State {
                slots,
                reads,
                remove_on_data,
                ..
            } = &mut *state;
            let slot = &slots[session.slot()];
            slot.drive
                .read_if_current(
                    session.identity(),
                    session.geometry(),
                    first,
                    count,
                    out,
                    |buffer| {
                        reads.push((session.slot(), first));
                        let offset = first as usize * session.geometry().sector_size() as usize;
                        buffer.copy_from_slice(&slot.image[offset..offset + buffer.len()]);
                        if remove_on_data.is_some_and(|target| {
                            (target == u32::MAX && first != 0) || target == first
                        }) {
                            *remove_on_data = None;
                            slot.drive.remove();
                        }
                        Ok::<(), i32>(())
                    },
                )
                .map_err(|e| match e {
                    SessionReadError::InvalidRange => -1,
                    SessionReadError::Stale => -2,
                    SessionReadError::Transport(e) => e,
                })
        }
        fn close(&self, session: &DiscReadSession<Self>) -> Result<(), i32> {
            let mut state = self.0.lock().unwrap();
            let State { slots, closes, .. } = &mut *state;
            let drive = &slots[session.slot()].drive;
            drive
                .close_if_current(session.identity(), || {
                    closes.push(session.slot());
                    drive.reset();
                })
                .ok_or(-2)
        }
    }
    fn bind(fake: &Fake, slot: usize) -> DiscReadSession<Fake> {
        let state = fake.0.lock().unwrap();
        let drive = &state.slots[slot].drive;
        let sectors = (state.slots[slot].image.len() / 512) as u32;
        let mut reply = [0; 8];
        reply[..4].copy_from_slice(&(sectors - 1).to_be_bytes());
        reply[4..].copy_from_slice(&512u32.to_be_bytes());
        DiscReadSession::new(
            slot,
            drive.media_identity().unwrap(),
            DiscGeometry::from_capacity10(reply, 0, 0).unwrap(),
            fake.clone(),
        )
    }
    fn reselect(fake: &Fake, slot: usize) -> DiscReadSession<Fake> {
        {
            let state = fake.0.lock().unwrap();
            let drive = &state.slots[slot].drive;
            drive.reset();
            drive.removed.store(false, Ordering::Release);
            drive.device_id.store(17 + slot as i32, Ordering::Release);
            assert!(drive.publish());
        }
        bind(fake, slot)
    }
    fn synthetic_usb() -> Fake {
        let image = crate::reader::mount::tests::app_delete_fixture(0x20, false)
            .take()
            .into_flattened();
        Fake(Arc::new(Mutex::new(State {
            slots: [
                Slot {
                    drive: DriveState::new(),
                    image,
                },
                Slot {
                    drive: DriveState::new(),
                    image: vec![],
                },
            ],
            reads: vec![],
            closes: vec![],
            remove_on_data: None,
            fail_check: None,
        })))
    }

    #[test]
    fn usb_cached_read_and_metadata_do_not_probe_sector_zero() {
        let fake = synthetic_usb();
        let mut volume = SessionVolume::mount(reselect(&fake, 0)).unwrap();
        let mut file = volume.open("/a.txt").unwrap();
        let mut out = [0; 5];
        assert_eq!(volume.read(&mut file, &mut out), Ok(5));
        assert_eq!(&out, b"hello");
        fake.0.lock().unwrap().reads.clear();
        assert_eq!(volume.read(&mut file, &mut out[..1]), Ok(1));
        assert_eq!(out[0], b' ');
        assert!(fake.0.lock().unwrap().reads.is_empty());
    }

    #[test]
    fn usb_uses_bound_volume_for_seek_length_and_nested_iteration() {
        let fake = synthetic_usb();
        let mut volume = SessionVolume::mount(reselect(&fake, 0)).unwrap();
        let mut file = volume.open("/a.txt").unwrap();
        fake.0.lock().unwrap().reads.clear();
        assert_eq!(volume.handle_len(&mut file), Ok(16));
        assert_eq!(volume.seek_handle(&mut file, 6), Ok(()));
        assert!(fake.0.lock().unwrap().reads.is_empty());
        let mut out = [0; 5];
        assert_eq!(volume.read(&mut file, &mut out), Ok(5));
        assert_eq!(&out, b"world");
        let mut dir = volume.open_dir_handle("/apps").unwrap();
        for name in ["remove", "keep"] {
            let info = volume.next_dir_handle(&mut dir).unwrap().unwrap();
            assert!(info.is_dir);
            assert_eq!(info.name, name);
        }
        assert_eq!(volume.next_dir_handle(&mut dir), Ok(None));
        assert_eq!(
            volume.open_dir_handle("/a.txt").err(),
            Some(Error::NotDirectory)
        );
        assert_eq!(volume.open("/apps").err(), Some(Error::IsDirectory));
        assert_eq!(volume.open("/absent").err(), Some(Error::NotFound));
        assert_eq!(volume.seek_handle(&mut file, u64::MAX), Ok(()));
        assert_eq!(volume.read(&mut file, &mut out), Ok(0));
        drop(volume);
        let state = fake.0.lock().unwrap();
        assert!(state.closes.is_empty());
        assert!(state.reads.iter().all(|&(slot, lba)| slot == 0 && lba != 0));
    }

    #[test]
    fn usb_rejects_old_generation_and_foreign_handles_without_media_io() {
        let fake = synthetic_usb();
        let mut old = SessionVolume::mount(reselect(&fake, 0)).unwrap();
        let mut file = old.open("/a.txt").unwrap();
        let mut dir = old.open_dir_handle("/").unwrap();
        let mut new = SessionVolume::mount(reselect(&fake, 0)).unwrap();
        fake.0.lock().unwrap().reads.clear();
        assert_eq!(old.handle_len(&mut file), Err(Error::Io));
        assert_eq!(old.seek_handle(&mut file, 1), Err(Error::Io));
        assert_eq!(old.open_dir_handle("/").err(), Some(Error::Io));
        assert_eq!(old.next_dir_handle(&mut dir), Err(Error::Io));
        assert_eq!(old.read(&mut file, &mut []), Err(Error::Io));
        assert_eq!(new.handle_len(&mut file), Err(Error::InvalidHandle));
        assert_eq!(new.seek_handle(&mut file, 1), Err(Error::InvalidHandle));
        assert_eq!(new.next_dir_handle(&mut dir), Err(Error::InvalidHandle));
        assert_eq!(new.read(&mut file, &mut []), Err(Error::InvalidHandle));
        assert!(fake.0.lock().unwrap().reads.is_empty());
    }

    #[test]
    fn usb_postcheck_rejects_results_without_advancing_cursors() {
        let fake = synthetic_usb();
        let mut volume = SessionVolume::mount(reselect(&fake, 0)).unwrap();
        let mut file = volume.open("/a.txt").unwrap();
        let mut dir = volume.open_dir_handle("/").unwrap();
        let fail_after = || fake.0.lock().unwrap().fail_check = Some(1);
        fail_after();
        assert_eq!(volume.open("/a.txt").err(), Some(Error::Io));
        fail_after();
        assert_eq!(volume.open_dir_handle("/").err(), Some(Error::Io));
        fail_after();
        assert_eq!(volume.handle_len(&mut file), Err(Error::Io));
        fail_after();
        assert_eq!(volume.seek_handle(&mut file, 6), Err(Error::Io));
        fail_after();
        assert_eq!(volume.next_dir_handle(&mut dir), Err(Error::Io));
        assert_eq!(
            volume.next_dir_handle(&mut dir).unwrap().unwrap().name,
            "a.txt"
        );
        let mut out = [0; 5];
        fail_after();
        assert_eq!(volume.read(&mut file, &mut out), Err(Error::Io));
        assert_eq!(volume.read(&mut file, &mut out), Ok(5));
        assert_eq!(&out, b"hello");
    }

    #[test]
    fn usb_removal_during_directory_data_never_becomes_eof() {
        let fake = synthetic_usb();
        let mut volume = SessionVolume::mount(reselect(&fake, 0)).unwrap();
        let mut dir = volume.open_dir_handle("/apps").unwrap();
        fake.0.lock().unwrap().remove_on_data = Some(60);
        assert_eq!(volume.next_dir_handle(&mut dir), Err(Error::Io));
        assert_eq!(volume.next_dir_handle(&mut dir), Err(Error::Io));
        assert!(fake.0.lock().unwrap().closes.is_empty());
    }

    #[test]
    #[ignore = "requires independently populated image in OGC_EXFAT_TEST_IMAGE"]
    fn real_session_and_volume_use_only_the_bound_transport() {
        let image = std::fs::read(std::env::var("OGC_EXFAT_TEST_IMAGE").unwrap()).unwrap();
        let expected = include_bytes!("../../ogc-nincfg/tests/fixtures/nintendont-v11.bin");
        let file_lba = u32::try_from(
            image
                .windows(expected.len())
                .position(|bytes| bytes == expected)
                .unwrap()
                / 512,
        )
        .unwrap();
        let mut second = image.clone();
        second.extend_from_slice(&[0; 512]);
        let fake = Fake(Arc::new(Mutex::new(State {
            slots: [
                Slot {
                    drive: DriveState::new(),
                    image,
                },
                Slot {
                    drive: DriveState::new(),
                    image: second,
                },
            ],
            reads: vec![],
            closes: vec![],
            remove_on_data: None,
            fail_check: None,
        })));
        let old = reselect(&fake, 0);
        let other = reselect(&fake, 1);
        assert_ne!(
            old.geometry().sector_count(),
            other.geometry().sector_count()
        );
        fake.0.lock().unwrap().remove_on_data = Some(u32::MAX);
        assert!(matches!(SessionVolume::mount(old.clone()), Err(Error::Io)));
        assert!(fake.0.lock().unwrap().closes.is_empty());
        assert!(
            fake.0
                .lock()
                .unwrap()
                .reads
                .iter()
                .any(|&(slot, lba)| slot == 0 && lba != 0)
        );
        let replacement = reselect(&fake, 0);
        assert_eq!(old.read_sectors(0, 1, &mut [0; 512]), Err(-2));
        assert_eq!(old.close_if_current(), Err(-2));
        assert!(fake.0.lock().unwrap().closes.is_empty());
        let mut volume = SessionVolume::mount(replacement.clone()).unwrap();
        let mut handle = volume.open("/nincfg.bin").unwrap();
        fake.0.lock().unwrap().remove_on_data = Some(file_lba);
        let mut bytes = [0; 548];
        assert_eq!(volume.read(&mut handle, &mut bytes), Err(Error::Io));
        assert!(fake.0.lock().unwrap().reads.contains(&(0, file_lba)));
        assert!(fake.0.lock().unwrap().closes.is_empty());
        assert_eq!(replacement.close_if_current(), Ok(()));
        let newest = reselect(&fake, 0);
        let reads_before_stale = fake.0.lock().unwrap().reads.len();
        assert_eq!(volume.read(&mut handle, &mut bytes), Err(Error::Io));
        assert_eq!(fake.0.lock().unwrap().reads.len(), reads_before_stale);
        assert_eq!(replacement.close_if_current(), Err(-2));
        drop(volume);
        assert_eq!(fake.0.lock().unwrap().closes, [0]);
        let mut volume = SessionVolume::mount(newest.clone()).unwrap();
        let mut handle = volume.open("/nincfg.bin").unwrap();
        assert_eq!(volume.read(&mut handle, &mut bytes), Ok(548));
        assert_eq!(
            &bytes,
            include_bytes!("../../ogc-nincfg/tests/fixtures/nintendont-v11.bin")
        );
        drop(volume);
        assert_eq!(fake.0.lock().unwrap().closes, [0]);
        let mut second_volume = SessionVolume::mount(other.clone()).unwrap();
        let mut handle = second_volume.open("/nincfg.bin").unwrap();
        assert_eq!(second_volume.read(&mut handle, &mut bytes), Ok(548));
        assert_eq!(
            &bytes,
            include_bytes!("../../ogc-nincfg/tests/fixtures/nintendont-v11.bin")
        );
        drop(second_volume);
        assert_eq!(newest.close_if_current(), Ok(()));
        assert_eq!(other.close_if_current(), Ok(()));
        let state = fake.0.lock().unwrap();
        assert_eq!(state.closes, [0, 0, 1]);
        assert!(state.reads.iter().any(|&(slot, _)| slot == 1));
    }
}
