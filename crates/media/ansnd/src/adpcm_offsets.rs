// Altered Rust port of libansnd. Copyright (c) 2025-2026 James Sawyer.
// See LICENSE.md and README.md for the original notice and credits.
use crate::{Config, Error, Format};

impl Config<'_> {
    /// Replace this ADPCM configuration's offsets with data-nibble offsets.
    ///
    /// Offsets count from the first nibble of the sample buffer. The second
    /// loop offset is inclusive, as in the original ANSND API. The returned
    /// configuration uses decoded sample indices and a half-open loop.
    ///
    /// Reject the two header nibbles of each 16-nibble frame and all
    /// positions outside the decoded sample count, including padding.
    /// Arbitrary raw accelerator positions are not supported by this adapter.
    pub fn with_adpcm_nibble_offsets(
        mut self,
        start: u32,
        loop_inclusive: Option<(u32, u32)>,
    ) -> Result<Self, Error> {
        if self.samples.format != Format::Adpcm {
            return Err(Error::InvalidBuffer);
        }
        let sample = |offset: u32| {
            let within = (offset % 16).checked_sub(2).ok_or(Error::InvalidBuffer)?;
            let index = (offset / 16) * 14 + within;
            (index < self.samples.count)
                .then_some(index)
                .ok_or(Error::InvalidBuffer)
        };

        self.start = sample(start)?;
        self.loop_region = if let Some((first, last)) = loop_inclusive {
            let first = sample(first)?;
            let last = sample(last)?;
            if first > last || self.start > last {
                return Err(Error::InvalidBuffer);
            }
            Some((first, last + 1))
        } else {
            None
        };
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::{Adpcm, History, Location};
    use crate::{Output, Samples, Voices};

    fn config() -> Config<'static> {
        Config {
            samples: Samples::new(&[0; 16], Format::Adpcm, 15).unwrap(),
            ..crate::tests::config(48_000)
        }
    }

    #[test]
    fn reports_decoded_sample_positions_and_half_open_loop() {
        for (nibble, sample) in [(2, 0), (15, 13), (18, 14)] {
            let cfg = config().with_adpcm_nibble_offsets(nibble, None).unwrap();
            assert_eq!(cfg.start, sample);
            assert_eq!(cfg.loop_region, None);
        }

        for (nibbles, expected) in [((2, 15), (0, 14)), ((18, 18), (14, 15))] {
            let cfg = config()
                .with_adpcm_nibble_offsets(2, Some(nibbles))
                .unwrap();
            assert_eq!(cfg.loop_region, Some(expected));
        }

        let cfg = config()
            .with_adpcm_nibble_offsets(2, Some((2, 15)))
            .unwrap();
        assert_eq!(
            cfg.with_adpcm_nibble_offsets(18, None).unwrap().loop_region,
            None
        );
    }

    #[test]
    fn rejects_headers_padding_missing_samples_and_invalid_loops() {
        for nibble in [0, 1, 16, 17, 19, 31, 32, u32::MAX] {
            assert!(matches!(
                config().with_adpcm_nibble_offsets(nibble, None),
                Err(Error::InvalidBuffer)
            ));
        }
        for (start, loop_range) in [
            (2, (0, 15)),
            (2, (2, 16)),
            (2, (15, 2)),
            (18, (2, 15)),
            (2, (2, 19)),
        ] {
            assert!(matches!(
                config().with_adpcm_nibble_offsets(start, Some(loop_range)),
                Err(Error::InvalidBuffer)
            ));
        }
        assert!(matches!(
            crate::tests::config(48_000).with_adpcm_nibble_offsets(2, None),
            Err(Error::InvalidBuffer)
        ));
    }

    #[test]
    fn builds_the_same_accelerator_image_on_wii_and_gamecube() {
        let history = History {
            predictor_scale: 0x34,
            previous: [-7, 13],
        };
        let codec = Adpcm {
            coefficients: [0; 16],
            initial: history,
            loop_history: Some(history),
            gain: 0,
        };
        let via_nibbles = config()
            .with_adpcm_nibble_offsets(15, Some((2, 18)))
            .unwrap();
        let decoded = Config {
            start: 13,
            loop_region: Some((0, 15)),
            ..config()
        };

        for (output, location, base) in [
            (Output::Wii48, Location::Wii(0x4000), 0x8000u32),
            (
                Output::GameCube48,
                Location::GameCube {
                    address: 0x9000,
                    base: 0x8000,
                    limit: 0xa000,
                },
                0x12000u32,
            ),
        ] {
            let mut voices = Voices::new(output);
            let id = voices.allocate().unwrap();
            voices.configure(id, via_nibbles).unwrap();
            let explicit = voices.adpcm_addresses(id, location, &codec).unwrap();
            let bytes = explicit.bytes();
            assert_eq!(bytes[0x31 * 2..0x33 * 2], (base + 15).to_be_bytes());
            assert_eq!(bytes[0x2f * 2..0x31 * 2], (base + 18).to_be_bytes());
            assert_eq!(bytes[0x3b * 2..0x3d * 2], (base + 2).to_be_bytes());
            assert_eq!(bytes[0x3d * 2..0x40 * 2], [0, 0x34, 0xff, 0xf9, 0, 13]);
            voices.configure(id, decoded).unwrap();
            assert_eq!(
                bytes,
                voices
                    .adpcm_addresses(id, location, &codec)
                    .unwrap()
                    .bytes()
            );
        }
    }
}
