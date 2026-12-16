#[cfg(test)]
mod tests {
    use super::RecvAddress;

    #[test]
    fn ios_gets_initialized_full_ipv4_storage() {
        assert_eq!(
            RecvAddress::new(2).0,
            [16, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn reply_uses_ios_length_and_validates_ipv4() {
        let mut address = RecvAddress::new(2);
        address.0[..8].copy_from_slice(&[8, 2, 0x10, 0xcb, 192, 168, 2, 1]);
        assert_eq!(
            address.reply(2),
            Some(&[8, 2, 0x10, 0xcb, 192, 168, 2, 1][..])
        );
        address.0[0] = 16;
        assert_eq!(address.reply(2).unwrap().len(), 16);
        for length in [0, 7, 9, 17, 255] {
            address.0[0] = length;
            assert_eq!(address.reply(2), None);
        }
        address.0[0] = 8;
        address.0[1] = 0;
        assert_eq!(address.reply(2), None);
    }
    #[test]
    fn compact_reply_exposes_only_caller_capacity_and_reports_full_abi_length() {
        let mut address = RecvAddress::new(2);
        address
            .0
            .copy_from_slice(&[8, 2, 0x10, 0xcb, 127, 0, 0, 1, 1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(
            address.reply_prefix(2, 16),
            Some((&[8, 2, 0x10, 0xcb, 127, 0, 0, 1][..], 8))
        );
        assert_eq!(
            address.reply_prefix(2, 4),
            Some((&[8, 2, 0x10, 0xcb][..], 8))
        );
        assert_eq!(address.reply_prefix(2, 0), Some((&[][..], 8)));
        assert_eq!(address.reply_prefix(99, 16), None);
    }
}

/// Full IOS IPv4 receive vector; IOS may return the compact address.
pub(super) struct RecvAddress(pub [u8; 16]);

impl RecvAddress {
    pub(super) fn new(family: u8) -> Self {
        let mut address = [0; 16];
        address[0] = address.len() as u8;
        address[1] = family;
        Self(address)
    }

    /// Return the supported prefix and full IOS length before writing to caller storage.
    pub(super) fn reply_prefix(&self, family: u8, capacity: usize) -> Option<(&[u8], usize)> {
        let reply = self.reply(family)?;
        Some((&reply[..capacity.min(reply.len())], reply.len()))
    }

    pub(super) fn reply(&self, family: u8) -> Option<&[u8]> {
        let length = self.0[0] as usize;
        match length {
            8 | 16 if self.0[1] == family => Some(&self.0[..length]),
            _ => None,
        }
    }
}
