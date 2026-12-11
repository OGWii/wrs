//! Read-only FAT32/exFAT arbitration for an exclusively claimed USB slot.

use core::ffi::CStr;
use ogc_exfat::{Error as ExfatError, UsbVolume};
use ogc_fat::FatError;
use ogc_usbstorage_sys::{self as usb, DiscReadSession};

use crate::Format;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperationError {
    Busy,
    InvalidSlot,
    Open(usb::DiscSessionOpenError),
    Exfat(ExfatError),
    Fat(FatError),
    Session(i32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MountError {
    pub operation: OperationError,
    /// Failed cleanup of a session that remains owned and can be closed again.
    pub cleanup: Option<i32>,
}

enum Mounted {
    Fat(&'static CStr),
    Exfat(UsbVolume),
}

/// Keep this owner alive until checked close succeeds. Dropping it does not
/// close USB or unregister FAT, so an unexpected drop cannot close a
/// replacement. There is no global USB shutdown operation in this API.
#[must_use = "retain the USB mount owner and check close before exit"]
pub struct UsbMount {
    session: Option<DiscReadSession>,
    mounted: Option<Mounted>,
    pending: Option<usb::DiscSessionCleanup>,
}

impl Default for UsbMount {
    fn default() -> Self {
        Self::new()
    }
}

impl UsbMount {
    pub const fn new() -> Self {
        Self {
            session: None,
            mounted: None,
            pending: None,
        }
    }

    pub fn open(&mut self, slot: usize) -> Result<Format, MountError> {
        let failed = |operation| MountError {
            operation,
            cleanup: None,
        };
        if self.session.is_some() || self.pending.is_some() {
            return Err(failed(OperationError::Busy));
        }
        let name = match slot {
            0 => c"usb",
            1 => c"usb2",
            _ => return Err(failed(OperationError::InvalidSlot)),
        };
        let session = usb::open_disc_read_session(slot).map_err(|error| {
            if let usb::DiscSessionOpenError::Transport { pending, .. } = error {
                self.pending = pending;
            }
            failed(OperationError::Open(error))
        })?;
        self.session = Some(session);
        let recognized = match UsbVolume::mount(session) {
            Ok(volume) => Ok(Some(Mounted::Exfat(volume))),
            Err(ExfatError::NotFound) => Ok(None),
            Err(error) => Err(OperationError::Exfat(error)),
        };
        let result = crate::usb_route::if_absent(recognized, || {
            ogc_fat::mount_usb_session_read_only(session, name)
                .map(|()| Mounted::Fat(name))
                .map_err(OperationError::Fat)
        });
        match result {
            Ok(mounted) => {
                let format = match mounted {
                    Mounted::Fat(_) => Format::Fat,
                    Mounted::Exfat(_) => Format::Exfat,
                };
                self.mounted = Some(mounted);
                Ok(format)
            }
            Err(operation) => Err(MountError {
                operation,
                cleanup: self.close_session().err(),
            }),
        }
    }

    pub fn format(&self) -> Option<Format> {
        match &self.mounted {
            None => None,
            Some(Mounted::Fat(_)) => Some(Format::Fat),
            Some(Mounted::Exfat(_)) => Some(Format::Exfat),
        }
    }

    pub fn exfat_mut(&mut self) -> Option<&mut UsbVolume> {
        match &mut self.mounted {
            Some(Mounted::Exfat(volume)) => Some(volume),
            _ => None,
        }
    }

    pub fn geometry(&self) -> Option<usb::DiscGeometry> {
        self.session.as_ref().map(DiscReadSession::geometry)
    }

    pub fn close(&mut self) -> Result<(), OperationError> {
        // FAT must unregister before the USB session is retired.
        if let (Some(Mounted::Fat(name)), Some(session)) = (&self.mounted, &self.session) {
            ogc_fat::unmount_usb_session(session, name).map_err(OperationError::Fat)?;
        }
        self.mounted = None;
        self.close_session().map_err(OperationError::Session)?;
        if let Some(pending) = self.pending {
            pending
                .close_if_current()
                .map_err(OperationError::Session)?;
            self.pending = None;
        }
        Ok(())
    }

    fn close_session(&mut self) -> Result<(), i32> {
        if let Some(session) = self.session {
            session.close_if_current()?;
            self.session = None;
        }
        Ok(())
    }
}
