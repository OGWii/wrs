//! GameCube AI rate fields. Reference: ExtremsCorner/libogc2 17ad8523,
//! include/ogc/audio.h and libogc/audio.c, DSP rate and stream trigger.

pub(super) const RATE_96KHZ: u32 = 3;
pub(super) const DMAFR: u32 = 1 << 6;
pub(super) const EXTENDED_DMA_RATE: u32 = 1 << 31;

pub(super) const fn decode(control: u32, timing: u32) -> u32 {
    ((timing >> 31) << 1) | ((control & DMAFR == 0) as u32)
}

pub(super) const fn timing_for_rate(timing: u32, rate: u32) -> u32 {
    let selector = if rate == RATE_96KHZ {
        EXTENDED_DMA_RATE
    } else {
        0
    };
    (timing & !EXTENDED_DMA_RATE) | selector
}

pub(super) const fn timing_with_trigger(timing: u32, trigger: u32) -> u32 {
    (timing & EXTENDED_DMA_RATE) | (trigger & !EXTENDED_DMA_RATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamecube_encodes_and_decodes_three_rates() {
        let trigger = 0x1234_5678;
        let unrelated_control = 0xa5;
        let at96 = timing_for_rate(trigger, RATE_96KHZ);
        assert_eq!(at96, 0x9234_5678);
        assert_eq!(decode(unrelated_control, at96), 3);
        let at48 = timing_for_rate(at96, 1);
        assert_eq!(at48, trigger);
        assert_eq!(decode(unrelated_control, at48), 1);
        let at32 = timing_for_rate(at96, 0);
        assert_eq!(at32, trigger);
        assert_eq!(decode(unrelated_control | DMAFR, at32), 0);
    }

    #[test]
    fn trigger_cannot_enable_or_disable_extended_rate() {
        assert_eq!(timing_with_trigger(0x8000_0000, 200), 0x8000_00c8);
        assert_eq!(timing_with_trigger(0, 0xffff_ffff), 0x7fff_ffff);
        assert_eq!(decode(0, 0), 1);
        assert_eq!(decode(DMAFR, 0), 0);
    }
}
