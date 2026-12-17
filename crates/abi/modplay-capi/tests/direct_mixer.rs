use modplay_capi::{MixError, Mod, mix_mono_16bit, mix_stereo_16bit};

fn fixture(sample: &mut [i8], increment: &mut [u32; 1]) -> Mod {
    // SAFETY: Mod is a repr(C) record. Zero is valid for every field,
    // including nullable pointers and the optional callback.
    let mut module = unsafe { core::mem::zeroed::<Mod>() };
    module.loaded = 1;
    module.set = 1;
    module.freq = 48_000;
    module.num_voices = 1;
    module.num_channels = 1;
    module.musicvolume = 64;
    module.sfxvolume = 64;
    module.channel_active[0] = 1;
    module.volume[0] = 64;
    module.inctab = increment.as_mut_ptr();
    module.instrument[0].data = sample.as_mut_ptr();
    module.instrument[0].length = sample.len() as u32;
    module.instrument[0].loop_end = sample.len() as u32;
    module.instrument[0].finetune = 8;
    module
}

pub fn rejection_and_zero() {
    let mut sample = [8];
    let mut increment = [4 << 16]; // 48 kHz branch divides the entry by four.
    let mut module = fixture(&mut sample, &mut increment);
    let mut output = [0x33cc; 3];
    // SAFETY: The fixture's live sample and increment table remain in scope.
    // No other playback engine accesses the module; output is distinct.
    unsafe {
        assert_eq!(
            mix_mono_16bit(&mut module, &mut output, 4),
            Err(MixError::OutputTooShort)
        );
        assert_eq!(
            mix_stereo_16bit(&mut module, &mut output, 2),
            Err(MixError::OutputTooShort)
        );
        assert_eq!(
            mix_stereo_16bit(&mut module, &mut output, usize::MAX),
            Err(MixError::FrameCountTooLarge)
        );
        assert_eq!(mix_stereo_16bit(&mut module, &mut output, 0), Ok(0));
    }
    assert_eq!(output, [0x33cc; 3]);
    assert_eq!(module.playpos[0], 0);
    assert_eq!(module.channel_active[0], 1);
}

pub fn looping_mono() {
    let mut sample = [8, 16, 24, 32];
    let mut increment = [4 << 16];
    let mut module = fixture(&mut sample, &mut increment);
    module.instrument[0].loop_start = 1;
    module.instrument[0].loop_end = 3;
    module.instrument[0].loop_length = 2;
    module.instrument[0].looped = 1;
    module.playpos[0] = 1 << 16;
    module.songpos = 7;
    let mut guard = [0x33cc; 21];
    // SAFETY: The initialized voice stays inside its live [1, 3) loop.
    assert_eq!(
        unsafe { mix_mono_16bit(&mut module, &mut guard[1..], 17) },
        Ok(17)
    );
    assert_eq!(guard[0], 0x33cc);
    assert_eq!(
        &guard[1..18],
        &[
            16, 24, 16, 24, 16, 24, 16, 24, 16, 24, 16, 24, 16, 24, 16, 24, 16
        ]
    );
    assert_eq!(guard[18..], [0x33cc; 3]);
    assert_eq!(module.playpos[0], 2 << 16);
    assert_eq!(module.channel_active[0], 1);
    assert_eq!(module.songpos, 7);
}

pub fn stereo_routing() {
    let mut first = [8];
    let mut second = [12];
    let mut increment = [4 << 16];
    let mut module = fixture(&mut first, &mut increment);
    module.num_channels = 2;
    module.channel_active[1] = 1;
    module.instnum[1] = 1;
    module.volume[1] = 64;
    module.sfxvolume = 32;
    module.instrument[0].loop_length = 1;
    module.instrument[0].looped = 1;
    module.instrument[1].data = second.as_mut_ptr();
    module.instrument[1].length = 1;
    module.instrument[1].finetune = 8;
    module.instrument[1].loop_end = 1;
    module.instrument[1].loop_length = 1;
    module.instrument[1].looped = 1;
    let mut guard = [0x33cc; 13];
    // SAFETY: Both live one-sample loops remain in-bounds and output is distinct.
    assert_eq!(
        unsafe { mix_stereo_16bit(&mut module, &mut guard[1..], 5) },
        Ok(5)
    );
    assert_eq!(guard[0], 0x33cc);
    assert_eq!(&guard[1..11], &[16, 12, 16, 12, 16, 12, 16, 12, 16, 12]);
    assert_eq!(guard[11..], [0x33cc; 2]);
    assert_eq!(module.playpos[..2], [0, 0]);
    assert_eq!(module.channel_active[..2], [1, 1]);
}

pub fn nonloop_stops_without_tail_replay() {
    for stereo in [false, true] {
        let mut sample = [8];
        let mut increment = [4 << 16];
        let mut module = fixture(&mut sample, &mut increment);
        let mut guard = [0x33cc; 21];
        let (frames, words, first) = if stereo { (5, 10, 16) } else { (17, 17, 8) };
        // SAFETY: The live one-sample voice stops at its first valid boundary.
        let result = unsafe {
            if stereo {
                mix_stereo_16bit(&mut module, &mut guard[1..], frames)
            } else {
                mix_mono_16bit(&mut module, &mut guard[1..], frames)
            }
        };
        assert_eq!(result, Ok(frames));
        assert_eq!(&guard[..2], &[0x33cc, first]);
        assert!(guard[2..=words].iter().all(|&v| v == 0));
        assert!(guard[words + 1..].iter().all(|&v| v == 0x33cc));
        assert_eq!(module.channel_active[0], 0);
        assert_eq!(module.playpos[0], 0);
    }
}

#[test]
fn direct_mixer_checks_capacity_and_mixes_valid_single_frame() {
    let mut sample = [8];
    let mut increment = [4 << 16];
    let mut mono = fixture(&mut sample, &mut increment);
    let mut destination = [0x33cc; 4];
    // SAFETY: Both calls use valid initialized state and distinct output.
    assert_eq!(
        unsafe { mix_mono_16bit(&mut mono, &mut destination, 1) },
        Ok(1)
    );
    assert_eq!(destination, [8, 0x33cc, 0x33cc, 0x33cc]);
    let mut stereo = fixture(&mut sample, &mut increment);
    assert_eq!(
        unsafe { mix_stereo_16bit(&mut stereo, &mut destination[1..], 1) },
        Ok(1)
    );
    assert_eq!(destination, [8, 16, 0, 0x33cc]);
    rejection_and_zero();
}
#[test]
fn direct_mono_mixes_loop_and_preserves_guards() {
    looping_mono();
}
#[test]
fn direct_stereo_routes_music_and_sfx_and_preserves_guards() {
    stereo_routing();
}
#[test]
fn direct_nonloop_stops_at_terminal_sample() {
    nonloop_stops_without_tail_replay();
}
