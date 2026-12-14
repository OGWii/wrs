//! Run the ordered case on the host and compile it for the pinned Wii target.
//! Host tests import the actual Wii byte provider, not the host RNG.
#![cfg_attr(target_arch = "powerpc", feature(restricted_std))]
#![cfg_attr(system_rng, feature(random))]

#[cfg(test)]
#[path = "../../rust-std/overlay/std/src/sys/random/wii.rs"]
mod wii;

#[cfg(test)]
#[test]
fn empty_fill_preserves_neighbors() {
    let mut bytes = [1, 2];
    wii::fill_bytes(&mut bytes[1..1]);
    assert_eq!(bytes, [1, 2]);
}

#[cfg(test)]
#[test]
fn rejection_leaves_output_untouched() {
    // Unwind on the host only. On Wii the same panic terminates the app.
    for len in [1, 15, 16, 17, 64] {
        let mut bytes = [0xa5; 66];
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            wii::fill_bytes(&mut bytes[1..=len]);
        }));
        let err = result.expect_err("nonempty fill succeeded");
        let msg = err
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| err.downcast_ref::<String>().map(String::as_str));
        assert_eq!(
            msg,
            Some("Wii random data is unsupported: no verified entropy service")
        );
        assert_eq!(bytes, [0xa5; 66]);
    }
}

#[cfg(any(test, ordered))]
#[cfg_attr(test, test)]
pub fn ordered_case() {
    use std::collections::{BTreeMap, BTreeSet};

    let mut counts = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for id in [7, 2, 7, 5] {
        *counts.entry(id).or_insert(0) += 1;
        seen.insert(id);
    }
    assert_eq!(counts.remove(&7), Some(2));
    assert!(seen.remove(&7));
    assert_eq!(counts.get(&7), None);
    assert!(!seen.contains(&7));
    assert!(counts.into_iter().eq([(2, 1), (5, 1)]));
    assert!(seen.into_iter().eq([2, 5]));
}

#[cfg(map)]
pub fn map_case() -> std::collections::HashMap<u32, u32> {
    std::collections::HashMap::new()
}

#[cfg(set)]
pub fn set_case() -> std::collections::HashSet<u32> {
    std::collections::HashSet::new()
}

#[cfg(system_rng)]
pub fn system_rng_case(out: &mut [u8]) {
    std::random::Rng::fill_bytes(&mut std::random::SystemRng, out);
}
