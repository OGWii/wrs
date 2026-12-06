//! Decoding of USB HID boot-keyboard reports without retaining text.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KeyboardUsages([u32; 8]);

impl KeyboardUsages {
    #[cfg(target_arch = "powerpc")]
    pub(crate) const EMPTY: Self = Self([0; 8]);

    pub fn contains(self, usage: u8) -> bool {
        self.0[usize::from(usage) / 32] & (1 << (usage % 32)) != 0
    }

    /// Accept only complete boot reports. Rollover/error usages do not
    /// establish which keys were released; the caller keeps the previous state.
    pub fn from_boot_report(report: &[u8]) -> Option<Self> {
        let keys = report.get(2..8).filter(|_| report.len() == 8)?;
        let mut result = Self::default();
        for &usage in keys {
            match usage {
                0 => (),
                1..=3 => return None,
                _ => result.0[usize::from(usage) / 32] |= 1 << (usage % 32),
            }
        }
        Some(result)
    }

    pub fn or(self, other: Self) -> Self {
        Self(core::array::from_fn(|i| self.0[i] | other.0[i]))
    }

    pub fn without(self, other: Self) -> Self {
        Self(core::array::from_fn(|i| self.0[i] & !other.0[i]))
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KeyboardSnapshot {
    pub held: KeyboardUsages,
    pub pressed: KeyboardUsages,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_duplicates_and_modifiers_are_bounded_and_rollover_has_no_new_state() {
        let keys = KeyboardUsages::from_boot_report(&[0xff, 0, 4, 4, 0x4f, 0xff, 0, 0]).unwrap();
        assert!(keys.contains(4));
        assert!(keys.contains(0x4f));
        assert!(keys.contains(0xff));
        assert!(!keys.contains(0xe0));
        assert!(!keys.contains(0));
        assert!(KeyboardUsages::from_boot_report(&[0, 0, 4, 1, 0, 0, 0, 0]).is_none());
        assert!(KeyboardUsages::from_boot_report(&[0; 7]).is_none());
        assert!(KeyboardUsages::from_boot_report(&[0; 9]).is_none());
    }
}
