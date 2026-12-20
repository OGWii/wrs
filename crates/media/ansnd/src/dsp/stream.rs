// Altered Rust port of libansnd. Copyright (c) 2025-2026 James Sawyer.
// See LICENSE.md and README.md for the original notice and credits.
use super::{Error, Format, History, LOOPED, Location, Output, ParameterBlock, Voices};
use crate::{Samples, VoiceState};

const FLAGS_WORD: usize = 0x26;
const FINISHED: u16 = 0x40;
const STREAMING: u16 = 8;
const NEXT_BASE_WORD: usize = 0x37;

/// A refill must use the initial format. ADPCM requires a new decoder history.
/// Map the full [Samples::resident_bytes] span at `location` and keep it live
/// until the DSP releases the chunk.
pub struct Chunk<'a> {
    pub samples: Samples<'a>,
    pub location: Location,
    pub history: Option<History>,
}

struct Pending<'a> {
    chunk: Chunk<'a>,
    start: u32,
    end: u32,
    first: u32,
}

impl<'a> Chunk<'a> {
    fn validate(self, output: Output, format: Format) -> Result<Pending<'a>, Error> {
        if self.samples.format != format || (format == Format::Adpcm) != self.history.is_some() {
            return Err(Error::InvalidBuffer);
        }
        let (start, end, first) = if format == Format::Adpcm {
            let (base, last) = self.samples.adpcm_layout(output, self.location)?;
            (base, last, base + 2)
        } else {
            let (base, _, channels) = self.samples.pcm_layout(output, self.location)?;
            (base, base + self.samples.count * channels - 1, base)
        };
        Ok(Pending {
            chunk: self,
            start,
            end,
            first,
        })
    }
}

/// One resident stream. The current and published samples remain borrowed
/// while the CPU can prefetch one further chunk.
pub struct Stream<'a> {
    image: ParameterBlock,
    mode: ImageMode,
    queue: Queue<'a>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImageMode {
    Fresh,
    Private,
    ReleasedSlot(usize),
}

struct Queue<'a> {
    id: usize,
    current: Samples<'a>,
    published: Option<Samples<'a>>,
    pending: Option<Pending<'a>>,
}

impl<'a> Voices<'a> {
    /// Create a fresh stream for a configured voice. If configured with a
    /// resident loop, do not call refills until [Voices::stop_looping] takes
    /// effect on a released image. That transition preserves the playhead.
    /// The initial location must also hold the full [Samples::resident_bytes] span.
    pub fn stream(
        &self,
        id: usize,
        location: Location,
        codec: Option<&super::Adpcm>,
    ) -> Result<Stream<'a>, Error> {
        let cfg = self.voice(id)?.config.ok_or(Error::NotConfigured)?;
        let mut image = match codec {
            Some(codec) => self.adpcm_addresses(id, location, codec)?,
            None => self.pcm_addresses(id, location)?,
        };
        if cfg.loop_region.is_none() {
            image.word(FLAGS_WORD, image.read_word(FLAGS_WORD) | STREAMING);
        }
        Ok(Stream {
            image,
            mode: ImageMode::Fresh,
            queue: Queue {
                id,
                current: cfg.samples,
                published: None,
                pending: None,
            },
        })
    }
}

impl<'a> Stream<'a> {
    /// After installation, this is only the original image, not DSP state.
    pub fn image(&self) -> &ParameterBlock {
        &self.image
    }

    /// Service the released image once per cycle. None means that no data
    /// is ready. Retry on the next cycle unless the DSP reports completion.
    pub fn prepare(
        &mut self,
        voices: &mut Voices<'a>,
        refill: impl FnOnce() -> Option<Chunk<'a>>,
    ) -> Result<bool, Error> {
        if matches!(self.mode, ImageMode::ReleasedSlot(_)) {
            return Err(Error::InvalidBuffer);
        }
        self.mode = ImageMode::Private;
        self.queue
            .prepare(voices, &mut self.image, refill, false)
            .map(|(finished, _)| finished)
    }

    /// Copy the fresh image into an unused, released runtime callback slot.
    /// The stream retains the sample borrows. The slot must stay at this
    /// address. Do not replace the voice or install another stream in the
    /// slot until the original DSP use has retired.
    pub fn install(&mut self, slot: &mut ParameterBlock) -> Result<(), Error> {
        if self.mode != ImageMode::Fresh {
            return Err(Error::InvalidBuffer);
        }
        *slot = ParameterBlock(self.image.0);
        self.mode = ImageMode::ReleasedSlot(core::ptr::from_mut(slot).addr());
        Ok(())
    }

    /// Service the installed slot after the DSP releases it. The runtime
    /// must establish CPU ownership and cache visibility before calling and
    /// flush updated state before returning it to the DSP. Keep the stream,
    /// all mapped samples and the slot live until DSP retirement.
    /// Completion does not restart the stream.
    pub fn prepare_released(
        &mut self,
        voices: &mut Voices<'a>,
        slot: &mut ParameterBlock,
        refill: impl FnOnce() -> Option<Chunk<'a>>,
    ) -> Result<bool, Error> {
        self.prepare_bound(voices, slot, refill, false)
            .map(|(finished, _)| finished)
    }

    /// Service the installed slot and report the serviced voice update.
    /// Use this consistently instead of `prepare_released` if the caller
    /// needs voice-state reports while streaming.
    pub fn prepare_released_reporting(
        &mut self,
        voices: &mut Voices<'a>,
        slot: &mut ParameterBlock,
        refill: impl FnOnce() -> Option<Chunk<'a>>,
    ) -> Result<Option<VoiceState>, Error> {
        self.prepare_bound(voices, slot, refill, true)
            .map(|(_, state)| state)
    }

    fn prepare_bound(
        &mut self,
        voices: &mut Voices<'a>,
        slot: &mut ParameterBlock,
        refill: impl FnOnce() -> Option<Chunk<'a>>,
        report: bool,
    ) -> Result<(bool, Option<VoiceState>), Error> {
        if self.mode != ImageMode::ReleasedSlot(core::ptr::from_mut(slot).addr()) {
            return Err(Error::InvalidBuffer);
        }
        self.queue.prepare(voices, slot, refill, report)
    }
}

impl<'a> Queue<'a> {
    fn prepare(
        &mut self,
        voices: &mut Voices<'a>,
        image: &mut ParameterBlock,
        refill: impl FnOnce() -> Option<Chunk<'a>>,
        report: bool,
    ) -> Result<(bool, Option<VoiceState>), Error> {
        let voice = voices.voice(self.id)?;
        let format = self.current.format;
        if voice.config.ok_or(Error::NotConfigured)?.samples.format != format {
            return Err(Error::InvalidBuffer);
        }
        let flags = image.read_word(FLAGS_WORD);
        let looped = flags & LOOPED != 0;
        if looped && !voice.loop_exit_pending {
            return self.report_image(voices, image, report);
        }
        let empty =
            image.read_word(NEXT_BASE_WORD) == 0 && image.read_word(NEXT_BASE_WORD + 1) == 0;
        if voice.running && flags & FINISHED == 0 && self.pending.is_none() {
            self.pending = refill()
                .map(|chunk| chunk.validate(voices.output, format))
                .transpose()?;
        }
        let (finished, state) = self.report_image(voices, image, report)?;
        if looped {
            // The resident loop and queued successor use the same words.
            // None of these words described a published refill while looping.
            debug_assert!(self.published.is_none());
            for word in NEXT_BASE_WORD..0x40 {
                image.word(word, 0);
            }
            image.word(FLAGS_WORD, image.read_word(FLAGS_WORD) | STREAMING);
        } else if empty && let Some(consumed) = self.published.take() {
            self.current = consumed;
        }
        if (looped || empty)
            && !finished
            && voice.running
            && let Some(next) = self.pending.take()
        {
            image.address(0x39, next.end);
            image.address(0x3b, next.first);
            if let Some(history) = next.chunk.history {
                image.history(0x3d, history);
            }
            self.published = Some(next.chunk.samples);
            image.address(NEXT_BASE_WORD, next.start);
        }
        Ok((finished, state))
    }

    fn report_image(
        &self,
        voices: &mut Voices<'a>,
        image: &mut ParameterBlock,
        report: bool,
    ) -> Result<(bool, Option<VoiceState>), Error> {
        if report {
            let state = voices.prepare_cycle_reporting(self.id, image)?;
            Ok((state == Some(VoiceState::Finished), state))
        } else {
            Ok((voices.prepare_cycle(self.id, image)?, None))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Adpcm;
    use super::*;
    use crate::tests::config;

    fn pcm(address: u32) -> Chunk<'static> {
        Chunk {
            samples: config(48000).samples,
            location: Location::Wii(address),
            history: None,
        }
    }

    #[test]
    fn queue_prefetches_once_and_waits_for_both_marker_words() {
        let mut voices = Voices::new(Output::Wii48);
        voices.allocate().unwrap();
        voices.configure(0, config(48000)).unwrap();
        voices.start(0, false).unwrap();
        let mut stream = voices.stream(0, Location::Wii(0x4000), None).unwrap();
        stream.prepare(&mut voices, || Some(pcm(0x20000))).unwrap();
        assert_eq!(
            &stream.image().bytes()[110..122],
            &[0, 1, 0, 0, 0, 1, 0, 3, 0, 1, 0, 0]
        );
        stream.prepare(&mut voices, || Some(pcm(0x6000))).unwrap();
        stream
            .prepare(&mut voices, || panic!("duplicate refill"))
            .unwrap();
        assert_eq!(stream.image.read_word(0x37), 1);
        stream.image.address(0x37, 0);
        stream
            .prepare(&mut voices, || panic!("lost pending buffer"))
            .unwrap();
        assert_eq!(&stream.image().bytes()[110..114], &[0, 0, 0x30, 0]);
        stream.prepare(&mut voices, || None).unwrap();
        assert_eq!(stream.image.read_word(0x38), 0x3000);
        stream.image.address(0x37, 0);
        stream.prepare(&mut voices, || None).unwrap();
        assert!(stream.queue.published.is_none());
        stream.image.word(0x26, 0x08c8);
        assert!(
            stream
                .prepare(&mut voices, || panic!("refill after finish"))
                .unwrap()
        );
    }

    #[test]
    fn installed_stream_uses_only_its_bound_slot() {
        let mut voices = Voices::new(Output::Wii48);
        voices.allocate().unwrap();
        voices.configure(0, config(48000)).unwrap();
        voices.start(0, false).unwrap();
        let mut stream = voices.stream(0, Location::Wii(0x4000), None).unwrap();
        let mut slot = ParameterBlock([0; 128]);
        let mut other = ParameterBlock([3; 128]);
        assert_eq!(
            stream.prepare_released(&mut voices, &mut slot, || panic!("uninstalled")),
            Err(Error::InvalidBuffer)
        );
        stream.install(&mut slot).unwrap();
        assert_eq!(slot.bytes(), stream.image().bytes());
        assert_eq!(stream.install(&mut other), Err(Error::InvalidBuffer));
        assert_eq!(*other.bytes(), [3; 128]);
        assert_eq!(
            stream.prepare_released(&mut voices, &mut other, || panic!("wrong slot")),
            Err(Error::InvalidBuffer)
        );
        assert_eq!(
            stream.prepare(&mut voices, || panic!("shadow image")),
            Err(Error::InvalidBuffer)
        );
        let mut private = voices.stream(0, Location::Wii(0x4000), None).unwrap();
        private.prepare(&mut voices, || None).unwrap();
        assert_eq!(private.install(&mut other), Err(Error::InvalidBuffer));
    }

    #[test]
    fn released_slot_controls_refill_promotion_and_finish() {
        static FIRST: [u8; 8] = [1; 8];
        static SECOND: [u8; 8] = [2; 8];
        let chunk = |address, bytes| Chunk {
            samples: Samples::new(bytes, Format::Mono16Be, 4).unwrap(),
            location: Location::Wii(address),
            history: None,
        };
        let mut voices = Voices::new(Output::Wii48);
        voices.allocate().unwrap();
        voices.configure(0, config(48000)).unwrap();
        voices.start(0, false).unwrap();
        let mut stream = voices.stream(0, Location::Wii(0x4000), None).unwrap();
        let mut slot = ParameterBlock([0; 128]);
        stream.install(&mut slot).unwrap();
        let frozen = *stream.image().bytes();
        stream
            .prepare_released(&mut voices, &mut slot, || Some(chunk(0x20002, &FIRST)))
            .unwrap();
        stream
            .prepare_released(&mut voices, &mut slot, || Some(chunk(0x6000, &SECOND)))
            .unwrap();
        // Even if the low word clears, the high word still identifies
        // the published chunk and must prevent retirement and replacement.
        slot.word(0x38, 0);
        stream
            .prepare_released(&mut voices, &mut slot, || panic!("pending exists"))
            .unwrap();
        assert_eq!(slot.read_word(0x37), 1);
        assert_eq!(stream.queue.published.as_ref().unwrap().bytes(), &FIRST);
        slot.address(0x37, 0);
        stream
            .prepare_released(&mut voices, &mut slot, || panic!("lost pending"))
            .unwrap();
        assert_eq!(slot.read_word(0x38), 0x3000);
        assert_eq!(stream.queue.current.bytes(), &FIRST);
        assert_eq!(stream.queue.published.as_ref().unwrap().bytes(), &SECOND);
        slot.address(0x37, 0);
        slot.word(0x26, slot.read_word(0x26) | 0x40);
        assert!(
            stream
                .prepare_released(&mut voices, &mut slot, || panic!("completed"))
                .unwrap()
        );
        assert_eq!(stream.queue.current.bytes(), &SECOND);
        assert!(stream.queue.published.is_none());
        assert!(!voices.voice(0).unwrap().running);
        assert_eq!(stream.image().bytes(), &frozen);
    }

    #[test]
    fn bad_refill_preserves_image_and_retries() {
        let mut voices = Voices::new(Output::Wii48);
        voices.allocate().unwrap();
        voices.configure(0, config(48000)).unwrap();
        voices.start(0, false).unwrap();
        let mut stream = voices.stream(0, Location::Wii(0x4000), None).unwrap();
        let before = *stream.image().bytes();
        for address in [0, 0x4001, 0x017ffffe] {
            assert_eq!(
                stream.prepare(&mut voices, || Some(pcm(address))),
                Err(Error::InvalidBuffer)
            );
            assert_eq!(stream.image().bytes(), &before);
        }
        stream.prepare(&mut voices, || Some(pcm(0x6000))).unwrap();
        assert!(stream.queue.published.is_some());
    }

    #[test]
    fn released_loop_exits_in_place_and_publishes_first_refill() {
        static LOOP: [u8; 8] = [1; 8];
        static NEXT: [u8; 8] = [2; 8];
        let mut voices = Voices::new(Output::Wii48);
        voices.allocate().unwrap();
        voices
            .configure(
                0,
                crate::Config {
                    samples: Samples::new(&LOOP, Format::Mono16Be, 4).unwrap(),
                    loop_region: Some((1, 3)),
                    ..config(48000)
                },
            )
            .unwrap();
        voices.start(0, false).unwrap();
        let mut stream = voices.stream(0, Location::Wii(0x4000), None).unwrap();
        let mut slot = ParameterBlock([0; 128]);
        stream.install(&mut slot).unwrap();
        stream
            .prepare_released(&mut voices, &mut slot, || panic!("refill during loop"))
            .unwrap();
        assert_eq!(slot.read_word(FLAGS_WORD) & (LOOPED | STREAMING), LOOPED);
        assert_eq!(slot.read_word(0x30), 0x2002);
        slot.address(0x31, 0x2001);

        voices.stop_looping(0).unwrap();
        let before = *slot.bytes();
        assert_eq!(
            stream.prepare_released(&mut voices, &mut slot, || Some(pcm(0x4001))),
            Err(Error::InvalidBuffer)
        );
        assert_eq!(slot.bytes(), &before);
        assert!(voices.voice(0).unwrap().loop_exit_pending);
        stream
            .prepare_released(&mut voices, &mut slot, || {
                Some(Chunk {
                    samples: Samples::new(&NEXT, Format::Mono16Be, 4).unwrap(),
                    ..pcm(0x6000)
                })
            })
            .unwrap();
        assert_eq!(slot.read_word(FLAGS_WORD) & (LOOPED | STREAMING), STREAMING);
        assert_eq!(slot.read_word(0x30), 0x2003);
        assert_eq!(slot.read_word(0x32), 0x2001);
        assert_eq!(slot.read_word(0x38), 0x3000);
        assert_eq!(slot.read_word(0x3a), 0x3003);
        assert_eq!(slot.read_word(0x3c), 0x3000);
        assert_eq!(stream.queue.current.bytes(), &LOOP);
        assert_eq!(stream.queue.published.unwrap().bytes(), &NEXT);
        slot.address(NEXT_BASE_WORD, 0);
        stream
            .prepare_released(&mut voices, &mut slot, || None)
            .unwrap();
        assert_eq!(stream.queue.current.bytes(), &NEXT);
        assert!(stream.queue.published.is_none());
    }

    #[test]
    fn released_adpcm_loop_clears_overlay_without_touching_decoder_history() {
        let mut voices = Voices::new(Output::Wii48);
        voices.allocate().unwrap();
        voices
            .configure(
                0,
                crate::Config {
                    samples: Samples::new(&[0; 16], Format::Adpcm, 20).unwrap(),
                    loop_region: Some((2, 10)),
                    ..config(48000)
                },
            )
            .unwrap();
        voices.start(0, false).unwrap();
        let codec = Adpcm {
            coefficients: [0; 16],
            initial: History {
                predictor_scale: 1,
                previous: [2, 3],
            },
            loop_history: Some(History {
                predictor_scale: 4,
                previous: [5, 6],
            }),
            gain: 0,
        };
        let mut stream = voices
            .stream(0, Location::Wii(0x4000), Some(&codec))
            .unwrap();
        let mut slot = ParameterBlock([0; 128]);
        stream.install(&mut slot).unwrap();
        stream
            .prepare_released(&mut voices, &mut slot, || panic!("loop"))
            .unwrap();
        slot.address(0x31, 0x8006);
        slot.word(0x33, 7);
        slot.word(0x34, 8);
        slot.word(0x35, 9);
        voices.stop_looping(0).unwrap();
        stream
            .prepare_released(&mut voices, &mut slot, || None)
            .unwrap();
        assert_eq!(slot.read_word(FLAGS_WORD) & (LOOPED | STREAMING), STREAMING);
        assert_eq!(slot.read_word(0x30), 0x8017);
        assert_eq!(&slot.bytes()[98..108], &[0, 0, 0x80, 6, 0, 7, 0, 8, 0, 9]);
        assert_eq!(&slot.bytes()[110..], &[0; 18]);
    }

    #[test]
    fn adpcm_refill_uses_decoder_history_and_skips_header() {
        let mut voices = Voices::new(Output::GameCube48);
        voices.allocate().unwrap();
        let unguarded = Samples::new(&[0; 8], Format::Adpcm, 14).unwrap();
        let guarded = Samples::new(&[0; 16], Format::Adpcm, 14).unwrap();
        voices
            .configure(
                0,
                crate::Config {
                    samples: unguarded,
                    ..config(48000)
                },
            )
            .unwrap();
        let history = History {
            predictor_scale: 5,
            previous: [-1, 3],
        };
        let codec = Adpcm {
            coefficients: [0; 16],
            initial: history,
            loop_history: None,
            gain: 0,
        };
        let aram = |address| Location::GameCube {
            address,
            base: 0x4000,
            limit: 0x5000,
        };
        assert!(matches!(
            voices.stream(0, aram(0x4000), Some(&codec)),
            Err(Error::InvalidBuffer)
        ));
        voices
            .configure(
                0,
                crate::Config {
                    samples: guarded,
                    ..config(48000)
                },
            )
            .unwrap();
        voices.start(0, false).unwrap();
        let mut stream = voices.stream(0, aram(0x4000), Some(&codec)).unwrap();
        let before = *stream.image().bytes();
        for chunk in [
            Chunk {
                samples: unguarded,
                location: aram(0x4ff0),
                history: Some(history),
            },
            Chunk {
                samples: guarded,
                location: aram(0x4ff8),
                history: Some(history),
            },
            Chunk {
                samples: guarded,
                location: aram(0x4ff0),
                history: None,
            },
        ] {
            assert_eq!(
                stream.prepare(&mut voices, || Some(chunk)),
                Err(Error::InvalidBuffer)
            );
            assert_eq!(*stream.image().bytes(), before);
        }
        stream
            .prepare(&mut voices, || {
                Some(Chunk {
                    samples: guarded,
                    location: aram(0x4ff0),
                    history: Some(history),
                })
            })
            .unwrap();
        assert_eq!(
            &stream.image().bytes()[110..],
            &[
                0, 0, 0x9f, 0xe0, 0, 0, 0x9f, 0xef, 0, 0, 0x9f, 0xe2, 0, 5, 255, 255, 0, 3
            ]
        );
    }
}
