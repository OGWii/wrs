#![no_std]
#![no_main]

#[cfg(any(
    all(
        feature = "half-rate",
        any(
            feature = "clip",
            feature = "order-a",
            feature = "order-b",
            feature = "gains"
        )
    ),
    all(
        feature = "clip",
        any(feature = "order-a", feature = "order-b", feature = "gains")
    ),
    all(feature = "order-a", any(feature = "order-b", feature = "gains")),
    all(feature = "order-b", feature = "gains"),
    all(
        feature = "loop",
        any(
            feature = "half-rate",
            feature = "clip",
            feature = "order-a",
            feature = "order-b",
            feature = "gains"
        )
    ),
    all(
        feature = "loop-exit",
        any(
            feature = "half-rate",
            feature = "clip",
            feature = "order-a",
            feature = "order-b",
            feature = "gains",
            feature = "loop"
        )
    ),
    all(
        feature = "adpcm",
        any(
            feature = "half-rate",
            feature = "clip",
            feature = "order-a",
            feature = "order-b",
            feature = "gains",
            feature = "loop",
            feature = "loop-exit"
        )
    ),
    all(
        feature = "adpcm-end",
        any(
            feature = "half-rate",
            feature = "clip",
            feature = "order-a",
            feature = "order-b",
            feature = "gains",
            feature = "loop",
            feature = "loop-exit",
            feature = "adpcm"
        )
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "adpcm-restart",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "adpcm-loop",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "adpcm-loop-exit",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart",
        feature = "adpcm-loop"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "adpcm-half-rate",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart",
        feature = "adpcm-loop",
        feature = "adpcm-loop-exit"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "adpcm-half-rate-end",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart",
        feature = "adpcm-loop",
        feature = "adpcm-loop-exit",
        feature = "adpcm-half-rate"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "pcm-32k",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart",
        feature = "adpcm-loop",
        feature = "adpcm-loop-exit",
        feature = "adpcm-half-rate",
        feature = "adpcm-half-rate-end"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "pcm-96k",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart",
        feature = "adpcm-loop",
        feature = "adpcm-loop-exit",
        feature = "adpcm-half-rate",
        feature = "adpcm-half-rate-end",
        feature = "pcm-32k"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "pcm-stereo",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart",
        feature = "adpcm-loop",
        feature = "adpcm-loop-exit",
        feature = "adpcm-half-rate",
        feature = "adpcm-half-rate-end",
        feature = "pcm-32k",
        feature = "pcm-96k"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "pcm-mono8",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart",
        feature = "adpcm-loop",
        feature = "adpcm-loop-exit",
        feature = "adpcm-half-rate",
        feature = "adpcm-half-rate-end",
        feature = "pcm-32k",
        feature = "pcm-96k",
        feature = "pcm-stereo"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "pcm-stereo8",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart",
        feature = "adpcm-loop",
        feature = "adpcm-loop-exit",
        feature = "adpcm-half-rate",
        feature = "adpcm-half-rate-end",
        feature = "pcm-32k",
        feature = "pcm-96k",
        feature = "pcm-stereo",
        feature = "pcm-mono8"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "pcm-delay",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart",
        feature = "adpcm-loop",
        feature = "adpcm-loop-exit",
        feature = "adpcm-half-rate",
        feature = "adpcm-half-rate-end",
        feature = "pcm-32k",
        feature = "pcm-96k",
        feature = "pcm-stereo",
        feature = "pcm-mono8",
        feature = "pcm-stereo8"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "pcm-delay-long",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart",
        feature = "adpcm-loop",
        feature = "adpcm-loop-exit",
        feature = "adpcm-half-rate",
        feature = "adpcm-half-rate-end",
        feature = "pcm-32k",
        feature = "pcm-96k",
        feature = "pcm-stereo",
        feature = "pcm-mono8",
        feature = "pcm-stereo8",
        feature = "pcm-delay"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "pcm-pause",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart",
        feature = "adpcm-loop",
        feature = "adpcm-loop-exit",
        feature = "adpcm-half-rate",
        feature = "adpcm-half-rate-end",
        feature = "pcm-32k",
        feature = "pcm-96k",
        feature = "pcm-stereo",
        feature = "pcm-mono8",
        feature = "pcm-stereo8",
        feature = "pcm-delay",
        feature = "pcm-delay-long"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "pcm-live-gain",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream",
        feature = "adpcm-starve",
        feature = "adpcm-restart",
        feature = "adpcm-loop",
        feature = "adpcm-loop-exit",
        feature = "adpcm-half-rate",
        feature = "adpcm-half-rate-end",
        feature = "pcm-32k",
        feature = "pcm-96k",
        feature = "pcm-stereo",
        feature = "pcm-mono8",
        feature = "pcm-stereo8",
        feature = "pcm-delay",
        feature = "pcm-delay-long",
        feature = "pcm-pause"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "adpcm-starve",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end",
        feature = "adpcm-stream"
    )
))]
compile_error!("select at most one PCM fixture feature");
#[cfg(all(
    feature = "adpcm-stream",
    any(
        feature = "half-rate",
        feature = "clip",
        feature = "order-a",
        feature = "order-b",
        feature = "gains",
        feature = "loop",
        feature = "loop-exit",
        feature = "adpcm",
        feature = "adpcm-end"
    )
))]
compile_error!("select at most one PCM fixture feature");

#[cfg(any(feature = "adpcm-stream", feature = "adpcm-starve"))]
use ansnd::dsp::{Chunk, Stream};

use ansnd::dsp::runtime::{self, Fault};
use ansnd::dsp::{Adpcm, History, Location, ParameterBlock};
use ansnd::{Config, Error, Format, Output, Samples, Voices};
use core::cell::UnsafeCell;
use core::hint::spin_loop;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
extern crate ogc_sys;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

const FRAMES: usize = 1536;
const ADPCM_HALF_RATE_END: bool = cfg!(feature = "adpcm-half-rate-end");
const ADPCM_END: bool = cfg!(feature = "adpcm-end") || ADPCM_HALF_RATE_END;
const STARVE: bool = cfg!(feature = "adpcm-starve");
const ADPCM_STREAM: bool = cfg!(feature = "adpcm-stream") || STARVE;
const RESTART: bool = cfg!(feature = "adpcm-restart");
const ADPCM_LOOP_EXIT: bool = cfg!(feature = "adpcm-loop-exit");
const ADPCM_LOOP: bool = cfg!(feature = "adpcm-loop") || ADPCM_LOOP_EXIT;
const ADPCM_HALF_RATE: bool = cfg!(feature = "adpcm-half-rate") || ADPCM_HALF_RATE_END;
const ADPCM: bool = ADPCM_HALF_RATE
    || ADPCM_LOOP
    || RESTART
    || cfg!(feature = "adpcm")
    || ADPCM_END
    || ADPCM_STREAM;
const ADPCM_BLOCKS: usize = if ADPCM_HALF_RATE_END {
    18
} else if ADPCM_LOOP {
    8
} else if RESTART || ADPCM_END || ADPCM_STREAM {
    36
} else {
    96
};
// Include the alignment padding in the initialized DMA payload.
const ADPCM_STORED_BLOCKS: usize = (ADPCM_BLOCKS + 4).next_multiple_of(4);
const ADPCM_INITIAL_SCALE: u16 = 0x04;
const BANK_SIZE: usize = 960;
const LOOP_EXIT: bool = cfg!(feature = "loop-exit");
const CAPTURED_BANKS: usize = if PCM_PAUSE {
    6
} else if PCM_LIVE_GAIN {
    5
} else if RESTART {
    10
} else if LOOP_EXIT || ADPCM_LOOP_EXIT || STARVE {
    5
} else if ADPCM_END || PCM_DELAY_LONG {
    4
} else {
    3
};
const META_WORDS: usize = if PCM_PAUSE {
    16
} else if PCM_LIVE_GAIN {
    13
} else if RESTART {
    22
} else if STARVE {
    17
} else if LOOP_EXIT || ADPCM_LOOP_EXIT {
    14
} else if ADPCM_END {
    12
} else if PCM_DELAY_LONG {
    11
} else if ADPCM_STREAM || ADPCM_LOOP || PCM_DELAY {
    10
} else {
    9
};
#[cfg(not(any(feature = "adpcm-stream", feature = "adpcm-starve")))]
const LOGICAL_FRAMES: u32 = if ADPCM {
    (ADPCM_BLOCKS * 14) as u32
} else if LOOP_EXIT {
    458
} else {
    FRAMES as u32
};
const CLIP: bool = cfg!(feature = "clip");
const ORDER_A: bool = cfg!(feature = "order-a");
const ORDER_B: bool = cfg!(feature = "order-b");
const ORDER: bool = ORDER_A || ORDER_B;
const GAINS: bool = cfg!(feature = "gains");
const LOOP: bool = cfg!(feature = "loop");
#[cfg(not(any(feature = "adpcm-stream", feature = "adpcm-starve")))]
const LOOP_START_FRAME: u32 = 17;
#[cfg(not(any(feature = "adpcm-stream", feature = "adpcm-starve")))]
const LOOP_REGION: (u32, u32) = (53, 226);
const PCM_32K: bool = cfg!(feature = "pcm-32k");
const PCM_96K: bool = cfg!(feature = "pcm-96k");
const PCM_STEREO: bool = cfg!(feature = "pcm-stereo");
const PCM_MONO8: bool = cfg!(feature = "pcm-mono8");
const PCM_STEREO8: bool = cfg!(feature = "pcm-stereo8");
const PCM_DELAY_LONG: bool = cfg!(feature = "pcm-delay-long");
const PCM_DELAY: bool = cfg!(feature = "pcm-delay") || PCM_DELAY_LONG;
#[cfg(not(any(feature = "adpcm-stream", feature = "adpcm-starve")))]
const DELAY_US: u32 = if PCM_DELAY_LONG { 12_500 } else { 2500 };
const PCM_PAUSE: bool = cfg!(feature = "pcm-pause");
const PCM_LIVE_GAIN: bool = cfg!(feature = "pcm-live-gain");
const PROFILE: u32 = if PCM_LIVE_GAIN {
    24
} else if PCM_PAUSE {
    23
} else if PCM_DELAY_LONG {
    22
} else if PCM_DELAY {
    21
} else if PCM_STEREO8 {
    20
} else if PCM_MONO8 {
    19
} else if PCM_STEREO {
    18
} else if PCM_96K {
    17
} else if PCM_32K {
    16
} else if ADPCM_HALF_RATE_END {
    15
} else if ADPCM_HALF_RATE {
    14
} else if ADPCM_LOOP_EXIT {
    13
} else if ADPCM_LOOP {
    12
} else if RESTART {
    11
} else if STARVE {
    10
} else if ADPCM_STREAM {
    9
} else if ADPCM_END {
    8
} else if ADPCM {
    7
} else if LOOP_EXIT {
    6
} else if LOOP {
    5
} else if GAINS {
    4
} else if ORDER_A {
    2
} else if ORDER_B {
    3
} else if CLIP {
    1
} else {
    0
};
#[cfg(not(any(feature = "adpcm-stream", feature = "adpcm-starve")))]
const VOICE_COUNT: usize = if ORDER {
    3
} else if CLIP || GAINS || PCM_DELAY || PCM_PAUSE || PCM_LIVE_GAIN {
    2
} else {
    1
};
#[cfg(not(any(feature = "adpcm-stream", feature = "adpcm-starve")))]
const NEGATIVE_SLOT: usize = if ORDER_A {
    2
} else if ORDER_B {
    1
} else {
    usize::MAX
};
const INPUT_COUNT: usize = if ORDER || GAINS || PCM_DELAY || PCM_PAUSE || PCM_LIVE_GAIN {
    2
} else {
    1
};
const INPUT_BYTES: usize = if ADPCM {
    ADPCM_STORED_BLOCKS * 8
        + if ADPCM_STREAM {
            352
        } else if RESTART {
            224
        } else {
            0
        }
} else if PCM_MONO8 {
    FRAMES
} else if PCM_STEREO {
    FRAMES * 4
} else {
    FRAMES * 2
};
const CLIP_PLATEAUS: [i16; 6] = [30_000, -30_000, 4096, -4096, 24_000, -24_000];
const GAINS_OTHER_PLATEAUS: [i16; 6] = [28_000, -28_000, -2048, 2048, 15_000, -15_000];
const INPUT_RATE: u32 = if PCM_96K {
    96_000
} else if PCM_32K {
    32_000
} else if cfg!(feature = "half-rate") || ADPCM_HALF_RATE {
    24_000
} else {
    48_000
};
const MARKER: u32 = 0x5043_4d42;
const OUTPUT: Output = if cfg!(gamecube) {
    Output::GameCube48
} else {
    Output::Wii48
};
const TIME_LIMIT: u64 = if cfg!(gamecube) {
    2 * 40_500_000
} else {
    2 * 60_750_000
};

#[repr(align(32))]
struct AlignedInput([u8; INPUT_BYTES]);

const fn make_input(variant: usize) -> AlignedInput {
    let mut input = [0; INPUT_BYTES];
    if ADPCM {
        let mut block = 0;
        while block < ADPCM_STORED_BLOCKS {
            let base = block * 8;
            if ADPCM_HALF_RATE {
                // Eight 14-sample blocks per plateau; both nibbles carry the same code.
                let payload = if ADPCM_HALF_RATE_END && block >= ADPCM_BLOCKS {
                    0x77
                } else {
                    [0x66, 0xbb, 0x33, 0xee, 0x77, 0x88][(block / 8) % 6]
                };
                input[base] = 0x08;
                let mut byte = 1;
                while byte < 8 {
                    input[base + byte] = payload;
                    byte += 1;
                }
                block += 1;
                continue;
            }
            if ADPCM_LOOP {
                if block < 6 {
                    input[base] = 0x14;
                    if block == 1 {
                        input[base + 1] = 0x10; // First sample, high nibble.
                    } else if block == 5 {
                        input[base + 7] = 0xe0; // Sample 12, high nibble.
                    }
                } else if ADPCM_LOOP_EXIT && block < ADPCM_BLOCKS {
                    input[base] = 0x15;
                    input[base + 1] = if block == 6 { 0x2d } else { 0xf2 };
                } else {
                    // Poison the unused logical tail and the initialized guard.
                    input[base] = 0x0b;
                    let mut byte = 1;
                    while byte < 8 {
                        input[base + byte] = 0x5b;
                        byte += 1;
                    }
                }
                block += 1;
                continue;
            }
            if (RESTART || ADPCM_END || ADPCM_STREAM) && block >= ADPCM_BLOCKS {
                input[base] = 0x0c;
                let mut byte = 1;
                while byte < 8 {
                    input[base + byte] = 0x78;
                    byte += 1;
                }
                block += 1;
                continue;
            }
            input[base] = ADPCM_INITIAL_SCALE as u8 + (block % 4) as u8;
            let mut sample = 0;
            while sample < 14 {
                let code = ((5 * sample + 3 * block + 1) & 15) as u8;
                let byte = base + 1 + sample / 2;
                input[byte] |= code << if sample.is_multiple_of(2) { 4 } else { 0 };
                sample += 1;
            }
            block += 1;
        }
        if ADPCM_STREAM {
            let mut block = 0;
            while block < 44 {
                let base = 320 + block * 8;
                if block < 40 {
                    input[base] = 0x14;
                } else {
                    input[base] = 0x0c;
                    let mut byte = 1;
                    while byte < 8 {
                        input[base + byte] = 0x78;
                        byte += 1;
                    }
                }
                block += 1;
            }
        }
        if RESTART {
            let codes = [1i8, 4, 2, -4, 3, 1, -3, -1, -2, 2, -1, -2, 0, 0];
            let mut block = 0;
            while block < 28 {
                let base = 320 + 8 * block;
                input[base] = if block < 24 {
                    0x14 + (block % 4) as u8
                } else {
                    0x0b
                };
                let mut pair = 0;
                while pair < 7 {
                    input[base + 1 + pair] = if block < 24 {
                        ((codes[2 * pair] as u8 & 15) << 4) | (codes[2 * pair + 1] as u8 & 15)
                    } else {
                        0x5b
                    };
                    pair += 1;
                }
                block += 1;
            }
        }
        return AlignedInput(input);
    }
    let mut index = 0;
    while index < FRAMES {
        let plateau = index / 120;
        if PCM_STEREO8 {
            // Signed interleaved byte pairs: left then right.
            input[2 * index] = [-100i8, 0, 60, -32, 0, 100][plateau % 6] as u8;
            input[2 * index + 1] = [0i8, 75, -45, 0, -112, -1][plateau % 6] as u8;
            index += 1;
            continue;
        }
        if PCM_MONO8 {
            input[index] = [-100i8, 70, -31, 19, 100, -80][plateau % 6] as u8;
            index += 1;
            continue;
        }
        if PCM_STEREO {
            // Signed big-endian stereo frames: left sample then right sample.
            let [left_hi, left_lo] =
                [16_000i16, 0, -8_000, 12_000, -4_000, 0][plateau % 6].to_be_bytes();
            let [right_hi, right_lo] =
                [0i16, -12_000, 6_000, 0, 8_000, -4_000][plateau % 6].to_be_bytes();
            input[4 * index] = left_hi;
            input[4 * index + 1] = left_lo;
            input[4 * index + 2] = right_hi;
            input[4 * index + 3] = right_lo;
            index += 1;
            continue;
        }
        let value = if PCM_PAUSE || PCM_LIVE_GAIN {
            if variant == 0 {
                8192
            } else {
                8 * index as i16 - 12_000
            }
        } else if PCM_DELAY {
            if variant == 0 {
                8192
            } else {
                [16_384, -8192, 4096, -12_288, 6144, -4096][plateau % 6]
            }
        } else if LOOP || LOOP_EXIT {
            16 * (index as i16 - 300)
        } else if GAINS && variant == 1 {
            GAINS_OTHER_PLATEAUS[plateau % GAINS_OTHER_PLATEAUS.len()]
        } else if CLIP || ORDER || GAINS {
            CLIP_PLATEAUS[plateau % CLIP_PLATEAUS.len()]
        } else {
            ((plateau % 11) as i16 - 5) * 2048
        };
        let [hi, lo] = if ORDER && variant == 1 { -value } else { value }.to_be_bytes();
        input[2 * index] = hi;
        input[2 * index + 1] = lo;
        index += 1;
    }
    AlignedInput(input)
}
const fn make_inputs() -> [AlignedInput; INPUT_COUNT] {
    let mut samples = [const { AlignedInput([0; INPUT_BYTES]) }; INPUT_COUNT];
    let mut variant = 0;
    while variant < INPUT_COUNT {
        samples[variant] = make_input(variant);
        variant += 1;
    }
    samples
}
static INPUTS: [AlignedInput; INPUT_COUNT] = make_inputs();

struct Engine {
    #[cfg(feature = "adpcm-restart")]
    restart_location: Location,
    #[cfg(any(feature = "adpcm-stream", feature = "adpcm-starve"))]
    stream: Stream<'static>,
    #[cfg(any(feature = "adpcm-stream", feature = "adpcm-starve"))]
    next: Option<Chunk<'static>>,
    voices: Voices<'static>,
    #[cfg(not(any(feature = "adpcm-stream", feature = "adpcm-starve")))]
    images: [(usize, Option<ParameterBlock>); VOICE_COUNT],
    #[cfg(any(feature = "adpcm-stream", feature = "adpcm-starve"))]
    installed: bool,
}

struct EngineSlot(UnsafeCell<Option<Engine>>);
// SAFETY: The owner installs the slot before attachment. Only the serialized
// DSP interrupt callback accesses it afterward.
unsafe impl Sync for EngineSlot {}
static ENGINE: EngineSlot = EngineSlot(UnsafeCell::new(None));

static CALLBACK_FAILED: AtomicBool = AtomicBool::new(false);
static COUNT: AtomicU32 = AtomicU32::new(0);
static LEADING_ZERO: AtomicU32 = AtomicU32::new(0);
static POINTERS: [AtomicU32; CAPTURED_BANKS] = [const { AtomicU32::new(0) }; CAPTURED_BANKS];

#[used]
#[unsafe(no_mangle)]
static mut PCM_BANKS: [[u8; BANK_SIZE]; CAPTURED_BANKS] = [[0; BANK_SIZE]; CAPTURED_BANKS];

#[used]
#[unsafe(no_mangle)]
static mut PCM_META: [u32; META_WORDS] = [0; META_WORDS];
#[cfg(feature = "pcm-live-gain")]
static GAIN_COUNT: AtomicU32 = AtomicU32::new(0);
#[cfg(feature = "pcm-live-gain")]
static GAIN_ORDINAL: AtomicU32 = AtomicU32::new(u32::MAX);
#[cfg(feature = "pcm-pause")]
static PAUSE_COUNTS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
#[cfg(feature = "pcm-pause")]
static PAUSE_ORDINALS: [AtomicU32; 2] = [const { AtomicU32::new(u32::MAX) }; 2];

#[cfg(any(feature = "loop-exit", feature = "adpcm-loop-exit"))]
static COMMAND_COUNT: AtomicU32 = AtomicU32::new(0);
#[cfg(any(
    feature = "loop-exit",
    feature = "adpcm-loop-exit",
    feature = "adpcm-end",
    feature = "adpcm-half-rate-end",
    feature = "adpcm-loop"
))]
static FINISHED_COUNT: AtomicU32 = AtomicU32::new(0);
#[cfg(any(feature = "adpcm-end", feature = "adpcm-half-rate-end"))]
static FINISHED_ORDINAL: AtomicU32 = AtomicU32::new(u32::MAX);
#[cfg(any(feature = "loop-exit", feature = "adpcm-loop-exit"))]
static TRIGGER_ORDINAL: AtomicU32 = AtomicU32::new(u32::MAX);

#[cfg(any(feature = "adpcm-stream", feature = "adpcm-starve"))]
static OFFERED: AtomicU32 = AtomicU32::new(0);

#[cfg(feature = "adpcm-starve")]
static STARVE_COUNTS: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
#[cfg(feature = "adpcm-starve")]
const EARLY: usize = 0;
#[cfg(feature = "adpcm-starve")]
const FINISH: usize = 1;
#[cfg(feature = "adpcm-starve")]
const AVAILABLE: usize = 2;
#[cfg(feature = "adpcm-starve")]
const LATE: usize = 3;
#[cfg(feature = "adpcm-starve")]
const FINISH_RETAINED: usize = 4;

#[cfg(any(feature = "adpcm-stream", feature = "adpcm-starve"))]
fn stage(locations: [Location; INPUT_COUNT]) -> Result<Engine, Error> {
    let mut voices = Voices::new(OUTPUT);
    let id = voices.allocate()?;
    if id != 0 {
        return Err(Error::InvalidId);
    }
    voices.configure(
        id,
        Config {
            samples: Samples::new(&INPUTS[0].0[..320], Format::Adpcm, 504)?,
            start: 0,
            loop_region: None,
            rate: INPUT_RATE,
            pitch: 1.0,
            volume: [0.5, 0.25],
        },
    )?;
    voices.start(id, false)?;
    let mut coefficients = [0; 16];
    coefficients[3] = 2048;
    let stream = voices.stream(
        id,
        locations[0],
        Some(&Adpcm {
            coefficients,
            initial: History {
                predictor_scale: 4,
                previous: [0; 2],
            },
            loop_history: None,
            gain: 0,
        }),
    )?;
    let add = |address: u32| address.checked_add(320).ok_or(Error::InvalidBuffer);
    let location = match locations[0] {
        Location::Wii(address) => Location::Wii(add(address)?),
        Location::GameCube {
            address,
            base,
            limit,
        } => Location::GameCube {
            address: add(address)?,
            base,
            limit,
        },
    };
    Ok(Engine {
        voices,
        stream,
        installed: false,
        next: Some(Chunk {
            samples: Samples::new(&INPUTS[0].0[320..], Format::Adpcm, 560)?,
            location,
            history: Some(History {
                predictor_scale: 0x14,
                previous: [1024, -2048],
            }),
        }),
    })
}

#[cfg(not(any(feature = "adpcm-stream", feature = "adpcm-starve")))]
fn stage(locations: [Location; INPUT_COUNT]) -> Result<Engine, Error> {
    let mut voices = Voices::new(OUTPUT);
    let mut images = [const { (0, None) }; VOICE_COUNT];
    for (index, slot) in images.iter_mut().enumerate() {
        let id = voices.allocate()?;
        if id != index {
            return Err(Error::InvalidId);
        }
        #[cfg(feature = "adpcm-restart")]
        RESTART_META[5].fetch_add(1, Ordering::Relaxed);
        let (input, volume) = if PCM_DELAY || PCM_PAUSE || PCM_LIVE_GAIN {
            (index, [[0.5, 0.0], [0.0, 0.25]][index])
        } else if GAINS {
            (index, [[0.75, 0.25], [0.875, 0.5]][index])
        } else if CLIP || ORDER {
            (usize::from(index == NEGATIVE_SLOT), [1.0; 2])
        } else {
            (0, [0.5, 0.25])
        };
        let format = if ADPCM {
            Format::Adpcm
        } else if PCM_STEREO8 {
            Format::Stereo8
        } else if PCM_MONO8 {
            Format::Mono8
        } else if PCM_STEREO {
            Format::Stereo16Be
        } else {
            Format::Mono16Be
        };
        let samples = Samples::new(&INPUTS[input].0, format, LOGICAL_FRAMES)?;
        voices.configure_delayed(
            id,
            Config {
                samples,
                start: if LOOP || LOOP_EXIT {
                    LOOP_START_FRAME
                } else {
                    0
                },
                loop_region: if ADPCM_LOOP {
                    Some((14, 84))
                } else {
                    (LOOP || LOOP_EXIT).then_some(LOOP_REGION)
                },
                rate: INPUT_RATE,
                pitch: 1.0,
                volume,
            },
            if PCM_DELAY && index == 1 { DELAY_US } else { 0 },
        )?;
        voices.start(id, false)?;
        let image = if ADPCM_LOOP {
            let mut coefficients = [0; 16];
            coefficients[3] = 2048;
            voices.adpcm_addresses(
                id,
                locations[input],
                &Adpcm {
                    coefficients,
                    initial: History {
                        predictor_scale: 0x14,
                        previous: [1536, -2048],
                    },
                    loop_history: Some(History {
                        predictor_scale: 0x14,
                        previous: [-3072, 4096],
                    }),
                    gain: 0,
                },
            )?
        } else if ADPCM {
            voices.adpcm_addresses(
                id,
                locations[input],
                &Adpcm {
                    coefficients: [0; 16],
                    initial: History {
                        predictor_scale: if ADPCM_HALF_RATE {
                            0x08
                        } else {
                            ADPCM_INITIAL_SCALE
                        },
                        previous: [0; 2],
                    },
                    loop_history: None,
                    gain: 0,
                },
            )?
        } else {
            voices.pcm_addresses(id, locations[input])?
        };
        *slot = (id, Some(image));
    }
    Ok(Engine {
        voices,
        images,
        #[cfg(feature = "adpcm-restart")]
        restart_location: locations[0],
    })
}

fn voices(blocks: &mut [ParameterBlock; 48]) {
    // SAFETY: The DSP runtime serializes callbacks. The normal owner no
    // longer accesses this engine after attachment.
    let Some(engine) = (unsafe { &mut *ENGINE.0.get() }).as_mut() else {
        CALLBACK_FAILED.store(true, Ordering::Release);
        return;
    };
    #[cfg(any(feature = "adpcm-stream", feature = "adpcm-starve"))]
    {
        // Install once, then let production service the same released slot.
        if service_stream(engine, &mut blocks[0]).is_err() {
            CALLBACK_FAILED.store(true, Ordering::Release);
        }
    }
    #[cfg(not(any(feature = "adpcm-stream", feature = "adpcm-starve")))]
    for (id, initial_image) in &mut engine.images {
        let block = &mut blocks[*id];
        if let Some(initial) = initial_image.take() {
            *block = initial;
        }
        #[cfg(any(feature = "loop-exit", feature = "adpcm-loop-exit"))]
        if !queue_loop_exit(&mut engine.voices, *id, block) {
            CALLBACK_FAILED.store(true, Ordering::Release);
            return;
        }
        #[cfg(feature = "adpcm-restart")]
        if restart_voice(&mut engine.voices, engine.restart_location, *id, block).is_err() {
            CALLBACK_FAILED.store(true, Ordering::Release);
            return;
        }
        #[cfg(feature = "adpcm-loop-exit")]
        let saved_decoder = {
            let mut state = [0; 10];
            state.copy_from_slice(&block.bytes()[0x31 * 2..0x36 * 2]);
            state
        };
        #[cfg(feature = "pcm-pause")]
        if *id == 1 {
            let ordinal = COUNT.load(Ordering::Acquire);
            let command = match ordinal {
                2 if PAUSE_COUNTS[0].load(Ordering::Relaxed) == 0 => Some((0, true)),
                4 if PAUSE_COUNTS[0].load(Ordering::Relaxed) == 1
                    && PAUSE_COUNTS[1].load(Ordering::Relaxed) == 0 =>
                {
                    Some((1, false))
                }
                _ => None,
            };
            if let Some((event, paused)) = command {
                if engine.voices.set_paused(*id, paused, false).is_err() {
                    CALLBACK_FAILED.store(true, Ordering::Release);
                    return;
                }
                PAUSE_ORDINALS[event].store(ordinal, Ordering::Relaxed);
                PAUSE_COUNTS[event].store(1, Ordering::Release);
            }
        }
        #[cfg(feature = "pcm-live-gain")]
        let retained = COUNT.load(Ordering::Acquire);
        #[cfg(feature = "pcm-live-gain")]
        if *id == 1 && retained == 2 && GAIN_COUNT.load(Ordering::Relaxed) == 0 {
            if engine.voices.set_volume(*id, [0.0, 0.5]).is_err() {
                CALLBACK_FAILED.store(true, Ordering::Release);
                return;
            }
            GAIN_ORDINAL.store(retained, Ordering::Relaxed);
            GAIN_COUNT.store(1, Ordering::Release);
        }
        let prepared = engine.voices.prepare_cycle(*id, block);
        #[cfg(feature = "adpcm-loop-exit")]
        if block.bytes()[0x31 * 2..0x36 * 2] != saved_decoder {
            CALLBACK_FAILED.store(true, Ordering::Release);
            return;
        }
        match prepared {
            #[cfg(feature = "adpcm-restart")]
            Ok(true) => {
                let finished = RESTART_META[0].fetch_add(1, Ordering::Relaxed);
                if finished < 2 {
                    RESTART_META[3 + finished as usize]
                        .store(COUNT.load(Ordering::Acquire), Ordering::Release);
                } else {
                    CALLBACK_FAILED.store(true, Ordering::Release);
                }
            }
            #[cfg(any(
                feature = "loop-exit",
                feature = "adpcm-loop-exit",
                feature = "adpcm-end",
                feature = "adpcm-half-rate-end"
            ))]
            Ok(true) => {
                #[cfg(any(feature = "adpcm-end", feature = "adpcm-half-rate-end"))]
                if FINISHED_COUNT.load(Ordering::Relaxed) == 0 {
                    FINISHED_ORDINAL.store(COUNT.load(Ordering::Acquire), Ordering::Relaxed);
                }
                if FINISHED_COUNT.fetch_add(1, Ordering::Release) != 0 {
                    CALLBACK_FAILED.store(true, Ordering::Release);
                }
            }
            #[cfg(feature = "adpcm-loop")]
            Ok(true) => {
                FINISHED_COUNT.fetch_add(1, Ordering::Release);
            }
            Ok(_) => {}
            Err(_) => CALLBACK_FAILED.store(true, Ordering::Release),
        }
    }
}

#[cfg(any(feature = "loop-exit", feature = "adpcm-loop-exit"))]
fn queue_loop_exit(voices: &mut Voices<'_>, id: usize, block: &ParameterBlock) -> bool {
    let ordinal = COUNT.load(Ordering::Acquire);
    if ordinal != 2 || COMMAND_COUNT.load(Ordering::Relaxed) != 0 {
        return true;
    }
    TRIGGER_ORDINAL.store(ordinal, Ordering::Relaxed);
    // Rust applies the stop before preparing the released image. The C
    // postmix callback queues it earlier; compare the actual DSP cursor.
    let bytes = block.bytes();
    let address = |word: usize| {
        let offset = 2 * word;
        u32::from_be_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    };
    let cursor = if ADPCM_LOOP_EXIT { 24 } else { 218 };
    if address(0x31).checked_sub(address(0x2d)) != Some(cursor) {
        return false;
    }
    if voices.stop_looping(id).is_err() {
        return false;
    }
    COMMAND_COUNT.store(1, Ordering::Release);
    true
}

#[cfg(any(feature = "adpcm-stream", feature = "adpcm-starve"))]
fn service_stream(engine: &mut Engine, block: &mut ParameterBlock) -> Result<(), Error> {
    if !engine.installed {
        engine.stream.install(block)?;
        engine.installed = true;
    }
    let mut offered = false;
    let _finished = engine
        .stream
        .prepare_released(&mut engine.voices, block, || {
            #[cfg(feature = "adpcm-starve")]
            {
                if STARVE_COUNTS[AVAILABLE].load(Ordering::Relaxed) == 0 {
                    STARVE_COUNTS[EARLY].fetch_add(1, Ordering::Relaxed);
                    return None;
                }
                STARVE_COUNTS[LATE].fetch_add(1, Ordering::Relaxed);
            }
            let chunk = engine.next.take();
            offered = chunk.is_some();
            chunk
        })?;
    #[cfg(feature = "adpcm-starve")]
    if _finished && STARVE_COUNTS[FINISH].fetch_add(1, Ordering::Relaxed) == 0 {
        STARVE_COUNTS[FINISH_RETAINED].store(COUNT.load(Ordering::Acquire), Ordering::Relaxed);
        STARVE_COUNTS[AVAILABLE].fetch_add(1, Ordering::Release);
    }
    if offered {
        OFFERED.fetch_add(1, Ordering::Release);
    }
    Ok(())
}

#[cfg(feature = "adpcm-restart")]
static RESTART_META: [AtomicU32; 6] = [const { AtomicU32::new(0) }; 6];

#[cfg(feature = "adpcm-restart")]
fn restart_voice(
    voices: &mut Voices<'_>,
    location: Location,
    id: usize,
    block: &mut ParameterBlock,
) -> Result<(), Error> {
    let ordinal = COUNT.load(Ordering::Acquire);
    if ordinal != 6
        || RESTART_META[0].load(Ordering::Acquire) != 1
        || RESTART_META[1].load(Ordering::Relaxed) != 0
    {
        return Ok(());
    }
    let add = |address: u32| address.checked_add(320).ok_or(Error::InvalidBuffer);
    let location = match location {
        Location::Wii(address) => Location::Wii(add(address)?),
        Location::GameCube {
            address,
            base,
            limit,
        } => Location::GameCube {
            address: add(address)?,
            base,
            limit,
        },
    };
    let samples = Samples::new(&INPUTS[0].0[320..], Format::Adpcm, 336)?;
    voices.configure(
        id,
        Config {
            samples,
            start: 0,
            loop_region: None,
            rate: INPUT_RATE,
            pitch: 1.0,
            volume: [0.5, 0.25],
        },
    )?;
    voices.start(id, false)?;
    let mut coefficients = [0; 16];
    coefficients[3] = 2048;
    *block = voices.adpcm_addresses(
        id,
        location,
        &Adpcm {
            coefficients,
            initial: History {
                predictor_scale: 0x14,
                previous: [1536, -2048],
            },
            loop_history: None,
            gain: 0,
        },
    )?;
    RESTART_META[2].store(ordinal, Ordering::Relaxed);
    RESTART_META[1].store(1, Ordering::Release);
    Ok(())
}

fn capture_complete() -> bool {
    let complete = COUNT.load(Ordering::Acquire) == CAPTURED_BANKS as u32;
    #[cfg(any(
        feature = "loop-exit",
        feature = "adpcm-loop-exit",
        feature = "adpcm-end",
        feature = "adpcm-half-rate-end"
    ))]
    let complete = complete && FINISHED_COUNT.load(Ordering::Acquire) == 1;
    #[cfg(feature = "adpcm-loop")]
    let complete = complete && FINISHED_COUNT.load(Ordering::Acquire) == 0;
    #[cfg(any(feature = "loop-exit", feature = "adpcm-loop-exit"))]
    let complete = complete && COMMAND_COUNT.load(Ordering::Acquire) == 1;
    #[cfg(feature = "adpcm-stream")]
    let complete = complete && OFFERED.load(Ordering::Acquire) == 1;
    #[cfg(feature = "adpcm-starve")]
    let complete = complete
        && STARVE_COUNTS[FINISH].load(Ordering::Acquire) == 1
        && STARVE_COUNTS[AVAILABLE].load(Ordering::Acquire) == 1;
    #[cfg(feature = "adpcm-restart")]
    let complete = complete
        && RESTART_META[0].load(Ordering::Acquire) == 2
        && RESTART_META[1].load(Ordering::Acquire) == 1;
    #[cfg(feature = "pcm-pause")]
    let complete = complete
        && PAUSE_COUNTS
            .iter()
            .all(|count| count.load(Ordering::Acquire) == 1);
    #[cfg(feature = "pcm-live-gain")]
    let complete = complete && GAIN_COUNT.load(Ordering::Acquire) == 1;
    complete
}

fn postmix(bank: &mut [u8; BANK_SIZE]) {
    let index = COUNT.load(Ordering::Relaxed) as usize;
    if index >= CAPTURED_BANKS {
        return;
    }
    if index == 0 && bank.iter().all(|&byte| byte == 0) {
        LEADING_ZERO.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // SAFETY: The serialized callback owns the next distinct capture slot.
    // The debugger reads it only at the completion breakpoint.
    unsafe {
        let destination = (&raw mut PCM_BANKS).cast::<[u8; BANK_SIZE]>().add(index);
        core::ptr::copy_nonoverlapping(bank, destination, 1);
    }
    POINTERS[index].store(bank.as_ptr() as u32, Ordering::Relaxed);
    COUNT.store((index + 1) as u32, Ordering::Release);
}

fn wait(mut ready: impl FnMut() -> bool) -> bool {
    let start = ogc_system::time();
    loop {
        if ready() {
            return true;
        }
        if ogc_system::time().wrapping_sub(start) >= TIME_LIMIT {
            return false;
        }
        spin_loop();
    }
}

fn wait_runtime(mut operation: impl FnMut() -> Result<(), Fault>) -> bool {
    let mut result = false;
    wait(|| match operation() {
        Ok(()) => {
            result = true;
            true
        }
        Err(Fault::NotReady | Fault::MailTimeout) => false,
        Err(_) => true,
    }) && result
}

fn input_locations() -> Option<[Location; INPUT_COUNT]> {
    let length = core::mem::size_of_val(&INPUTS) as u32;
    // SAFETY: The source is permanent and all arrays occupy full cache lines.
    unsafe { ogc_cache::dc_flush_range(INPUTS.as_ptr().cast(), length) };
    let mram = ogc_core::mem_virtual_to_physical(INPUTS.as_ptr() as usize);
    #[cfg(not(gamecube))]
    {
        Some(core::array::from_fn(|index| {
            Location::Wii(mram + (index * INPUT_BYTES) as u32)
        }))
    }
    #[cfg(gamecube)]
    {
        static mut ARAM_LENGTHS: [u32; 2] = [0; 2];
        let base = ogc_aram::init((&raw mut ARAM_LENGTHS).cast(), 2);
        let limit = ogc_aram::get_internal_size();
        if base == 0
            || base.checked_add(length).is_none_or(|end| end > limit)
            || !wait(|| ogc_aram::get_dma_status() == 0)
        {
            return None;
        }
        let address = ogc_aram::alloc(length);
        if address & 31 != 0
            || address < base
            || address.checked_add(length).is_none_or(|end| end > limit)
        {
            return None;
        }
        // This guest is the only ARAM owner. Keep the allocation and static
        // allocator records through all DSP activity, including error paths.
        ogc_aram::start_dma_write(mram, address, length);
        wait(|| ogc_aram::get_dma_status() == 0).then(|| {
            core::array::from_fn(|index| Location::GameCube {
                address: address + (index * INPUT_BYTES) as u32,
                base,
                limit,
            })
        })
    }
}

fn probe() -> u32 {
    if ogc_system::init_checked().is_err() {
        return 2;
    }
    let Some(locations) = input_locations() else {
        return 3;
    };
    let Ok(engine) = stage(locations) else {
        return 4;
    };
    // SAFETY: The main thread owns the static engine before attachment.
    unsafe { *ENGINE.0.get() = Some(engine) };
    // SAFETY: The owner is the only normal thread using AI and DSP. Callback
    // state, sample regions and ARAM stay resident even if retirement fails.
    unsafe {
        if runtime::attach(OUTPUT, voices, Some(postmix)).is_err() {
            return 5;
        }
        let started = wait_runtime(|| runtime::start_dma());
        let captured =
            started && wait(|| capture_complete() || CALLBACK_FAILED.load(Ordering::Acquire));
        if !wait_runtime(|| runtime::retire()) {
            return 8;
        }
        if !started {
            return 6;
        }
        if !captured || CALLBACK_FAILED.load(Ordering::Acquire) || !capture_complete() {
            return 7;
        }
    }
    1
}

fn finish(status: u32) -> ! {
    let count = COUNT.load(Ordering::Acquire);
    let meta = [
        MARKER,
        status,
        LEADING_ZERO.load(Ordering::Relaxed),
        count,
        POINTERS[0].load(Ordering::Relaxed),
        POINTERS[1].load(Ordering::Relaxed),
        POINTERS[2].load(Ordering::Relaxed),
        INPUT_RATE,
        PROFILE,
        #[cfg(feature = "pcm-live-gain")]
        POINTERS[3].load(Ordering::Relaxed),
        #[cfg(feature = "pcm-live-gain")]
        POINTERS[4].load(Ordering::Relaxed),
        #[cfg(feature = "pcm-live-gain")]
        GAIN_COUNT.load(Ordering::Relaxed),
        #[cfg(feature = "pcm-live-gain")]
        GAIN_ORDINAL.load(Ordering::Relaxed),
        #[cfg(feature = "pcm-pause")]
        POINTERS[3].load(Ordering::Relaxed),
        #[cfg(feature = "pcm-pause")]
        POINTERS[4].load(Ordering::Relaxed),
        #[cfg(feature = "pcm-pause")]
        POINTERS[5].load(Ordering::Relaxed),
        #[cfg(feature = "pcm-pause")]
        PAUSE_COUNTS[0].load(Ordering::Relaxed),
        #[cfg(feature = "pcm-pause")]
        PAUSE_COUNTS[1].load(Ordering::Relaxed),
        #[cfg(feature = "pcm-pause")]
        PAUSE_ORDINALS[0].load(Ordering::Relaxed),
        #[cfg(feature = "pcm-pause")]
        PAUSE_ORDINALS[1].load(Ordering::Relaxed),
        #[cfg(any(feature = "pcm-delay", feature = "pcm-delay-long"))]
        DELAY_US,
        #[cfg(feature = "pcm-delay-long")]
        POINTERS[3].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-loop")]
        FINISHED_COUNT.load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        RESTART_META[0].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        RESTART_META[1].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        RESTART_META[2].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        RESTART_META[3].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        RESTART_META[4].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        RESTART_META[5].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        POINTERS[3].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        POINTERS[4].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        POINTERS[5].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        POINTERS[6].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        POINTERS[7].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        POINTERS[8].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-restart")]
        POINTERS[9].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-stream")]
        OFFERED.load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-starve")]
        STARVE_COUNTS[EARLY].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-starve")]
        STARVE_COUNTS[FINISH].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-starve")]
        STARVE_COUNTS[AVAILABLE].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-starve")]
        STARVE_COUNTS[LATE].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-starve")]
        OFFERED.load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-starve")]
        POINTERS[3].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-starve")]
        POINTERS[4].load(Ordering::Relaxed),
        #[cfg(feature = "adpcm-starve")]
        STARVE_COUNTS[FINISH_RETAINED].load(Ordering::Relaxed),
        #[cfg(any(feature = "loop-exit", feature = "adpcm-loop-exit"))]
        COMMAND_COUNT.load(Ordering::Relaxed),
        #[cfg(any(feature = "loop-exit", feature = "adpcm-loop-exit"))]
        FINISHED_COUNT.load(Ordering::Relaxed),
        #[cfg(any(feature = "loop-exit", feature = "adpcm-loop-exit"))]
        TRIGGER_ORDINAL.load(Ordering::Relaxed),
        #[cfg(any(feature = "loop-exit", feature = "adpcm-loop-exit"))]
        POINTERS[3].load(Ordering::Relaxed),
        #[cfg(any(feature = "loop-exit", feature = "adpcm-loop-exit"))]
        POINTERS[4].load(Ordering::Relaxed),
        #[cfg(any(feature = "adpcm-end", feature = "adpcm-half-rate-end"))]
        FINISHED_COUNT.load(Ordering::Relaxed),
        #[cfg(any(feature = "adpcm-end", feature = "adpcm-half-rate-end"))]
        FINISHED_ORDINAL.load(Ordering::Relaxed),
        #[cfg(any(feature = "adpcm-end", feature = "adpcm-half-rate-end"))]
        POINTERS[3].load(Ordering::Relaxed),
    ];
    // SAFETY: Only this terminal path writes the report, before the stop symbol.
    unsafe { (&raw mut PCM_META).write_volatile(meta) };
    pcm_complete()
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    finish(probe())
}

#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn pcm_complete() -> ! {
    loop {
        spin_loop();
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    finish(9)
}
