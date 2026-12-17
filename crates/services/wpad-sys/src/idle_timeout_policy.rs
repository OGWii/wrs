//! One inactivity counter per connected Wii Remote.
#[derive(Clone, Copy)]
pub(super) struct IdleAge {
    seconds: u32,
    counting: bool,
}

impl IdleAge {
    pub(super) const DISARMED: Self = Self {
        seconds: 0,
        counting: false,
    };

    pub(super) fn start(&mut self) {
        *self = Self {
            seconds: 0,
            counting: true,
        };
    }

    pub(super) fn activity(&mut self) {
        self.seconds = 0;
    }

    pub(super) fn tick(&mut self, threshold: u32) -> bool {
        if !self.counting || threshold == 0 {
            return false;
        }
        self.seconds = self.seconds.saturating_add(1);
        if self.seconds < threshold {
            return false;
        }
        // The worker owns the pending disconnect and any queue-full retry.
        // Do not queue another request before this connection retires.
        *self = Self::DISARMED;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::IdleAge;

    #[test]
    fn one_clock_counts_separate_ages_and_posts_only_once() {
        let (mut first, mut second) = (IdleAge::DISARMED, IdleAge::DISARMED);
        assert!(!first.tick(0));
        first.start();
        for _ in 0..299 {
            assert!(!first.tick(300));
        }
        second.start();
        assert!(first.tick(300));
        assert!(!first.tick(0));
        assert!(!second.tick(300));
        assert!(second.tick(2));
        second.activity();
        assert!(!second.tick(0));
    }

    #[test]
    fn threshold_update_preserves_age_and_activity_starts_it_over() {
        let mut age = IdleAge::DISARMED;
        age.start();
        assert!(!age.tick(300));
        assert!(!age.tick(300));
        assert!(age.tick(3));
        age.start();
        assert!(!age.tick(2));
        age.activity();
        assert!(!age.tick(2));
        assert!(age.tick(2));
        age.start();
        assert!(!age.tick(0));
        assert!(!age.tick(2));
        assert!(age.tick(2));
    }
}
