//! Opt-in recovery for the WC24 startup error observed after Wiiload handoff.
pub(crate) const RECOVERABLE_WC24_STARTUP_ERROR: i32 = -33;

pub(crate) fn may_recover(allow: bool, result: i32, closed: bool, aborted: bool) -> bool {
    allow && result == RECOVERABLE_WC24_STARTUP_ERROR && closed && !aborted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_is_limited_to_the_observed_error_and_owned_startup() {
        assert!(may_recover(true, -33, true, false));
        assert!(!may_recover(false, -33, true, false));
        assert!(!may_recover(true, -33, false, false));
        assert!(!may_recover(true, -33, true, true));
        for unrelated in [0, -15, -29, -32, -34, -110] {
            assert!(!may_recover(true, unrelated, true, false));
        }
    }
}
