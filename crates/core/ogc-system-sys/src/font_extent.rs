//! Bounds for in-place expansion of a decoded packed font atlas.
pub(super) fn atlas_offset(
    image: usize,
    full: usize,
    decoded: usize,
    capacity: usize,
) -> Option<usize> {
    // Packed input is bounded by bytes the decoder initialized. The atlas is
    // expanded into separately bounded storage provided by the font API.
    if decoded > capacity {
        return None;
    }
    let packed = full / 2;
    if packed == 0 || image >= decoded || image.checked_add(packed)? > decoded {
        return None;
    }
    let aligned = image.checked_next_multiple_of(32)?;
    (aligned.checked_add(full)? <= capacity).then_some(aligned)
}

#[cfg(test)]
mod tests {
    use super::atlas_offset;

    #[test]
    fn packed_atlas_may_expand_beyond_decoded_bytes_into_owned_capacity() {
        // A 32x32 I4 sheet expands from 256 packed bytes to 512.
        // The encoded image begins at 68, and the expanded sheet starts at 96.
        assert_eq!(atlas_offset(68, 512, 324, 608), Some(96));
    }

    #[test]
    fn source_must_fit_decoded_bytes_even_when_capacity_is_larger() {
        assert_eq!(atlas_offset(68, 512, 323, 608), None);
    }

    #[test]
    fn aligned_destination_must_fit_owned_capacity() {
        assert_eq!(atlas_offset(68, 512, 324, 607), None);
    }

    #[test]
    fn legacy_full_decoded_extent_is_still_valid() {
        assert_eq!(atlas_offset(68, 512, 608, 608), Some(96));
    }
}
