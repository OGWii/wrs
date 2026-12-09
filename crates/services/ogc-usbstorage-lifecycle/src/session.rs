//! A borrowed USB disc identity and its verified geometry.
use crate::{drives::MediaIdentity, geometry::DiscGeometry};

/// Operations performed on the transport selected by a session.
pub trait SessionBackend: Clone {
    type Error;
    fn read(
        &self,
        session: &DiscReadSession<Self>,
        first: u32,
        count: u16,
        destination: &mut [u8],
    ) -> Result<(), Self::Error>;
    fn close(&self, session: &DiscReadSession<Self>) -> Result<(), Self::Error>;
}

/// A borrowed medium. Dropping this value never closes its device.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiscReadSession<B> {
    slot: usize,
    identity: MediaIdentity,
    geometry: DiscGeometry,
    backend: B,
}

impl<B: SessionBackend> DiscReadSession<B> {
    pub const fn new(
        slot: usize,
        identity: MediaIdentity,
        geometry: DiscGeometry,
        backend: B,
    ) -> Self {
        Self {
            slot,
            identity,
            geometry,
            backend,
        }
    }
    pub const fn geometry(&self) -> DiscGeometry {
        self.geometry
    }
    pub const fn slot(&self) -> usize {
        self.slot
    }
    pub const fn lun(&self) -> u8 {
        self.identity.lun
    }
    pub const fn identity(&self) -> MediaIdentity {
        self.identity
    }
    pub fn read_sectors(
        &self,
        first: u32,
        count: u16,
        destination: &mut [u8],
    ) -> Result<(), B::Error> {
        self.backend.read(self, first, count, destination)
    }
    pub fn close_if_current(&self) -> Result<(), B::Error> {
        self.backend.close(self)
    }
}
