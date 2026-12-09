//! Validate a FAT32 boot record against its bound USB device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Layout,
    Extent,
}

pub(crate) fn validate(
    fat32: bool,
    bpb_bytes: u32,
    disc_bytes: u32,
    end: u32,
    disc_sectors: u32,
) -> Result<(), Error> {
    // The FAT partition scanner reads 512-byte table sectors.
    if !fat32 || bpb_bytes != disc_bytes || disc_bytes != 512 {
        return Err(Error::Layout);
    }
    if end > disc_sectors {
        return Err(Error::Extent);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_inconsistent_geometry_and_ranges_beyond_the_bound_drive() {
        assert_eq!(validate(true, 512, 512, 123, 123), Ok(()));
        assert_eq!(validate(true, 512, 512, 124, 123), Err(Error::Extent));
        assert_eq!(validate(true, 4096, 4096, 123, 123), Err(Error::Layout));
        assert_eq!(validate(true, 1024, 512, 123, 123), Err(Error::Layout));
        assert_eq!(validate(false, 512, 512, 123, 123), Err(Error::Layout));
    }
}
