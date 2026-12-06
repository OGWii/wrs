pub(super) const CONF_FILE_SIZE: usize = 0x4000;
pub(super) const CONF_TXT_FILE_SIZE: usize = 0x100;

#[repr(C, align(32))]
pub(super) struct ConfState {
    pub(super) buffer: [u8; CONF_FILE_SIZE],
    pub(super) txt_buffer: [u8; CONF_TXT_FILE_SIZE + 1],
    pub(super) inited: bool,
    pub(super) buffer_dirty: bool,
}

impl ConfState {
    pub(super) const fn new() -> Self {
        Self {
            inited: false,
            buffer: [0; CONF_FILE_SIZE],
            txt_buffer: [0; CONF_TXT_FILE_SIZE + 1],
            buffer_dirty: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ios_read_buffers_are_cache_line_aligned() {
        assert!(core::mem::align_of::<ConfState>() >= 32);
        assert_eq!(core::mem::offset_of!(ConfState, buffer) % 32, 0);
        assert_eq!(core::mem::offset_of!(ConfState, txt_buffer) % 32, 0);
    }
}
