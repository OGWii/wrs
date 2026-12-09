//! Geometry obtained from a complete SCSI READ CAPACITY (10) reply.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiscGeometry {
    sector_size: u32,
    sector_count: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapacityError {
    ScsiStatus,
    Residue,
    UnsupportedGeometry,
}

impl DiscGeometry {
    /// Accept only a complete, successful reply. The first word is the
    /// last LBA, not a count. A last LBA of 0xffffffff requires READ CAPACITY (16).
    pub fn from_capacity10(
        response: [u8; 8],
        status: u8,
        residue: u32,
    ) -> Result<Self, CapacityError> {
        if status != 0 {
            return Err(CapacityError::ScsiStatus);
        }
        if residue != 0 {
            return Err(CapacityError::Residue);
        }
        let [a, b, c, d, e, f, g, h] = response;
        let sector_count = u32::from_be_bytes([a, b, c, d])
            .checked_add(1)
            .ok_or(CapacityError::UnsupportedGeometry)?;
        let sector_size = u32::from_be_bytes([e, f, g, h]);
        if !(512..=4096).contains(&sector_size) || !sector_size.is_power_of_two() {
            return Err(CapacityError::UnsupportedGeometry);
        }
        Ok(Self {
            sector_size,
            sector_count,
        })
    }

    pub const fn sector_size(self) -> u32 {
        self.sector_size
    }

    pub const fn sector_count(self) -> u32 {
        self.sector_count
    }

    pub fn transfer_bytes(self, first: u32, count: u16) -> Option<usize> {
        if count == 0 || first.checked_add(u32::from(count))? > self.sector_count {
            return None;
        }
        (self.sector_size as usize).checked_mul(usize::from(count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(last: u32, size: u32) -> [u8; 8] {
        let [a, b, c, d] = last.to_be_bytes();
        let [e, f, g, h] = size.to_be_bytes();
        [a, b, c, d, e, f, g, h]
    }

    #[test]
    fn checks_byte_order_and_last_lba_conversion() {
        let geometry =
            DiscGeometry::from_capacity10([0, 0, 0x12, 0x34, 0, 0, 0x10, 0], 0, 0).unwrap();
        assert_eq!(geometry.sector_size(), 4096);
        assert_eq!(geometry.sector_count(), 0x1235);
        assert_eq!(geometry.transfer_bytes(0x1234, 1), Some(4096));
        assert_eq!(geometry.transfer_bytes(0x1234, 2), None);
        assert_eq!(geometry.transfer_bytes(0, 0), None);
        assert_eq!(geometry.transfer_bytes(u32::MAX, 1), None);
    }

    #[test]
    fn rejects_incomplete_or_unsupported_capacity() {
        assert_eq!(
            DiscGeometry::from_capacity10(reply(123, 512), 1, 0),
            Err(CapacityError::ScsiStatus)
        );
        assert_eq!(
            DiscGeometry::from_capacity10(reply(123, 512), 0, 4),
            Err(CapacityError::Residue)
        );
        for (last, size) in [(u32::MAX, 512), (1, 0), (1, 768), (1, 8192)] {
            assert_eq!(
                DiscGeometry::from_capacity10(reply(last, size), 0, 0),
                Err(CapacityError::UnsupportedGeometry)
            );
        }
        let one = DiscGeometry::from_capacity10(reply(0, 512), 0, 0).unwrap();
        assert_eq!(one.sector_count(), 1);
    }
}
