// Tests for the altered Rust port. See LICENSE.md and README.md.
use super::*;

#[test]
fn numeric_error_messages_preserve_original_status_codes() {
    const EXPECTED: [&str; 14] = [
        "OK",
        "Library not initialized",
        "Invalid value(s) used to initialize a voice",
        "Invalid value input into a function",
        "Invalid samplerate used for voice initialization or resulting from pitch",
        "Invalid memory location given",
        "No available voices to allocate",
        "This voice id has not yet been allocated",
        "This voice has not been setup yet",
        "This voice has not been initialized yet",
        "This function cannot be called while the voice is running",
        "This voice is already linked to another and cannot be linked to a third",
        "This voice is not linked to another and cannot be unlinked",
        "The DSP has stalled, likely due to playing too many resampled voices at once",
    ];
    for (offset, expected) in EXPECTED.into_iter().enumerate() {
        assert_eq!(error_message(-(offset as i32)), expected);
    }
    for unknown in [i32::MIN, -14, 1, i32::MAX] {
        assert_eq!(error_message(unknown), "Unrecognized error code");
    }
}

pub(crate) fn config(rate: u32) -> Config<'static> {
    Config {
        samples: Samples::new(&[0; 8], Format::Mono16Be, 4).unwrap(),
        start: 0,
        loop_region: None,
        rate,
        pitch: 1.0,
        volume: [1.0, -1.0],
    }
}

fn pair() -> Voices<'static> {
    let mut pool = Voices::new(Output::Wii48);
    assert_eq!(pool.allocate(), Ok(0));
    assert_eq!(pool.allocate(), Ok(1));
    pool.link(0, 1).unwrap();
    pool.configure(0, config(48000)).unwrap();
    pool
}

#[test]
fn deferred_erase_holds_slot_and_detaches_peer() {
    let mut pool = pair();
    for i in 2..48 {
        assert_eq!(pool.allocate(), Ok(i));
    }
    pool.deallocate(0).unwrap();
    assert_eq!(pool.voice(1).unwrap().peer, None);
    assert_eq!(pool.start(0, false), Err(Error::Retiring));
    assert_eq!(pool.allocate(), Err(Error::Full));
    assert!(pool.slots[0].unwrap().config.is_some());
    pool.complete_erase(0).unwrap();
    assert_eq!(pool.allocate(), Ok(0));
    assert_eq!(pool.start(0, false), Err(Error::NotConfigured));
    assert!(pool.complete_erase(0).is_err());
}

#[test]
fn linked_start_requires_both_configurations() {
    let mut pool = pair();
    assert_eq!(pool.start(0, false), Err(Error::NotConfigured));
    for i in 0..2 {
        assert!(!pool.voice(i).unwrap().running);
    }
    pool.configure(1, config(96000)).unwrap();
    assert_eq!(pool.start(99, true), Err(Error::Stalled));
    pool.start(1, false).unwrap();
    pool.set_paused(0, true, true).unwrap();
    assert_eq!(pool.set_paused(1, false, true), Err(Error::Stalled));
    for i in 0..2 {
        let v = pool.voice(i).unwrap();
        assert!(v.running && v.paused);
        assert_eq!(pool.configure(i, config(50)), Err(Error::Running));
    }
    pool.set_paused(1, false, false).unwrap();
    pool.stop(0).unwrap();
    pool.unlink(1).unwrap();
    for i in 0..2 {
        let v = pool.voice(i).unwrap();
        assert!(!v.running && !v.paused && v.peer.is_none());
    }
}

#[test]
fn linked_pitch_is_atomic_and_volume_is_local() {
    let mut pool = pair();
    pool.configure(1, config(96000)).unwrap();
    for pitch in [2.01, f32::NAN, f32::INFINITY, 0.0] {
        assert_eq!(pool.set_pitch(0, pitch), Err(Error::InvalidRate));
    }
    assert_eq!(
        pool.set_volume(0, [0.0, f32::NAN]),
        Err(Error::InvalidVolume)
    );
    for i in 0..2 {
        assert_eq!(pool.voice(i).unwrap().config.unwrap().pitch, 1.0);
    }
    pool.set_pitch(0, 2.0).unwrap();
    pool.set_volume(0, [-0.5, 0.5]).unwrap();
    for i in 0..2 {
        assert_eq!(pool.voice(i).unwrap().config.unwrap().pitch, 2.0);
    }
    assert_eq!(pool.voice(1).unwrap().config.unwrap().volume, [1.0, -1.0]);
}

#[test]
fn complete_frames_and_checked_spans() {
    use Format::*;
    for (format, count, size) in [
        (Mono8, 2, 2),
        (Stereo8, 2, 4),
        (Mono16Be, 2, 4),
        (Stereo16Be, 2, 8),
        (Adpcm, 14, 8),
        (Adpcm, 15, 16),
    ] {
        let data = [0; 17];
        assert!(Samples::new(&data[..size - 1], format, count).is_err());
        assert_eq!(
            Samples::new(&data, format, count).unwrap().bytes().len(),
            size
        );
        assert!(Samples::new(&data, format, 0).is_err());
        assert!(Samples::new(&data, format, u32::MAX).is_err());
    }
    assert!(Samples::new(&[0; 4], Stereo16Be, (1 << 30) + 1).is_err());
}

#[test]
fn adpcm_guard_spans_preserve_logical_bytes() {
    let mut data = [0x5a; 25];
    data[8] = 0x0c;
    for (count, logical) in [(13, 8), (14, 8), (15, 16), (27, 16), (28, 16)] {
        for extra in [0, 7, 8, 9] {
            let samples = Samples::new(&data[..logical + extra], Format::Adpcm, count).unwrap();
            assert_eq!(samples.bytes(), &data[..logical]);
            let guard = if count.is_multiple_of(14) { 8 } else { 0 };
            let resident = if extra < guard {
                Err(Error::InvalidBuffer)
            } else {
                Ok(&data[..logical + guard])
            };
            assert_eq!(
                samples.resident_bytes(),
                resident,
                "count={count}, extra={extra}"
            );
        }
    }
    let pcm = Samples::new(&data, Format::Mono16Be, 2).unwrap();
    assert_eq!(pcm.resident_bytes(), Ok(&data[..4]));
}

#[test]
fn offsets_and_rate_boundaries() {
    let mut pool = pair();
    for (start, loop_region) in [
        (4, None),
        (0, Some((2, 2))),
        (0, Some((3, 1))),
        (0, Some((0, 5))),
    ] {
        assert_eq!(
            pool.configure(
                0,
                Config {
                    start,
                    loop_region,
                    ..config(50)
                }
            ),
            Err(Error::InvalidBuffer)
        );
    }
    pool.configure(
        0,
        Config {
            start: 3,
            loop_region: Some((0, 4)),
            ..config(50)
        },
    )
    .unwrap();
    for (output, max) in [
        (Output::Wii32, 128000),
        (Output::Wii48, 192000),
        (Output::GameCube32, 128113),
        (Output::GameCube48, 192170),
        (Output::GameCube96, 384341),
    ] {
        assert!(output.check_rate(49, 1.0).is_err());
        assert!(output.check_rate(max, 1.0).is_ok());
        assert!(output.check_rate(max + 1, 1.0).is_err());
    }
}

#[test]
fn pcm_wire_addresses_follow_dsp_word_offsets() {
    use dsp::Location::Wii;
    let mut pool = pair();
    pool.configure(
        0,
        Config {
            samples: Samples::new(&[0; 16], Format::Stereo16Be, 4).unwrap(),
            start: 1,
            loop_region: Some((2, 3)),
            ..config(48000)
        },
    )
    .unwrap();
    let block = pool.pcm_addresses(0, Wii(0x1000_0020)).unwrap();
    let mut expected = [0u8; 128];
    expected[64..72].copy_from_slice(&[0x80, 1, 0x7f, 0xff, 0, 1, 0, 0]);
    expected[76..86].copy_from_slice(&[8, 5, 0, 12, 0, 3, 1, 0xfc, 0x7f, 0xff]);
    expected[89] = 0x0a;
    expected[108] = 8;
    expected[90..102].copy_from_slice(&[8, 0, 0, 16, 8, 0, 0, 21, 8, 0, 0, 18]);
    expected[118..122].copy_from_slice(&[8, 0, 0, 20]);
    assert_eq!(block.bytes(), &expected);
    assert!(pool.pcm_addresses(0, Wii(0x1000_0021)).is_err());
    assert!(pool.pcm_addresses(0, Wii(0x1400_0000 - 12)).is_err());
}

#[test]
fn physical_spans_stay_in_one_memory_bank() {
    use dsp::Location::*;
    let pool = pair();
    for limit in [0x0180_0000, 0x1400_0000] {
        assert!(pool.pcm_addresses(0, Wii(limit - 8)).is_ok());
        assert!(pool.pcm_addresses(0, Wii(limit - 6)).is_err());
    }
    for a in [0, 0x0800_0000, 0x8000_0000, u32::MAX - 1] {
        assert!(pool.pcm_addresses(0, Wii(a)).is_err());
    }
    let aram = |address| GameCube {
        address,
        base: 0x4000,
        limit: 0x5000,
    };
    assert!(pool.pcm_addresses(0, aram(0x4000)).is_err());
    let mut gc = Voices::new(Output::GameCube48);
    gc.allocate().unwrap();
    gc.configure(0, config(48000)).unwrap();
    assert!(gc.pcm_addresses(0, aram(0x4ff8)).is_ok());
    for a in [0x3ffe, 0x4ffa] {
        assert!(gc.pcm_addresses(0, aram(a)).is_err());
    }
    assert!(gc.pcm_addresses(0, Wii(0x4000)).is_err());
}

#[test]
fn adpcm_frame_edges_and_history() {
    use dsp::{Adpcm, History, Location::Wii};
    let mut pool = pair();
    let mut codec = Adpcm {
        coefficients: [-2; 16],
        initial: History {
            predictor_scale: 0x12,
            previous: [-3, 42],
        },
        loop_history: None,
        gain: 0x1234,
    };
    let mut cfg = Config {
        samples: Samples::new(&[0; 16], Format::Adpcm, 15).unwrap(),
        start: 14,
        ..config(48000)
    };
    pool.configure(0, cfg).unwrap();
    let loc = Wii(0x1000);
    let block = pool.adpcm_addresses(0, loc, &codec).unwrap();
    let b = block.bytes();
    assert_eq!(&b[32..64], &[0xff, 0xfe].repeat(16)[..]);
    assert_eq!(&b[90..102], &[0, 0, 32, 0, 0, 0, 32, 18, 0, 0, 32, 18]);
    assert_eq!(&b[102..110], &[0, 18, 255, 253, 0, 42, 18, 52]);
    cfg.start = 0;
    pool.configure(
        0,
        Config {
            samples: Samples::new(&[0; 16], Format::Adpcm, 14).unwrap(),
            ..cfg
        },
    )
    .unwrap();
    let single = pool
        .adpcm_addresses(0, Wii(0x0180_0000 - 16), &codec)
        .unwrap();
    assert_eq!(&single.bytes()[94..98], &[2, 255, 255, 239]);
    cfg.loop_region = Some((1, 14));
    pool.configure(0, cfg).unwrap();
    assert!(pool.adpcm_addresses(0, loc, &codec).is_err());
    codec.loop_history = Some(History {
        predictor_scale: 7,
        previous: [1, -1],
    });
    let block = pool.adpcm_addresses(0, loc, &codec).unwrap();
    assert_eq!(&block.bytes()[94..102], &[0, 0, 32, 15, 0, 0, 32, 2]);
    assert_eq!(&block.bytes()[118..], &[0, 0, 32, 3, 0, 7, 0, 1, 255, 255]);
    assert!(
        pool.adpcm_addresses(0, Wii(0x0180_0000 - 8), &codec)
            .is_err()
    );
}

#[test]
fn adpcm_guard_must_fit_wii_and_gamecube_sample_memory() {
    use dsp::{Adpcm, History, Location};
    let codec = Adpcm {
        coefficients: [0; 16],
        initial: History {
            predictor_scale: 0,
            previous: [0, 0],
        },
        loop_history: None,
        gain: 0,
    };
    for (output, limit) in [
        (Output::Wii48, 0x0180_0000),
        (Output::Wii48, 0x1400_0000),
        (Output::GameCube48, 0x5000),
    ] {
        let location = |address| {
            if matches!(output, Output::GameCube48) {
                Location::GameCube {
                    address,
                    base: 0x4000,
                    limit,
                }
            } else {
                Location::Wii(address)
            }
        };
        let mut pool = Voices::new(output);
        let id = pool.allocate().unwrap();
        let mut cfg = Config {
            samples: Samples::new(&[0; 23], Format::Adpcm, 28).unwrap(),
            ..config(48000)
        };
        pool.configure(id, cfg).unwrap();
        assert!(matches!(
            pool.adpcm_addresses(id, location(limit - 24), &codec),
            Err(Error::InvalidBuffer)
        ));
        cfg.samples = Samples::new(&[0; 24], Format::Adpcm, 28).unwrap();
        pool.configure(id, cfg).unwrap();
        let valid = pool
            .adpcm_addresses(id, location(limit - 24), &codec)
            .unwrap();
        let end = u32::from_be_bytes(valid.bytes()[94..98].try_into().unwrap());
        assert_eq!(end, (limit - 24) * 2 + 31);
        assert!(matches!(
            pool.adpcm_addresses(id, location(limit - 23), &codec),
            Err(Error::InvalidBuffer)
        ));
        cfg.samples = Samples::new(&[0; 16], Format::Adpcm, 27).unwrap();
        pool.configure(id, cfg).unwrap();
        assert!(
            pool.adpcm_addresses(id, location(limit - 16), &codec)
                .is_ok()
        );
    }
}

#[test]
fn initial_controls_cover_downsampling_and_linked_pause() {
    let mut pool = pair();
    pool.configure(1, config(96000)).unwrap();
    pool.set_pitch(0, 2.0).unwrap();
    pool.set_volume(1, [-0.5, 0.5]).unwrap();
    pool.start(0, false).unwrap();
    pool.set_paused(0, true, false).unwrap();
    let image = pool.pcm_addresses(1, dsp::Location::Wii(0x2000)).unwrap();
    let b = image.bytes();
    assert_eq!(&b[64..72], &[0x40, 0, 0xc0, 0, 0, 4, 0, 0]);
    assert_eq!(&b[76..86], &[8, 0xa0, 0, 0, 0, 15, 0, 128, 32, 0]);
}

#[test]
fn unity_window_is_strict() {
    let mut pool = Voices::new(Output::Wii32);
    pool.allocate().unwrap();
    for (rate, relative) in [
        (32124, 65536u32),
        (32125, 65792),
        (31875, 65280),
        (31876, 65536),
    ] {
        pool.configure(0, config(rate)).unwrap();
        let image = pool.pcm_addresses(0, dsp::Location::Wii(0x2000)).unwrap();
        assert_eq!(&image.bytes()[68..72], &relative.to_be_bytes());
    }
}

#[test]
fn live_mix_preserves_addresses_and_state() {
    let mut pool = pair();
    let mut image = pool.pcm_addresses(0, dsp::Location::Wii(0x4000)).unwrap();
    let before = *image.bytes();
    pool.set_volume(0, [0.5, -0.5]).unwrap();
    pool.configure(1, config(48000)).unwrap();
    pool.set_pitch(0, 2.0).unwrap();
    pool.update_mix(0, &mut image).unwrap();
    let bytes = image.bytes();
    assert_eq!(&bytes[64..72], &[0xc0, 0, 0x40, 0, 0, 2, 0, 0]);
    assert_eq!(&bytes[72..78], &before[72..78]);
    assert_eq!(&bytes[78..82], &[0, 8, 0, 7]);
    assert_eq!(&bytes[86..], &before[86..]);
}

#[test]
fn fresh_delays_advance_on_initialization_and_first_request() {
    use Output::*;
    for (output, cycle) in [
        (Wii32, 7500),
        (Wii48, 5000),
        (GameCube32, 7500),
        (GameCube48, 5000),
        (GameCube96, 2500),
    ] {
        for (us, whole, tail) in [
            (0, 0, 0),
            (cycle - 1, 1, 0),
            (cycle, 0, 0),
            (cycle + cycle / 2, 0, 120),
            (cycle * 2, 1, 0),
            (cycle * 2 + cycle / 2, 1, 120),
            (cycle * 3 + cycle / 2, 2, 120),
        ] {
            let mut pool = Voices::new(output);
            pool.allocate().unwrap();
            pool.configure_delayed(0, config(48000), us).unwrap();
            pool.start(0, false).unwrap();
            let loc = match output {
                Wii32 | Wii48 => dsp::Location::Wii(0x4000),
                _ => dsp::Location::GameCube {
                    address: 0x4000,
                    base: 0x4000,
                    limit: 0x5000,
                },
            };
            let mut block = pool.pcm_addresses(0, loc).unwrap();
            for _ in 0..whole {
                assert!(!pool.prepare_cycle(0, &mut block).unwrap());
                assert_eq!(&block.bytes()[74..78], &[0, 0, 8, 0x90]);
            }
            pool.prepare_cycle(0, &mut block).unwrap();
            assert_eq!(&block.bytes()[74..78], &[0, tail, 8, 0x80]);
        }
    }
}

#[test]
fn stopped_voice_keeps_delay_and_paused_voice_counts_down() {
    let mut pool = pair();
    pool.configure_delayed(0, config(48000), u32::MAX).unwrap();
    pool.configure(1, config(48000)).unwrap();
    let mut image = pool.pcm_addresses(0, dsp::Location::Wii(0x4000)).unwrap();
    pool.prepare_cycle(0, &mut image).unwrap();
    assert_eq!(pool.voice(0).unwrap().delay_us, u32::MAX);
    pool.start(0, false).unwrap();
    pool.set_paused(0, true, false).unwrap();
    let mut image = pool.pcm_addresses(0, dsp::Location::Wii(0x4000)).unwrap();
    pool.prepare_cycle(0, &mut image).unwrap();
    assert_eq!(pool.voice(0).unwrap().delay_us, u32::MAX - 10_000);
    assert_eq!(image.bytes()[77], 0xb0);
    pool.prepare_cycle(0, &mut image).unwrap();
    assert_eq!(pool.voice(0).unwrap().delay_us, u32::MAX - 15_000);
    pool.start(0, false).unwrap(); // Already running: resume, do not rearm.
    pool.prepare_cycle(0, &mut image).unwrap();
    assert_eq!(pool.voice(0).unwrap().delay_us, u32::MAX - 20_000);
    pool.set_paused(0, true, false).unwrap();
    pool.stop(0).unwrap();
    pool.prepare_cycle(0, &mut image).unwrap();
    assert_eq!(image.bytes()[77], 0x20);
}

#[test]
fn output_retarget_preserves_running_pair_and_resident_addresses() {
    let mut pool = pair();
    let first = Config {
        start: 1,
        loop_region: Some((1, 3)),
        ..config(48_000)
    };
    pool.configure_delayed(0, first, 21_000).unwrap();
    pool.configure(1, config(64_000)).unwrap();
    pool.start(0, false).unwrap();
    pool.set_paused(1, true, false).unwrap();
    let mut image = pool.pcm_addresses(0, dsp::Location::Wii(0x4000)).unwrap();
    pool.prepare_cycle(0, &mut image).unwrap();
    let before = *image.bytes();

    pool.retarget_output(Output::Wii32).unwrap();
    for (id, peer) in [(0, 1), (1, 0)] {
        let voice = pool.voice(id).unwrap();
        assert_eq!(voice.peer, Some(peer));
        assert!(voice.running && voice.paused && !voice.loop_exit_pending);
    }
    let voice = pool.voice(0).unwrap();
    assert_eq!(voice.delay_us, 11_000);
    let config = voice.config.unwrap();
    assert_eq!(
        config.samples.bytes().as_ptr(),
        first.samples.bytes().as_ptr()
    );
    assert_eq!(config.start, first.start);
    assert_eq!(config.loop_region, first.loop_region);

    pool.prepare_cycle(0, &mut image).unwrap();
    let after = image.bytes();
    assert_eq!(&before[68..72], &0x0001_0000u32.to_be_bytes());
    assert_eq!(&after[68..72], &0x0001_8000u32.to_be_bytes());
    assert_eq!(&after[76..78], &before[76..78]);
    assert_eq!(&after[88..], &before[88..]);
    assert_eq!(pool.voice(0).unwrap().delay_us, 3_500);
}

#[test]
fn output_retarget_rejection_is_atomic_through_retirement() {
    let mut pool = pair();
    pool.configure(1, config(160_000)).unwrap();
    pool.start(0, false).unwrap();
    pool.set_paused(0, true, false).unwrap();
    assert_eq!(pool.retarget_output(Output::Wii32), Err(Error::InvalidRate));
    assert!(matches!(pool.output, Output::Wii48));
    assert!(pool.voice(0).unwrap().running && pool.voice(0).unwrap().paused);
    assert_eq!(pool.voice(1).unwrap().config.unwrap().rate, 160_000);

    pool.deallocate(1).unwrap();
    assert_eq!(pool.retarget_output(Output::Wii32), Err(Error::InvalidRate));
    assert!(matches!(pool.output, Output::Wii48));
    pool.complete_erase(1).unwrap();
    pool.retarget_output(Output::Wii32).unwrap();
    assert!(matches!(pool.output, Output::Wii32));
}

#[test]
fn output_retarget_stays_in_the_original_console_address_domain() {
    let mut gc = Voices::new(Output::GameCube48);
    gc.allocate().unwrap();
    gc.retarget_output(Output::GameCube96).unwrap();
    gc.retarget_output(Output::GameCube32).unwrap();
    assert_eq!(gc.retarget_output(Output::Wii32), Err(Error::InvalidRate));
    assert!(matches!(gc.output, Output::GameCube32));
}
