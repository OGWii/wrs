use core::sync::atomic::{AtomicBool, Ordering};

/// As with C's fbSet, VIDEO_Init discards pending register writes but
/// retains whether an address was ever supplied, even an explicit null.
/// Call with VI interrupts excluded.
pub(super) struct FramebufferWrites {
    assigned: AtomicBool,
    pending: AtomicBool,
}

impl FramebufferWrites {
    pub(super) const fn new() -> Self {
        Self {
            assigned: AtomicBool::new(false),
            pending: AtomicBool::new(false),
        }
    }

    pub(super) fn stage(&self) {
        self.assigned.store(true, Ordering::Relaxed);
        self.pending.store(true, Ordering::Relaxed);
    }

    pub(super) fn discard_pending(&self) {
        self.pending.store(false, Ordering::Relaxed);
    }

    pub(super) fn take_for_flush(&self, mode_dirty: bool) -> bool {
        // Decide before retrace: a later setter belongs to the next flush.
        self.pending.swap(false, Ordering::Relaxed)
            || (mode_dirty && self.assigned.load(Ordering::Relaxed))
    }
}

pub(super) fn framebuffer_to_latch(flushed: bool, next: usize, current: usize) -> Option<usize> {
    (flushed && next != current).then_some(next)
}

pub(super) fn framebuffer_to_publish(
    flushed: bool,
    configured: usize,
    current_next: usize,
) -> Option<usize> {
    (flushed && configured != current_next).then_some(configured)
}

pub(super) const fn can_apply_flushed_mode_change(
    mode_change: bool,
    current_field_even_odd: bool,
) -> bool {
    !mode_change || current_field_even_odd
}

pub(super) const fn next_field_after_current(
    current_field_even_odd: bool,
    adjusted_y_origin: u16,
) -> u32 {
    (current_field_even_odd as u32) ^ 1 ^ ((adjusted_y_origin & 1 != 0) as u32)
}

pub(super) const fn adjusted_display_y_origin(vi_tv_mode: u32, y_origin: u16) -> u16 {
    if vi_tv_mode & 3 == 1 {
        y_origin.wrapping_mul(2)
    } else {
        y_origin
    }
}

pub(super) const fn line_from_half_line(half_line: u32, half_lines_per_field: u32) -> u32 {
    let field_line = if half_line >= half_lines_per_field {
        half_line - half_lines_per_field
    } else {
        half_line
    };
    field_line >> 1
}

pub(super) const fn television_standard(vi_tv_mode: u32) -> u32 {
    match (vi_tv_mode >> 2) & 0x07 {
        0 | 3 => 0,
        2 => 2,
        5 => 5,
        _ => 1,
    }
}

pub(super) fn right_framebuffer_to_latch(
    flushed: bool,
    scan_mode: u32,
    next: usize,
    current: usize,
) -> Option<usize> {
    (flushed && scan_mode == 3 && next != current).then_some(next)
}

pub(super) fn ordered_fields<T>(odd_origin: bool, top: T, bottom: T) -> [T; 2] {
    if odd_origin {
        [bottom, top]
    } else {
        [top, bottom]
    }
}

/// YCbCr XFB rows contain whole 32-byte groups of 16 pixels.
pub const fn xfb_stride_bytes(width: u16) -> u32 {
    (width as u32).div_ceil(16) * 32
}

pub(super) fn encode_field_registers(
    left: u32,
    right: u32,
    width: u16,
    mode: u32,
    y_origin: u16,
    double_field: bool,
) -> [(u16, u16); 4] {
    let stride = xfb_stride_bytes(width);
    let odd = adjusted_display_y_origin(mode, y_origin) & 1 != 0;
    let fields = |top: u32| {
        ordered_fields(
            odd,
            top,
            if double_field {
                top.wrapping_add(stride)
            } else {
                top
            },
        )
    };
    let [top, bottom] = fields(left);
    let [right_top, right_bottom] = if mode & 3 == 3 { fields(right) } else { [0; 2] };
    let addresses = [top, bottom, right_top, right_bottom];
    let shifted = addresses.iter().any(|address| *address >= 0x0100_0000);
    let mut words = addresses.map(|address| {
        let address = if shifted { address >> 5 } else { address };
        (((address >> 16) & 0xff) as u16, address as u16)
    });
    // Only the left-top register selects address units, for both eyes/fields.
    words[0].0 |= u16::from(shifted) << 12;
    words
}

#[cfg(test)]
mod register_tests {
    use super::{FramebufferWrites, encode_field_registers, ordered_fields};

    #[test]
    fn mode_changes_reencode_only_assigned_framebuffers() {
        let writes = FramebufferWrites::new();
        let first_mode = writes.take_for_flush(true);
        writes.stage();
        assert!(!first_mode);
        assert!(writes.take_for_flush(false));
        assert!(!writes.take_for_flush(false));
        assert!(writes.take_for_flush(true));

        writes.stage();
        writes.discard_pending();
        assert!(!writes.take_for_flush(false));
        assert!(writes.take_for_flush(true));
    }

    #[test]
    fn mono_threshold_crossing_and_mixed_bank_stereo_share_one_flag() {
        assert_eq!(
            encode_field_registers(0x00ff_ffe0, 0, 640, 0, 0, true),
            [(0x1007, 0xffff), (8, 0x27), (0, 0), (0, 0)]
        );
        assert_eq!(
            encode_field_registers(0x2000, 0x1000_0000, 640, 3, 0, true),
            [(0x1000, 0x100), (0, 0x128), (0x80, 0), (0x80, 0x28)]
        );
    }
    #[test]
    fn odd_display_origin_swaps_address_and_unequal_porch_pairs() {
        assert_eq!(
            encode_field_registers(0x2000, 0, 640, 0, 1, true)[..2],
            [(0, 0x2500), (0, 0x2000)]
        );
        assert_eq!(
            encode_field_registers(0x2000, 0, 640, 1, 1, true)[..2],
            [(0, 0x2000), (0, 0x2500)]
        );
        assert_eq!(
            ordered_fields(true, (22, 12), (24, 10)),
            [(24, 10), (22, 12)]
        );
    }
}
