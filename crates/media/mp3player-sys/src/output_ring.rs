pub(crate) const CAPACITY: usize = 128 * 1024;

pub(crate) fn ready_to_start(used: usize, finishing: bool) -> bool {
    used != 0 && (finishing || used >= CAPACITY / 2)
}

// Each successful callback refill advances by one stage. For direct DMA:
// prepared -> programmed -> playing -> complete. For ASND: prepared ->
// queued second buffer -> promoted to primary -> consumed by the mixer.
pub(crate) fn pending_after_refill(pending: usize, read: usize) -> usize {
    if read == 0 {
        pending.saturating_sub(1)
    } else {
        3
    }
}

pub(crate) fn silence_unfilled(output: &mut [u8], filled: usize) {
    let filled = filled.min(output.len());
    output[filled..].fill(0);
}

#[cfg(test)]
mod tests {
    use super::{CAPACITY, silence_unfilled};

    #[test]
    fn eof_starts_a_short_clip_but_not_an_empty_stream() {
        assert!(!super::ready_to_start(19_200, false));
        assert!(super::ready_to_start(19_200, true));
        assert!(!super::ready_to_start(0, true));
        assert!(super::ready_to_start(CAPACITY / 2, false));
    }

    #[test]
    fn final_partial_block_survives_submission_and_playback() {
        let prepared = super::pending_after_refill(0, 4);
        let submitted = super::pending_after_refill(prepared, 0);
        let playing = super::pending_after_refill(submitted, 0);
        assert_ne!(submitted, 0);
        assert_ne!(playing, 0);
        assert_eq!(super::pending_after_refill(playing, 0), 0);
        assert_eq!(super::pending_after_refill(playing, 4), prepared);
    }

    #[test]
    fn output_ring_holds_more_than_half_a_second_of_audio() {
        const STEREO_16BIT_48KHZ_BYTES_PER_SECOND: usize = 48_000 * 2 * 2;

        assert!(CAPACITY * 1_000 / STEREO_16BIT_48KHZ_BYTES_PER_SECOND >= 600);
        assert_eq!(CAPACITY * 1_000 / STEREO_16BIT_48KHZ_BYTES_PER_SECOND, 682);
    }

    #[test]
    fn dma_buffer_tail_is_silence_after_a_short_ring_read() {
        let mut output = [0xA5; 8];

        silence_unfilled(&mut output, 3);

        assert_eq!(output, [0xA5, 0xA5, 0xA5, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn empty_ring_clears_the_full_dma_buffer() {
        let mut output = [0xA5; 8];

        silence_unfilled(&mut output, 0);

        assert_eq!(output, [0; 8]);
    }
}
