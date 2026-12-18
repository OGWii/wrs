//! Native Wiiuse IR dot size state, independent of WPAD event projections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RawIrDotSizes([u8; 4]);

impl RawIrDotSizes {
    pub(crate) const NEW: Self = Self([0; 4]);

    pub(crate) fn observe(&mut self, index: usize, size: Option<u8>) -> u8 {
        if let Some(size) = size {
            self.0[index] = size;
        }
        self.0[index]
    }
}

#[derive(Clone, Copy)]
pub(crate) struct RawIrSnapshot {
    pub(crate) sizes: RawIrDotSizes,
    channel: usize,
    session: u32,
}

pub(crate) struct RawIrHistory<const N: usize> {
    channels: [RawIrDotSizes; N],
    session: u32,
}

impl<const N: usize> RawIrHistory<N> {
    pub(crate) const NEW: Self = Self {
        channels: [RawIrDotSizes::NEW; N],
        session: 0,
    };

    pub(crate) fn start_service(&mut self) {
        self.channels = [RawIrDotSizes::NEW; N];
        self.session = self.session.wrapping_add(1);
    }

    pub(crate) fn snapshot(&self, channel: usize) -> RawIrSnapshot {
        RawIrSnapshot {
            sizes: self.channels[channel],
            channel,
            session: self.session,
        }
    }

    pub(crate) fn commit(&mut self, snapshot: RawIrSnapshot) -> bool {
        if self.session != snapshot.session {
            return false;
        }
        self.channels[snapshot.channel] = snapshot.sizes;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_basic_zeroes_only_its_dot_invisible_keeps_native_size() {
        let mut sizes = RawIrDotSizes::NEW;
        assert_eq!(sizes.observe(0, None), 0);
        assert_eq!(sizes.observe(0, Some(5)), 5);
        assert_eq!(sizes.observe(1, Some(7)), 7);
        assert_eq!(sizes.observe(0, None), 5);
        assert_eq!(sizes.observe(1, Some(0)), 0);
        assert_eq!(sizes.observe(0, None), 5);
        assert_eq!(sizes.observe(1, None), 0);
    }

    #[test]
    fn public_reset_or_link_change_cannot_consume_raw_history_but_restart_does() {
        let mut history = RawIrHistory::<2>::NEW;
        history.start_service();
        let mut held = history.snapshot(1);
        held.sizes.observe(0, Some(12));
        assert!(history.commit(held));
        assert_eq!(history.snapshot(0).sizes, RawIrDotSizes::NEW);
        // Reading the public snapshot or changing physical link ownership
        // does not restart the WPAD service or touch its channel allocations.
        assert_eq!(history.snapshot(1).sizes, held.sizes);
        history.start_service();
        assert!(!history.commit(held));
        assert_eq!(history.snapshot(1).sizes, RawIrDotSizes::NEW);
    }
}
