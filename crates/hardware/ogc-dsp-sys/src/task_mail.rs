// DSP task mailbox routing that does not access the scheduler or registers.
pub(super) const YIELD: u32 = 0xDCD1_0002;
pub(super) const END: u32 = 0xDCD1_0003;

pub(super) fn route(mail: u32, cancelled: bool, pending_self_assert: bool) -> (u32, bool) {
    let mail = if cancelled && mail == YIELD {
        END
    } else {
        mail
    };
    // A terminal event cannot schedule the same descriptor again.
    (mail, mail == END && pending_self_assert)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voluntary_end_discards_self_assert() {
        assert_eq!(route(END, false, true), (END, true));
    }

    #[test]
    fn cancelled_yield_discards_self_assert_after_normalization() {
        assert_eq!(route(YIELD, true, true), (END, true));
    }

    #[test]
    fn normal_yield_keeps_self_assert_for_resume() {
        assert_eq!(route(YIELD, false, true), (YIELD, false));
    }

    #[test]
    fn terminal_paths_keep_assertions_for_another_task() {
        assert_eq!(route(END, false, false), (END, false));
        assert_eq!(route(YIELD, true, false), (END, false));
    }
}
