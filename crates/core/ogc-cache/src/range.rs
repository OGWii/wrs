use core::ffi::c_void;

pub(crate) const CACHE_LINE_SIZE: usize = 32;

/// Count intersecting lines without rounding the exclusive end past usize::MAX.
/// Empty and wrapping ranges issue no cache operations.
#[inline(always)]
pub(crate) fn line_count(start: *const c_void, len: u32) -> usize {
    let start = start as usize;
    let Some(last) = (len as usize)
        .checked_sub(1)
        .and_then(|offset| start.checked_add(offset))
    else {
        return 0;
    };
    last / CACHE_LINE_SIZE - start / CACHE_LINE_SIZE + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_intersecting_lines() {
        for offset in 0..32usize {
            for length in 0..=1024u32 {
                let start = 0x1000 + offset;
                let expected = (0..33)
                    .filter(|i| {
                        let base = 0x1000 + i * 32;
                        length != 0 && base <= start + length as usize - 1 && base + 32 > start
                    })
                    .count();
                assert_eq!(
                    line_count(start as _, length),
                    expected,
                    "{offset} {length}"
                );
            }
        }
    }

    #[test]
    fn last_address_and_wrapping_ranges() {
        assert_eq!(line_count(usize::MAX as _, 1), 1);
        assert_eq!(line_count((usize::MAX - 31) as _, 32), 1);
        assert_eq!(line_count(usize::MAX as _, 2), 0);
        assert_eq!(line_count((usize::MAX - 31) as _, 33), 0);
    }
}
