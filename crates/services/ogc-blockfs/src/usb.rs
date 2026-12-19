//! Read-only FAT32/exFAT arbitration for an exclusively claimed USB slot.

use ogc_exfat::{Error as ExfatError, UsbVolume};
use ogc_fat::FatError;
use ogc_usbstorage_sys::{self as usb, DiscReadSession};

use crate::Format;

mod mount_state;

use mount_state::{CloseError, Format as MountFormat, Mounted, close_owned};

impl From<MountFormat> for Format {
    fn from(value: MountFormat) -> Self {
        match value {
            MountFormat::Fat => Self::Fat,
            MountFormat::Exfat => Self::Exfat,
        }
    }
}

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

/// Keep this owner alive until checked close succeeds. Dropping it does not
/// close USB or unregister FAT, so an unexpected drop cannot close a
/// replacement. There is no global USB shutdown operation in this API.
#[must_use = "retain the USB mount owner and check close before exit"]
pub struct UsbMount {
    session: Option<DiscReadSession>,
    mounted: Mounted<UsbVolume>,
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
            mounted: Mounted::new(),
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
            Ok(volume) => Ok(Some(volume)),
            Err(ExfatError::NotFound) => Ok(None),
            Err(error) => Err(OperationError::Exfat(error)),
        };
        let result = self.mounted.open(recognized, name, || {
            ogc_fat::mount_usb_session_read_only(session, name).map_err(OperationError::Fat)
        });
        match result {
            Ok(format) => Ok(format.into()),
            Err(operation) => Err(MountError {
                operation,
                cleanup: self.close_session().err(),
            }),
        }
    }

    pub fn format(&self) -> Option<Format> {
        self.mounted.format().map(Into::into)
    }

    pub fn exfat_mut(&mut self) -> Option<&mut UsbVolume> {
        self.mounted.exfat_mut()
    }

    pub fn geometry(&self) -> Option<usb::DiscGeometry> {
        self.session.as_ref().map(DiscReadSession::geometry)
    }

    pub fn close(&mut self) -> Result<(), OperationError> {
        self.mounted
            .close(
                &mut self.session,
                ogc_fat::unmount_usb_session,
                DiscReadSession::close_if_current,
            )
            .map_err(|error| match error {
                CloseError::Fat(error) => OperationError::Fat(error),
                CloseError::Session(error) => OperationError::Session(error),
            })?;
        close_owned(&mut self.pending, |claim| claim.close_if_current())
            .map_err(OperationError::Session)
    }

    fn close_session(&mut self) -> Result<(), i32> {
        close_owned(&mut self.session, DiscReadSession::close_if_current)
    }
}
