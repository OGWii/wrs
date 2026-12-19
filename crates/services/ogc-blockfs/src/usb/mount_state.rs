//! Inline ownership for one USB filesystem and its claimed transport.

use core::ffi::CStr;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Format {
    Fat,
    Exfat,
}

#[derive(Debug)]
pub(super) struct Mounted<V> {
    fat_name: Option<&'static CStr>,
    exfat: Option<V>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum CloseError<F, S> {
    Fat(F),
    Session(S),
}

impl<V> Mounted<V> {
    pub(super) const fn new() -> Self {
        Self {
            fat_name: None,
            exfat: None,
        }
    }

    pub(super) fn open<E>(
        &mut self,
        recognized: Result<Option<V>, E>,
        fat_name: &'static CStr,
        mount_fat: impl FnOnce() -> Result<(), E>,
    ) -> Result<Format, E> {
        let (mounted, format) = crate::usb_route::if_absent(
            recognized.map(|volume| {
                volume.map(|volume| {
                    (
                        Self {
                            fat_name: None,
                            exfat: Some(volume),
                        },
                        Format::Exfat,
                    )
                })
            }),
            || {
                mount_fat()?;
                Ok((
                    Self {
                        fat_name: Some(fat_name),
                        exfat: None,
                    },
                    Format::Fat,
                ))
            },
        )?;
        *self = mounted;
        Ok(format)
    }

    pub(super) fn format(&self) -> Option<Format> {
        if self.fat_name.is_some() {
            Some(Format::Fat)
        } else {
            self.exfat.as_ref().map(|_| Format::Exfat)
        }
    }

    pub(super) fn exfat_mut(&mut self) -> Option<&mut V> {
        self.exfat.as_mut()
    }

    pub(super) fn close<T, F, S>(
        &mut self,
        session: &mut Option<T>,
        unregister_fat: impl FnOnce(&T, &CStr) -> Result<(), F>,
        retire_session: impl FnOnce(&T) -> Result<(), S>,
    ) -> Result<(), CloseError<F, S>> {
        // Keep the mount and its claim if FAT cannot unregister.
        if let (Some(name), Some(session)) = (self.fat_name, session.as_ref()) {
            unregister_fat(session, name).map_err(CloseError::Fat)?;
        }
        // If retirement fails, the filesystem is already unmounted, but
        // the claim still belongs to this owner. A retry only retires it.
        *self = Self::new();
        close_owned(session, retire_session).map_err(CloseError::Session)
    }
}

/// Forget an owned claim only after a checked retirement succeeds.
pub(super) fn close_owned<T, E>(
    owned: &mut Option<T>,
    close: impl FnOnce(&T) -> Result<(), E>,
) -> Result<(), E> {
    if let Some(claim) = owned.as_ref() {
        close(claim)?;
        *owned = None;
    }
    Ok(())
}
