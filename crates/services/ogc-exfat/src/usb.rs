//! Read-only exFAT access bound to a USB media session.
use crate::{Error, ReadHandle, Volume};
use ogc_usbstorage_lifecycle::session::{DiscReadSession, SessionBackend};

#[cfg(target_arch = "powerpc")]
pub type UsbVolume = SessionVolume<ogc_usbstorage_sys::WiiSessionBackend>;

/// A read-only exFAT volume. It borrows the USB drive session and never
/// shuts down a USB slot, including when mounting fails or the value drops.
pub struct SessionVolume<B: SessionBackend> {
    session: DiscReadSession<B>,
    volume: Volume,
}

impl<B: SessionBackend + Send + 'static> SessionVolume<B> {
    pub fn mount(session: DiscReadSession<B>) -> Result<Self, Error> {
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
        Ok(Self { session, volume })
    }

    fn validate_session(&self) -> Result<(), Error> {
        #[repr(align(32))]
        struct Buffer([u8; 4096]);
        let mut buffer = Buffer([0; 4096]);
        let bytes = self.session.geometry().sector_size() as usize;
        self.session
            .read_sectors(0, 1, &mut buffer.0[..bytes])
            .map_err(|_| Error::Io)
    }

    pub fn open(&mut self, path: &str) -> Result<ReadHandle, Error> {
        self.validate_session()?;
        self.volume.open_handle(path)
    }

    pub fn read(&mut self, handle: &mut ReadHandle, output: &mut [u8]) -> Result<usize, Error> {
        self.validate_session()?;
        self.volume.read_handle(handle, output)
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
    }
    #[derive(Clone)]
    struct Fake(Arc<Mutex<State>>);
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
