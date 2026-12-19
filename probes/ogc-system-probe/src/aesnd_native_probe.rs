//! Native AESND probe: validate DSP-produced RAM samples and callback lifecycle.
use crate::probe_support::{self, ProbeLogger};
use aesnd_sys as snd;
use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, Ordering};

// Compile the same private cycle implementation used by the AESND backend.
#[path = "../../../crates/media/aesnd-sys/src/process_cycle.rs"]
mod process_cycle;
#[path = "../../../crates/media/aesnd-sys/src/process_cycle_vectors.rs"]
mod process_cycle_vectors;

#[repr(align(32))]
struct Input([u8; 4608]);
const fn input() -> [u8; 4608] {
    let mut data = [0; 4608];
    let mut index = 0;
    while index < data.len() {
        data[index] = 0x10;
        index += 2;
    }
    data
}
static INPUT: Input = Input(input());
const fn negative_input() -> [u8; 4608] {
    let mut data = [0; 4608];
    let mut index = 0;
    while index < data.len() {
        data[index] = 0xf0;
        index += 2;
    }
    data
}
static NEGATIVE: Input = Input(negative_input());
#[repr(align(32))]
struct LongInput([u8; 16_384]);
const fn long_input() -> [u8; 16_384] {
    let mut data = [0; 16_384];
    let mut index = 0;
    while index < data.len() {
        data[index] = 0x10;
        index += 2;
    }
    data
}
static LONG_INPUT: LongInput = LongInput(long_input());
static AUDIO_CALLS: AtomicU32 = AtomicU32::new(0);
static MATCHED_BUFFERS: AtomicU32 = AtomicU32::new(0);
static REPLACED_BUFFERS: AtomicU32 = AtomicU32::new(0);
static SILENT_BUFFERS: AtomicU32 = AtomicU32::new(0);
static RUNNING_CALLS: AtomicU32 = AtomicU32::new(0);
static STALE_DSP_METRICS: AtomicU32 = AtomicU32::new(0);
static AUDIO_CALLBACK_DSP_TIME: AtomicU32 = AtomicU32::new(0);
static RUNNING_AFTER_MEASURED_AUDIO: AtomicU32 = AtomicU32::new(0);
static STREAM_CALLS: AtomicU32 = AtomicU32::new(0);
static INVALID_BUFFER: AtomicU32 = AtomicU32::new(0);
static OUTPUT_EVIDENCE: crate::aesnd_output_evidence::OutputEvidence =
    crate::aesnd_output_evidence::OutputEvidence::new();

unsafe extern "C" fn audio(ptr: *mut c_void, len: u32, _arg: *mut c_void) {
    AUDIO_CALLS.fetch_add(1, Ordering::Relaxed);
    AUDIO_CALLBACK_DSP_TIME.store(snd::get_dsp_process_time(), Ordering::Relaxed);
    if ptr.is_null() || len != 384 {
        INVALID_BUFFER.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // The callback receives the actual AI/DSP output buffer. No mixer model or
    // replacement hardware path supplies these bytes.
    let bytes = unsafe { core::slice::from_raw_parts(ptr.cast::<u8>(), len as usize) };
    OUTPUT_EVIDENCE.observe(bytes);
    if bytes.iter().all(|byte| *byte == 0) {
        SILENT_BUFFERS.fetch_add(1, Ordering::Relaxed);
    }
    if crate::aesnd_output_evidence::matches_pcm(
        bytes,
        &crate::aesnd_output_evidence::INITIAL_FRAME,
    ) {
        MATCHED_BUFFERS.fetch_add(1, Ordering::Relaxed);
    }
    if crate::aesnd_output_evidence::matches_pcm(
        bytes,
        &crate::aesnd_output_evidence::REPLACEMENT_FRAME,
    ) {
        REPLACED_BUFFERS.fetch_add(1, Ordering::Relaxed);
    }
}
unsafe extern "C" fn voice(pb: *mut snd::Aesndpb, event: u32, _arg: *mut c_void) {
    if event == snd::VOICE_STATE_RUNNING {
        RUNNING_CALLS.fetch_add(1, Ordering::Relaxed);
        if AUDIO_CALLBACK_DSP_TIME.load(Ordering::Relaxed) != 0 {
            RUNNING_AFTER_MEASURED_AUDIO.fetch_add(1, Ordering::Relaxed);
        }
        if snd::get_dsp_process_time() != 0 || snd::get_dsp_process_usage() != 0.0 {
            STALE_DSP_METRICS.fetch_add(1, Ordering::Relaxed);
        }
        // C callbacks receive the command pointer. These setters must accept it.
        snd::set_voice_volume(pb, 0x80, 0x40);
    }
}

fn frames(count: u32) {
    for _ in 0..count {
        probe_support::wait_vsync();
    }
}

fn dsp_metrics() -> (u32, u32) {
    (
        snd::get_dsp_process_time(),
        snd::get_dsp_process_usage().to_bits(),
    )
}

pub fn run(logger: &mut ProbeLogger) {
    logger.section("NATIVE AESND DSP PROBE");
    probe_process_cycle(logger);
    probe_process_metrics(logger);
    let mut previous_metrics = None;
    for pass in 0..2 {
        OUTPUT_EVIDENCE.reset();
        AUDIO_CALLS.store(0, Ordering::Release);
        MATCHED_BUFFERS.store(0, Ordering::Release);
        RUNNING_CALLS.store(0, Ordering::Release);
        STALE_DSP_METRICS.store(0, Ordering::Release);
        AUDIO_CALLBACK_DSP_TIME.store(0, Ordering::Release);
        RUNNING_AFTER_MEASURED_AUDIO.store(0, Ordering::Release);
        INVALID_BUFFER.store(0, Ordering::Release);
        logger.report_step(&alloc::format!("AESND native pass {pass}: initialize DSP"));
        if let Some(expected) = previous_metrics {
            // Sample before the first eligible DMA callback can clear the
            // interval. Restore delivery before waiting for DSP or DMA IRQs.
            let irq = ogc_irq::irq_disable();
            snd::init();
            snd::pause(1);
            let actual = dsp_metrics();
            ogc_irq::irq_restore(irq);
            logger.record_with_detail(
                "reinit preserves completed DSP metrics before DMA",
                actual == expected,
                &alloc::format!("actual={actual:?} expected={expected:?}"),
            );
        } else {
            snd::init();
        }
        let previous =
            unsafe { snd::register_audio_callback_with_arg(Some(audio), core::ptr::null_mut()) };
        logger.record("fresh native AESND audio callback slot", previous.is_none());
        if let Some(expected) = previous_metrics {
            frames(4);
            let callbacks = AUDIO_CALLS.load(Ordering::Acquire);
            let observed = AUDIO_CALLBACK_DSP_TIME.load(Ordering::Acquire);
            let paused = dsp_metrics();
            logger.record_with_detail(
                "paused DMA observes and preserves the retained DSP metrics",
                callbacks > 0 && observed == expected.0 && paused == expected,
                &alloc::format!("callbacks={callbacks} observed={observed} actual={paused:?} expected={expected:?}"),
            );
            snd::pause(0);
            frames(4);
            let idle = dsp_metrics();
            logger.record_with_detail(
                "unpaused DMA with no voices clears the retained DSP metrics",
                AUDIO_CALLS.load(Ordering::Acquire) > callbacks && idle == (0, 0),
                &alloc::format!("actual={idle:?}"),
            );
        }
        let pb = unsafe { snd::allocate_voice_with_arg(Some(voice), core::ptr::null_mut()) };
        logger.record("voice allocation", !pb.is_null());
        if pb.is_null() {
            snd::reset();
            return;
        }
        logger.report_step("AESND native: start loop playback and wait 60 frames");
        unsafe {
            snd::play_voice(
                pb,
                snd::VOICE_MONO16,
                INPUT.0.as_ptr().cast(),
                INPUT.0.len() as u32,
                snd::VOICE_FREQ48KHZ as f32,
                0,
                1,
            );
        }
        frames(60);
        let matched = MATCHED_BUFFERS.load(Ordering::Acquire);
        let running = RUNNING_CALLS.load(Ordering::Acquire);
        logger.note(&OUTPUT_EVIDENCE.detail());
        logger.record_with_detail(
            "DSP RAM samples match left 2048 and right 1024",
            matched >= 10,
            &alloc::format!("pass={pass} matched_buffers={matched}; required>=10"),
        );
        logger.record_with_detail(
            "running and audio callbacks complete",
            running >= 10 && AUDIO_CALLS.load(Ordering::Acquire) >= 10,
            &alloc::format!(
                "running={running} audio={}; each required>=10",
                AUDIO_CALLS.load(Ordering::Acquire)
            ),
        );
        logger.record_with_detail(
            "callback buffer contract",
            INVALID_BUFFER.load(Ordering::Acquire) == 0,
            &alloc::format!(
                "invalid_buffers={}; required=0",
                INVALID_BUFFER.load(Ordering::Acquire)
            ),
        );
        logger.report_step("AESND native: pause and check callback completion");
        snd::pause(1);
        frames(4); // Allow the already-dispatched DSP pass to complete.
        let completed = dsp_metrics();
        let time = completed.0;
        let before = RUNNING_CALLS.load(Ordering::Acquire);
        frames(4);
        logger.record(
            "pause stops new voice dispatch",
            RUNNING_CALLS.load(Ordering::Acquire) == before,
        );
        logger.record(
            "pause preserves completed DSP metric",
            time > 0 && snd::get_dsp_process_time() == time,
        );
        logger.record(
            "DSP metrics clear between the audio and first voice callbacks",
            RUNNING_AFTER_MEASURED_AUDIO.load(Ordering::Acquire) > 0
                && STALE_DSP_METRICS.load(Ordering::Acquire) == 0,
        );
        logger.record(
            "DSP usage reports the completed interval",
            matches_measured_usage(time, snd::get_dsp_process_usage()),
        );
        logger.report_step("AESND native: stop, free voice, and reset DSP");
        snd::set_voice_stop(pb, 1);
        snd::free_voice(pb);
        snd::reset();
        let callbacks = AUDIO_CALLS.load(Ordering::Acquire);
        frames(4);
        let reset_complete = AUDIO_CALLS.load(Ordering::Acquire) == callbacks
            && ogc_audio::get_dma_enable_flag() == 0;
        logger.record("reset stops DMA callbacks", reset_complete);
        let retained = dsp_metrics();
        logger.record_with_detail(
            "reset preserves the completed DSP metrics",
            completed.0 > 0 && completed.1 != 0 && retained == completed,
            &alloc::format!("actual={retained:?} expected={completed:?}"),
        );
        previous_metrics = Some(completed);
        if !reset_complete {
            logger.note("UNTESTED remaining AESND cases: reset did not stop DMA callbacks");
            return;
        }
        logger.note(&alloc::format!(
            "pass {pass}: buffers={matched} running={running} DSP_us={time}"
        ));
        logger.report_step("AESND native pass complete");
    }
    crate::aesnd_stream_probe::run(logger);
    probe_wrapper_lifecycle(logger);
    probe_owned_playback(logger);
    probe_voice_controls(logger);
    probe_timed_controls(logger);
}

fn probe_timed_controls(logger: &mut ProbeLogger) {
    for backend in [false, true] {
        MATCHED_BUFFERS.store(0, Ordering::Release);
        STREAM_CALLS.store(0, Ordering::Release);
        aesnd::init();
        aesnd::pause(true);
        aesnd::register_audio_callback(Some(wrapper_audio));
        let Some(handle) = aesnd::allocate_voice(Some(wrapper_voice)) else {
            logger.record("timed controls allocation", false);
            aesnd::reset();
            return;
        };
        let raw = handle.as_ptr();
        handle.set_volume(0x80, 0x40);
        // SAFETY: The aligned static buffer outlives playback and reset.
        unsafe {
            handle.play_voice(
                snd::VOICE_MONO16,
                LONG_INPUT.0.as_ptr().cast(),
                LONG_INPUT.0.len() as u32,
                48_000.0,
                0,
                false,
            );
        }
        if backend {
            snd::set_voice_frequency(raw, 24_000.0);
        } else {
            handle.set_frequency(24_000.0);
        }
        aesnd::pause(false);
        frames(15);
        let before = MATCHED_BUFFERS.load(Ordering::Acquire);
        frames(3);
        let frequency = before > 0 && MATCHED_BUFFERS.load(Ordering::Acquire) > before;
        frames(20);
        let ended = MATCHED_BUFFERS.load(Ordering::Acquire);
        frames(6);
        let ended = MATCHED_BUFFERS.load(Ordering::Acquire) == ended;
        logger.record(
            if backend {
                "backend frequency controls playback duration"
            } else {
                "wrapper frequency controls playback duration"
            },
            frequency && ended,
        );
        aesnd::pause(true);
        frames(8);
        MATCHED_BUFFERS.store(0, Ordering::Release);
        // SAFETY: The aligned static buffer outlives playback and reset.
        unsafe {
            handle.play_voice(
                snd::VOICE_MONO16,
                LONG_INPUT.0.as_ptr().cast(),
                LONG_INPUT.0.len() as u32,
                48_000.0,
                0,
                true,
            );
        }
        if backend {
            snd::set_voice_delay(raw, 500);
        } else {
            handle.set_delay(500);
        }
        aesnd::pause(false);
        // Drain the final output buffer from the preceding playback before
        // measuring the delayed voice. A missing delay still produces many
        // matching buffers during the following twelve frames.
        frames(4);
        MATCHED_BUFFERS.store(0, Ordering::Release);
        frames(12);
        let early = MATCHED_BUFFERS.load(Ordering::Acquire);
        frames(40);
        let late = MATCHED_BUFFERS.load(Ordering::Acquire);
        logger.note_u32("delay early matching buffers", early);
        logger.note_u32("delay later matching buffers", late);
        logger.record(
            if backend {
                "backend delay postpones playback"
            } else {
                "wrapper delay postpones playback"
            },
            early == 0 && late >= 10,
        );
        if backend {
            snd::set_voice_loop(raw, 0);
        } else {
            handle.set_loop(false);
        }
        frames(40);
        let count = MATCHED_BUFFERS.load(Ordering::Acquire);
        frames(15);
        let stopped_loop = MATCHED_BUFFERS.load(Ordering::Acquire) == count;
        if backend {
            snd::set_voice_loop(raw, 1);
        } else {
            handle.set_loop(true);
        }
        frames(40);
        logger.record(
            if backend {
                "backend loop changes playback"
            } else {
                "wrapper loop changes playback"
            },
            stopped_loop && MATCHED_BUFFERS.load(Ordering::Acquire) > count,
        );
        if !backend {
            STREAM_CALLS.store(0, Ordering::Release);
            handle.set_stream(true);
            frames(30);
            let notified = STREAM_CALLS.load(Ordering::Acquire) > 0;
            handle.set_stream(false);
            frames(8);
            let count = STREAM_CALLS.load(Ordering::Acquire);
            frames(20);
            logger.record(
                "wrapper stream enables and disables callbacks",
                notified && STREAM_CALLS.load(Ordering::Acquire) == count,
            );
        }
        handle.set_stop(true);
        handle.free();
        aesnd::reset();
        logger.record(
            "timed controls reset",
            ogc_audio::get_dma_enable_flag() == 0,
        );
    }
}

fn probe_voice_controls(logger: &mut ProbeLogger) {
    for backend in [false, true] {
        MATCHED_BUFFERS.store(0, Ordering::Release);
        REPLACED_BUFFERS.store(0, Ordering::Release);
        SILENT_BUFFERS.store(0, Ordering::Release);
        aesnd::init();
        aesnd::register_audio_callback(Some(wrapper_audio));
        let Some(handle) = aesnd::allocate_voice(None) else {
            logger.record("voice controls allocation", false);
            aesnd::reset();
            return;
        };
        let raw = handle.as_ptr();
        handle.set_volume(0x80, 0x40);
        // SAFETY: Both aligned static buffers remain live through reset.
        unsafe {
            handle.play_voice(
                snd::VOICE_MONO16,
                INPUT.0.as_ptr().cast(),
                INPUT.0.len() as u32,
                48_000.0,
                0,
                true,
            );
        }
        frames(20);
        let initial = MATCHED_BUFFERS.load(Ordering::Acquire) >= 10;
        if backend {
            snd::set_voice_mute(raw, 1);
        } else {
            handle.set_mute(true);
        }
        frames(8);
        let before = MATCHED_BUFFERS.load(Ordering::Acquire);
        let silence = SILENT_BUFFERS.load(Ordering::Acquire);
        frames(8);
        let muted = MATCHED_BUFFERS.load(Ordering::Acquire) == before
            && SILENT_BUFFERS.load(Ordering::Acquire) > silence;
        if backend {
            snd::set_voice_mute(raw, 0);
        } else {
            handle.set_mute(false);
        }
        frames(16);
        let resumed = MATCHED_BUFFERS.load(Ordering::Acquire) > before;
        if backend {
            snd::set_voice_format(raw, snd::VOICE_MONO8);
        } else {
            handle.set_format(snd::VOICE_MONO8);
        }
        frames(8);
        let before = MATCHED_BUFFERS.load(Ordering::Acquire);
        frames(8);
        let changed = MATCHED_BUFFERS.load(Ordering::Acquire) == before;
        if backend {
            snd::set_voice_format(raw, snd::VOICE_MONO16);
        } else {
            handle.set_format(snd::VOICE_MONO16);
        }
        frames(16);
        let restored = MATCHED_BUFFERS.load(Ordering::Acquire) > before;
        if !backend {
            // SAFETY: NEGATIVE remains valid until this voice is stopped.
            unsafe {
                handle.set_buffer(NEGATIVE.0.as_ptr().cast(), NEGATIVE.0.len() as u32);
            }
            frames(20);
            logger.record(
                "wrapper voice buffer replacement",
                REPLACED_BUFFERS.load(Ordering::Acquire) >= 10,
            );
        }
        logger.record(
            if backend {
                "backend mute and format"
            } else {
                "wrapper mute and format"
            },
            initial && muted && resumed && changed && restored,
        );
        handle.set_stop(true);
        handle.free();
        aesnd::reset();
        logger.record(
            "voice controls reset",
            ogc_audio::get_dma_enable_flag() == 0,
        );
    }
}

fn probe_process_cycle(logger: &mut ProbeLogger) {
    let mut cycle = process_cycle::ProcessCycle::new();
    let initial = !cycle.is_ready()
        && !cycle.is_active()
        && !cycle.output_requested()
        && !cycle.begin(100)
        && !cycle.complete(100);
    cycle.task_ready();
    let started = cycle.is_ready()
        && cycle.begin(100)
        && cycle.is_active()
        && !cycle.is_ready()
        && !cycle.begin(101)
        && !cycle.complete(200);
    cycle.request_output();
    let completed = cycle.output_requested()
        && cycle.complete(60_850)
        && cycle.is_ready()
        && !cycle.is_active()
        && !cycle.output_requested()
        && cycle.process_time() > 0
        && !cycle.complete(70_000);
    let time = cycle.process_time();
    cycle.task_done();
    let stopped = !cycle.is_ready() && !cycle.is_active() && cycle.process_time() == time;
    cycle.idle();
    logger.record(
        "AESND DSP cycle transitions",
        initial && started && completed && stopped && cycle.process_time() == 0,
    );
}

fn probe_process_metrics(logger: &mut ProbeLogger) {
    for vector in process_cycle_vectors::METRICS {
        let mut cycle = process_cycle::ProcessCycle::new();
        cycle.task_ready();
        let started = cycle.begin(0);
        cycle.request_output();
        let completed = cycle.complete(vector.ticks);
        let time = cycle.process_time();
        let usage_bits = cycle.process_usage().to_bits();
        logger.record_with_detail(
            "AESND DSP timing matches libogc",
            started && completed && time == vector.time && usage_bits == vector.usage_bits,
            &alloc::format!(
                "ticks={} time={time}/{} usage={usage_bits:08x}/{:08x}",
                vector.ticks,
                vector.time,
                vector.usage_bits
            ),
        );
    }
}

// The probe waits only a few frames and pauses dispatch, so a completed
// interval here is nonzero and below the u32 narrowing threshold.
fn matches_measured_usage(time: u32, usage: f32) -> bool {
    let c_usage = (u64::from(time) * 100) as f32 / 2000.0;
    time > 0 && usage.to_bits() == c_usage.to_bits()
}

fn probe_owned_playback(logger: &mut ProbeLogger) {
    logger.section("AESND OWNED PLAYBACK");
    MATCHED_BUFFERS.store(0, Ordering::Release);
    REPLACED_BUFFERS.store(0, Ordering::Release);
    aesnd::init();
    aesnd::register_audio_callback(Some(wrapper_audio));
    let Some(voice) = aesnd::allocate_voice(None) else {
        logger.record("owned playback voice allocation", false);
        aesnd::reset();
        return;
    };
    let raw = voice.as_ptr();
    let mut negative = INPUT.0;
    for byte in negative.iter_mut().step_by(2) {
        *byte = 0xf0;
    }
    let Ok(initial) = aesnd::OwnedAudioBuffer::copy_from_slice(&INPUT.0) else {
        logger.record("owned playback initial buffer", false);
        voice.free();
        aesnd::reset();
        return;
    };
    let Ok(replacement) = aesnd::OwnedAudioBuffer::copy_from_slice(&negative) else {
        logger.record("owned playback replacement buffer", false);
        voice.free();
        aesnd::reset();
        return;
    };
    voice.set_volume(0x80, 0x40);
    let mut playback = voice.play_owned(snd::VOICE_MONO16, initial, 48_000.0, 0, true);
    frames(40);
    let initial_ok = MATCHED_BUFFERS.load(Ordering::Acquire) >= 10
        && playback.voice().as_ptr() == raw
        && playback.buffer().as_bytes() == INPUT.0;
    let old = playback.replace_buffer(replacement);
    frames(40);
    let replacement_ok = old.as_bytes() == INPUT.0
        && playback.buffer().as_bytes() == negative
        && REPLACED_BUFFERS.load(Ordering::Acquire) >= 10;
    let (voice, final_buffer) = playback.into_parts();
    logger.record(
        "owned playback buffer replacement and recovery",
        initial_ok
            && replacement_ok
            && voice.as_ptr() == raw
            && final_buffer.as_bytes() == negative,
    );
    voice.free();
    aesnd::reset();
    logger.record(
        "owned playback reset stops DMA",
        ogc_audio::get_dma_enable_flag() == 0,
    );
}

unsafe extern "C" fn wrapper_audio(ptr: *mut c_void, len: u32) {
    unsafe { audio(ptr, len, core::ptr::null_mut()) };
}

unsafe extern "C" fn wrapper_audio_with_arg(ptr: *mut c_void, len: u32, _arg: *mut c_void) {
    unsafe { wrapper_audio(ptr, len) };
}

unsafe extern "C" fn wrapper_voice(_pb: *mut snd::Aesndpb, event: u32) {
    if event == snd::VOICE_STATE_RUNNING {
        RUNNING_CALLS.fetch_add(1, Ordering::Relaxed);
    }
    if event == snd::VOICE_STATE_STREAM {
        STREAM_CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe extern "C" fn wrapper_voice_with_arg(pb: *mut snd::Aesndpb, event: u32, _arg: *mut c_void) {
    unsafe { wrapper_voice(pb, event) };
}

fn probe_wrapper_lifecycle(logger: &mut ProbeLogger) {
    logger.section("AESND WRAPPER LIFECYCLE");
    MATCHED_BUFFERS.store(0, Ordering::Release);
    RUNNING_CALLS.store(0, Ordering::Release);
    AUDIO_CALLS.store(0, Ordering::Release);
    INVALID_BUFFER.store(0, Ordering::Release);
    aesnd::init();
    let previous_audio = aesnd::register_audio_callback(Some(wrapper_audio));
    // SAFETY: The callback pointer returned across forms is inspected only for
    // identity. It is not called through the temporary, mismatched type.
    let legacy_audio_as_arg = unsafe {
        snd::register_audio_callback_with_arg(Some(wrapper_audio_with_arg), core::ptr::null_mut())
    };
    let legacy_audio_round_trip = unsafe {
        core::mem::transmute::<snd::AesndAudioCallbackArg, snd::AesndAudioCallback>(
            legacy_audio_as_arg,
        )
    };
    let arg_audio_as_legacy = snd::register_audio_callback(Some(wrapper_audio));
    // SAFETY: As above, inspect the returned function pointer only.
    let arg_audio_round_trip = unsafe {
        core::mem::transmute::<snd::AesndAudioCallback, snd::AesndAudioCallbackArg>(
            arg_audio_as_legacy,
        )
    };
    let Some(handle) = aesnd::allocate_voice(None) else {
        logger.record("wrapper voice allocation", false);
        aesnd::reset();
        return;
    };
    let raw = handle.into_raw();
    // SAFETY: The allocated voice remains owned by this probe.
    let handle = unsafe { aesnd::VoiceHandle::from_raw(raw) };
    let first = handle.register_voice_callback(Some(wrapper_voice));
    // SAFETY: `raw` is a live allocated voice; the returned pointer is only
    // converted back for identity checks and is not called through that type.
    let legacy_voice_as_arg = unsafe {
        snd::register_voice_callback_with_arg(
            raw,
            Some(wrapper_voice_with_arg),
            core::ptr::null_mut(),
        )
    };
    let legacy_voice_round_trip = unsafe {
        core::mem::transmute::<snd::AesndVoiceCallbackArg, snd::AesndVoiceCallback>(
            legacy_voice_as_arg,
        )
    };
    let arg_voice_as_legacy = snd::register_voice_callback(raw, Some(wrapper_voice));
    // SAFETY: As above, inspect the returned function pointer only.
    let arg_voice_round_trip = unsafe {
        core::mem::transmute::<snd::AesndVoiceCallback, snd::AesndVoiceCallbackArg>(
            arg_voice_as_legacy,
        )
    };
    let second = aesnd::register_voice_callback(&handle, Some(wrapper_voice));
    let backend_voice = snd::register_voice_callback(raw, Some(wrapper_voice));
    logger.record(
        "AESND callback registration returns prior callback across forms",
        legacy_audio_round_trip.map(|callback| callback as *const () as usize)
            == Some(wrapper_audio as *const () as usize)
            && arg_audio_round_trip.map(|callback| callback as usize)
                == Some(wrapper_audio_with_arg as *const () as usize)
            && legacy_voice_round_trip.map(|callback| callback as usize)
                == Some(wrapper_voice as *const () as usize)
            && arg_voice_round_trip.map(|callback| callback as usize)
                == Some(wrapper_voice_with_arg as *const () as usize),
    );
    handle.set_volume(0x80, 0x40);
    // SAFETY: INPUT is aligned static storage and remains live through reset.
    unsafe {
        handle.play_voice(
            snd::VOICE_MONO16,
            INPUT.0.as_ptr().cast(),
            INPUT.0.len() as u32,
            48_000.0,
            0,
            true,
        )
    };
    frames(60);
    logger.record(
        "wrapper callbacks and DSP samples",
        previous_audio.is_none()
            && first.is_none()
            && second.is_some()
            && backend_voice.is_some()
            && MATCHED_BUFFERS.load(Ordering::Acquire) >= 10
            && RUNNING_CALLS.load(Ordering::Acquire) >= 10
            && INVALID_BUFFER.load(Ordering::Acquire) == 0,
    );
    aesnd::pause(true);
    frames(4);
    let time = aesnd::get_dsp_process_time();
    logger.record(
        "wrapper DSP usage",
        matches_measured_usage(time, aesnd::get_dsp_process_usage()),
    );
    let backend_audio = snd::register_audio_callback(Some(wrapper_audio));
    aesnd::pause(false);
    frames(6);
    handle.set_stop(true);
    frames(6);
    let stopped = RUNNING_CALLS.load(Ordering::Acquire);
    let audio_before = AUDIO_CALLS.load(Ordering::Acquire);
    frames(6);
    logger.record(
        "wrapper stop ends voice dispatch",
        backend_audio.is_some()
            && stopped >= 10
            && RUNNING_CALLS.load(Ordering::Acquire) == stopped
            && AUDIO_CALLS.load(Ordering::Acquire) > audio_before,
    );
    handle.free();
    let replacement = aesnd::allocate_voice(None);
    logger.record(
        "wrapper free returns voice slot",
        replacement
            .as_ref()
            .is_some_and(|voice| voice.as_ptr() == raw),
    );
    if let Some(voice) = replacement {
        aesnd::free_voice(voice);
    }
    let third = aesnd::allocate_voice(None);
    logger.record(
        "wrapper free function returns voice slot",
        third.as_ref().is_some_and(|voice| voice.as_ptr() == raw),
    );
    if let Some(voice) = third {
        voice.free();
    }
    let direct = snd::allocate_voice(None);
    logger.record("backend free slot reused", direct == raw);
    snd::free_voice(direct);
    aesnd::reset();
    logger.record(
        "wrapper reset stops DMA",
        ogc_audio::get_dma_enable_flag() == 0,
    );
}
