#!/usr/bin/env python3
"""Compare complete C and Rust banks and check fixed PCM values."""
import argparse
import hashlib
import json
from pathlib import Path
import struct


UNITY_SHA256 = "e8d45958ca7e24c92f38ca94a9f47c4f3b412e1b2ee47b9e46da9300af939edf"
ORACLE = ((-2560, -5120), (-2048, -4096), (-1536, -3072),
          (-1024, -2048), (-512, -1024), (0, 0))
CLIP_LEVELS = (32767, -32768, 8190, -8192, 32767, -32768)
ORDER_INPUT = (30000, -30000, 4096, -4096, 24000, -24000)
VOICE_ORDER = {"order-a": (1, 1, -1), "order-b": (1, -1, 1)}
GAIN_INPUT = (ORDER_INPUT, (28000, -28000, -2048, 2048, 15000, -15000))
# C ansndlib.c uses lrintf(0x7fff * volume). These are the resulting
# Q15 coefficients in DMA order, right then left, indexed by voice slot.
GAIN_Q15 = ((8192, 16384), (24575, 28671))
PROFILES = ("single", "clip", *VOICE_ORDER, "gains", "loop", "loop-exit", "adpcm", "adpcm-end", "adpcm-stream", "adpcm-starve", "adpcm-restart", "adpcm-loop", "adpcm-loop-exit", "adpcm-half-rate", "adpcm-half-rate-end", "pcm-32k", "pcm-96k", "pcm-stereo", "pcm-mono8", "pcm-stereo8", "pcm-delay", "pcm-delay-long", "pcm-pause", "pcm-live-gain")
PLAY_START = 17
LOOP_START = 53
LOOP_END = 226
LOOP_CAPTURE_FRAMES = 720
ADPCM_LOOP_START = 14
ADPCM_LOOP_END = 84
ADPCM_LOOP_MARKERS = {14: 1, 82: -2}
EXIT_SOURCE_FRAMES = 458
EXIT_BANKS = 5
EXIT_FIRST_TAIL = 728
EXIT_FIRST_SILENT = 960
ADPCM_END_LOGICAL_FRAMES = 504
ADPCM_END_BANKS = 4
ADPCM_STARVE_BANKS = 5
ADPCM_RESTART_BANKS = 10
RESTART_B_FRAMES = 336
RESTART_B_GUARD = (2560, 5120)
RESTART_B_ONSET = 1680
RESTART_C_SHA256 = "775e560845eac55d30a7a2b58a2a2ef2495cfe91e0181dd15db64e6f5aa5d3e0"
RESTART_RUST_SHA256 = "a98ff17fd498e2041350c2bc79bb4f304a470629f15640628ea6613ffcc78190"
RESTART_B_CODES = (1, 4, 2, -4, 3, 1, -3, -1, -2, 2, -1, -2, 0, 0)
RESTART_EVENT_KEYS = ("finished_count", "restart_count", "requested_retained",
                      "a_finished_retained", "b_finished_retained", "allocation_count")
ADPCM_STARVE_C_SHA256 = "6897ba67d11bb7fe040113f2f383aa143d0b26411544e501b2eba0e249f9987c"
ADPCM_STARVE_RUST_SHA256 = "98a5185360e18ab8abc7ffc6ed6acbb09ebab9f3399eea50a51da3eec1548dbb"
STARVE_EVENT_KEYS = ("pre_finish_invites", "finished_count", "late_available_flips",
                     "post_finish_invites", "b_offers", "finished_retained")
ADPCM_END_GUARD = (7168, 14336)
ADPCM_END_C_SHA256 = "819a5614ca338cfdf6baab2261fec7d3596b3b56952b55f50b9b03756a981c1c"
ADPCM_STREAM_C_SHA256 = "a7c59d3dca6bfd9001bb87e81f0a5b0999ce1011b7ec1ad202a600e1d6a4f226"
ADPCM_STREAM_RUST_SHA256 = "1c628313bc726323b9b8650e11d3a02b268474760da1dd0bf0bdd7ff9a7722c0"
ADPCM_END_RUST_SHA256 = "8b3d90f23a1f32dc850e6d480c55f2c90191b7dda42f042a2754d30b155656f9"
EXIT_SHA256 = "0f25947fbbd642b2a464892535d7912bf0fafb8808450b8cd277da07f243fefb"


def mix_level(samples_and_gains):
    # C DSP mix_and_resample walks parameter blocks in ascending slots.
    # Each mix reloads and stores the signed, saturated sample. The
    # high word of the fractional product rounds each contribution down.
    mixed = 0
    for sample, gain in samples_and_gains:
        contribution = sample * gain // 0x8000
        mixed = min(32767, max(-32768, mixed + contribution))
    return mixed


def ordered_level(level, signs):
    return mix_level((sign * level, 0x7fff) for sign in signs)


def gain_levels():
    for samples in zip(*GAIN_INPUT):
        yield tuple(mix_level(zip(samples, gains)) for gains in GAIN_Q15)


def ramp_pair(index):
    sample = 16 * (index - 300)
    # Exact Q15 quarter and half gain. The bank stores right then left.
    return sample // 4, sample // 2


def loop_index(frame):
    intro = LOOP_END - PLAY_START
    period = LOOP_END - LOOP_START
    return PLAY_START + frame if frame < intro else LOOP_START + (frame - intro) % period


def loop_levels():
    # The C PCM configuration encodes an inclusive accelerator end as
    # base + LOOP_END - 1. Overflow reloads the loop start.
    return (ramp_pair(loop_index(frame)) for frame in range(LOOP_CAPTURE_FRAMES))


def adpcm_levels(count=720):
    # Each eight-byte block has one predictor/scale header and 14
    # signed sample nibbles. Predictor zero has both coefficients zero
    # in this fixture, so only the signed nibble and scale contribute.
    # Derive the samples from their indices, independently of packing.
    for frame in range(count):
        block, index = divmod(frame, 14)
        code = (5 * index + 3 * block + 1) % 16
        sample = (code - 16 if code >= 8 else code) << (4 + block % 4)
        yield sample // 4, sample // 2


def adpcm_stream_evidence(data, receipt):
    frames = tuple(struct.iter_unpack(">hh", data))
    boundary = ADPCM_END_LOGICAL_FRAMES
    backend = receipt["backend"]
    for frame, pair in enumerate(adpcm_levels(boundary)):
        if frames[frame] != pair:
            raise ValueError(f"{backend}: independent ADPCM stream chunk A differs at frame "
                             f"{frame}: {frames[frame]} != {pair}")
    guard = frames[boundary] == ADPCM_END_GUARD
    if guard and backend != "c":
        raise ValueError("rust: decoded the ADPCM stream guard at frame 504")
    onset = boundary + int(guard)
    # Predictor 1 has taps (0, 2048), no residual. The older seeded
    # history is output unchanged, then the two history words swap roles.
    newer, older = 1024, -2048
    for frame in range(onset, len(frames)):
        pair = older // 4, older // 2
        if frames[frame] != pair:
            raise ValueError(f"{backend}: independent ADPCM stream chunk B differs at frame "
                             f"{frame}: {frames[frame]} != {pair}")
        newer, older = older, newer
    return dict(pcm_sha256=hashlib.sha256(data).hexdigest(),
                logical_chunk_a_frames=boundary, first_chunk_b_frame=onset,
                observed_guard_frame=[boundary, *frames[boundary]] if guard else None,
                chunk_b_frames=len(frames) - onset, refill_offers=receipt["refill_offers"],
                boundary_right_left=[[i, *frames[i]] for i in range(boundary - 1, onset + 3)])


def adpcm_loop_levels():
    # Predictor 1 is (0, 2048). Its older history contributes unchanged;
    # the only nonzero signed residuals are at source frames 14 and 82.
    cursor = 0
    newer, older = 1536, -2048
    for _ in range(LOOP_CAPTURE_FRAMES):
        if cursor == ADPCM_LOOP_END:
            cursor = ADPCM_LOOP_START
            newer, older = -3072, 4096
        sample = older + (ADPCM_LOOP_MARKERS.get(cursor, 0) << 4)
        yield sample // 4, sample // 2
        newer, older = sample, newer
        cursor += 1


def adpcm_loop_exit_evidence(data, receipt):
    # Keep the unmodified first bank and every bank after it. Identify the
    # unambiguous two-sample tail marker, then prove its phase and all PCM.
    frames = list(struct.iter_unpack(">hh", data))
    marker = [(1036, 2072), (-792, -1584)]
    onsets = [i for i in range(len(frames) - 1) if frames[i:i+2] == marker]
    # The marker recurs within block 6; its first occurrence is the onset.
    if not onsets:
        raise ValueError(f"{receipt['backend']}: missing ADPCM loop-exit tail marker")
    onset = onsets[0]
    logical_end = onset + 28
    if (onset < ADPCM_LOOP_END or (onset - ADPCM_LOOP_END) % (ADPCM_LOOP_END - ADPCM_LOOP_START)
            or logical_end >= len(frames) - 240):
        raise ValueError(f"{receipt['backend']}: invalid ADPCM loop-exit tail phase {onset}")
    cursor = 0
    newer, older = 1536, -2048
    tail_residuals = {84: 64, 85: -96, 98: -32, 99: 64}
    for i, got in enumerate(frames[:logical_end]):
        if cursor == ADPCM_LOOP_END and i < onset:
            cursor = ADPCM_LOOP_START
            newer, older = -3072, 4096
        sample = older + (ADPCM_LOOP_MARKERS.get(cursor, 0) << 4) + tail_residuals.get(cursor, 0)
        want = sample // 4, sample // 2
        if got != want:
            raise ValueError(f"{receipt['backend']}: independent ADPCM loop-exit PCM differs at frame {i}: {got} != {want}")
        newer, older = sample, newer
        cursor += 1
    guard = frames[logical_end]
    allowed_guard = ((0, 0), (2560, 5120)) if receipt["backend"] == "c" else ((0, 0),)
    if guard not in allowed_guard:
        raise ValueError(f"{receipt['backend']}: unexpected ADPCM loop-exit boundary sample {guard}")
    if any(pair != (0, 0) for pair in frames[logical_end+1:]):
        raise ValueError(f"{receipt['backend']}: non-silent ADPCM loop-exit after the boundary")
    return dict(pcm_sha256=hashlib.sha256(data).hexdigest(),
                oracle_capture_frames=len(frames), first_tail_frame=onset,
                last_logical_frame=logical_end-1,
                boundary_frame=[logical_end, *guard],
                first_permanent_silent_frame=logical_end + (guard != (0, 0)),
                wrap_frames=list(range(ADPCM_LOOP_END, onset, ADPCM_LOOP_END - ADPCM_LOOP_START)),
                tail_landmarks=[[i, *frames[i]] for i in (onset-1,onset,onset+1,onset+14,onset+15,logical_end-1)],
                command_count=receipt["command_count"], finished_count=receipt["finished_count"],
                raw_trigger_ordinal=receipt["trigger_ordinal"])


def restart_b_levels():
    # Predictor 1 is (0, 2048). The older seeded history contributes
    # unchanged, plus this block's signed, scaled residual.
    newer, older = 1536, -2048
    for frame in range(RESTART_B_FRAMES):
        block, index = divmod(frame, 14)
        sample = older + (RESTART_B_CODES[index] << (4 + block % 4))
        yield sample // 4, sample // 2
        newer, older = sample, newer


def adpcm_restart_evidence(data, receipt):
    frames = tuple(struct.iter_unpack(">hh", data))
    backend = receipt["backend"]
    a_end = ADPCM_END_LOGICAL_FRAMES
    for frame, pair in enumerate(adpcm_levels(a_end)):
        if frames[frame] != pair:
            raise ValueError(f"{backend}: independent ADPCM restart A differs at frame {frame}: "
                             f"{frames[frame]} != {pair}")
    a_guard = backend == "c" and frames[a_end] == ADPCM_END_GUARD
    quiet_start = a_end + int(a_guard)
    onset = next((i for i in range(quiet_start, len(frames)) if frames[i] != (0, 0)), None)
    if onset is None or onset % 240 or onset < receipt["requested_retained"] * 240:
        raise ValueError(f"{backend}: invalid ADPCM restart B onset: frame {onset!r}")
    b_end = onset + RESTART_B_FRAMES
    if b_end >= len(frames) - 240:
        raise ValueError(f"{backend}: incomplete ADPCM restart B or terminal quiet bank")
    for frame, pair in enumerate(restart_b_levels(), onset):
        if frames[frame] != pair:
            raise ValueError(f"{backend}: independent ADPCM restart B differs at frame {frame}: "
                             f"{frames[frame]} != {pair}")
    b_guard = backend == "c" and frames[b_end] == RESTART_B_GUARD
    silence = b_end + int(b_guard)
    for frame, pair in enumerate(frames[silence:], silence):
        if pair != (0, 0):
            raise ValueError(f"{backend}: ADPCM restart emitted after B at frame {frame}: {pair}")
    return dict(pcm_sha256=hashlib.sha256(data).hexdigest(), logical_a_frames=a_end,
                logical_b_frames=RESTART_B_FRAMES, first_b_frame=onset,
                last_a_frame=[a_end-1, *frames[a_end-1]],
                first_b_frames=[[i, *frames[i]] for i in range(onset, onset+4)],
                last_b_frame=[b_end-1, *frames[b_end-1]],
                a_guard_frame=[a_end, *frames[a_end]] if a_guard else None,
                b_guard_frame=[b_end, *frames[b_end]] if b_guard else None,
                quiet_gap_frames=onset-quiet_start, permanent_silence_start=silence,
                events={k: receipt[k] for k in RESTART_EVENT_KEYS})


def adpcm_starve_evidence(data, receipt):
    frames = tuple(struct.iter_unpack(">hh", data))
    boundary = ADPCM_END_LOGICAL_FRAMES
    backend = receipt["backend"]
    guard = backend == "c" and frames[boundary] == ADPCM_END_GUARD
    # Permit observation of the known native count overrun here, not a pass:
    # the raw byte comparison remains authoritative and does not shift PCM.
    zero_frame = boundary + int(guard)
    for frame, pair in enumerate(adpcm_levels(boundary)):
        if frames[frame] != pair:
            raise ValueError(f"{backend}: independent ADPCM starvation A differs at frame "
                             f"{frame}: {frames[frame]} != {pair}")
    for frame, pair in enumerate(frames[zero_frame:], zero_frame):
        if pair != (0, 0):
            raise ValueError(f"{backend}: ADPCM starvation produced audio after A at "
                             f"frame {frame}: {pair}")
    if any(pair != (0, 0) for pair in frames[-480:]):
        raise ValueError(f"{backend}: ADPCM starvation terminal two banks are not silent")
    return dict(pcm_sha256=hashlib.sha256(data).hexdigest(), logical_chunk_a_frames=boundary,
                last_logical_frame=[boundary-1, *frames[boundary-1]],
                observed_guard_frame=[boundary, *frames[boundary]] if guard else None,
                permanent_silence_start=zero_frame, silent_tail_frames=len(frames)-zero_frame,
                events={k: receipt[k] for k in STARVE_EVENT_KEYS})


def adpcm_end_evidence(data, receipt):
    frames = tuple(struct.iter_unpack(">hh", data))
    for frame, (actual, expected) in enumerate(zip(frames, adpcm_levels(ADPCM_END_LOGICAL_FRAMES))):
        if actual != expected:
            raise ValueError(f"{receipt['backend']}: independent ADPCM body differs at frame "
                             f"{frame}: {actual} != {expected}")
    terminal = len(frames) - 240
    if any(pair != (0, 0) for pair in frames[terminal:]):
        raise ValueError(f"{receipt['backend']}: ADPCM terminal bank is not silent")
    after = [(i, *pair) for i, pair in enumerate(frames[ADPCM_END_LOGICAL_FRAMES:],
                                               ADPCM_END_LOGICAL_FRAMES) if pair != (0, 0)]
    return dict(pcm_sha256=hashlib.sha256(data).hexdigest(), logical_frames=ADPCM_END_LOGICAL_FRAMES,
                last_logical_frame=[ADPCM_END_LOGICAL_FRAMES - 1, *frames[ADPCM_END_LOGICAL_FRAMES - 1]],
                first_post_logical_frames=[list(p) for p in frames[ADPCM_END_LOGICAL_FRAMES:
                                                                 ADPCM_END_LOGICAL_FRAMES + 4]],
                post_logical_nonzero_count=len(after), first_post_logical_nonzero=after[:8],
                permanent_silence_start=after[-1][0] + 1 if after else ADPCM_END_LOGICAL_FRAMES,
                finished_count=receipt["finished_count"], finished_retained=receipt["finished_retained"])


def adpcm_half_rate_end_evidence(data, receipt):
    frames = list(struct.iter_unpack(">hh", data))
    # Decoding predictor zero at scale 8 gives signed nibble times 256.
    # These positions are deep enough into all three audible plateaus to
    # avoid the sinc startup/transition taps and final shutdown behavior
    # on both the Wii and the slightly slower GameCube relative step.
    positions = (112, 336, 480)
    points = [[frame, *frames[frame]] for frame in positions]
    max_error = 0
    for frame, code in zip(positions, (6, -5, 3)):
        want = code * 64, code * 128
        error = max(abs(got - expected) for got, expected in zip(frames[frame], want))
        if error > 16:
            raise ValueError(f"{receipt['backend']}: independent half-rate ADPCM end PCM differs at frame {frame}: {frames[frame]} vs {want}")
        max_error = max(max_error, error)
    if any(pair != (0, 0) for pair in frames[-240:]):
        raise ValueError(f"{receipt['backend']}: ADPCM half-rate end terminal bank is not silent")
    last = max(i for i, pair in enumerate(frames) if pair != (0, 0))
    return dict(pcm_sha256=hashlib.sha256(data).hexdigest(), oracle_frames=len(points),
                capture_frames=len(frames), oracle_max_error=max_error,
                settled_right_left=points, last_nonzero_frame=last, permanent_silence_start=last+1,
                end_window=[[i, *frames[i]] for i in range(max(0,last-7),last+3)],
                finished_count=receipt["finished_count"], raw_finished_retained=receipt["finished_retained"])


def exit_landmarks(data):
    frames = tuple(struct.iter_unpack(">hh", data))
    try:
        first_tail = frames.index(ramp_pair(LOOP_END))
    except ValueError as error:
        raise ValueError("missing first frame past the old loop end") from error
    if first_tail != EXIT_FIRST_TAIL:
        raise ValueError(f"first tail frame {first_tail} does not match native frame {EXIT_FIRST_TAIL}")
    if loop_index(first_tail) != LOOP_START:
        raise ValueError(f"tail did not start at a loop boundary: frame {first_tail}")
    first_zero = first_tail + EXIT_SOURCE_FRAMES - LOOP_END
    if first_zero != EXIT_FIRST_SILENT or first_zero > len(frames) - 240:
        raise ValueError("missing complete terminal silent bank")
    levels = (ramp_pair(loop_index(i)) if i < first_tail else
              ramp_pair(LOOP_END + i - first_tail) if i < first_zero else (0, 0)
              for i in range(len(frames)))
    evidence = dict(play_start=[0, *frames[0]], tail_start=[first_tail, *frames[first_tail]],
                    final_sample=[first_zero - 1, *frames[first_zero - 1]],
                    terminal_silence_start=first_zero)
    return levels, evidence


def long_delay_evidence(data, receipt):
    frames = list(struct.iter_unpack(">hh", data))
    onset = next((i for i, (right, _) in enumerate(frames) if right), None)
    if onset is None or onset == 0 or len(frames) - onset < 240:
        raise ValueError(f"{receipt['backend']}: missing delayed right onset or insufficient post-onset PCM: {onset}")
    right_levels = (4096, -2048, 1024, -3072, 1536, -1024)
    for frame, pair in enumerate(frames):
        source = 0 if frame < onset else right_levels[((frame-onset)//120) % len(right_levels)]
        if pair != (source, 4096):
            raise ValueError(f"{receipt['backend']}: PCM delay-long marker or source phase differs at frame {frame}: {pair}")
    return dict(pcm_sha256=hashlib.sha256(data).hexdigest(), oracle_frames=len(frames),
                first_delayed_right_frame=onset, requested_delay_us=receipt["requested_delay_us"],
                leading_silent_callbacks=receipt["leading_silent_callbacks"],
                onset_right_left=[[i, *frames[i]] for i in (onset-1, onset, onset+1, onset+120)])


def pause_evidence(data, receipt):
    frames = list(struct.iter_unpack(">hh", data))
    pause = next((i for i, (right, _) in enumerate(frames) if right == 0), None)
    resume = None if pause is None else next((i for i in range(pause+1, len(frames)) if frames[i][0]), None)
    if pause is None or pause == 0 or resume is None:
        raise ValueError(f"{receipt['backend']}: missing running, paused, or resumed PCM")
    for frame, pair in enumerate(frames):
        if frame < pause:
            ideal_right = 2*frame - 3000
        elif frame < resume:
            ideal_right = 0
        else:
            ideal_right = 2*(frame-resume+pause) - 3000
        if pair != (ideal_right, 4096):
            raise ValueError(f"{receipt['backend']}: independent PCM pause cursor/marker differs at frame {frame}: {pair}")
    return dict(pcm_sha256=hashlib.sha256(data).hexdigest(), oracle_frames=len(frames),
                pause_at_frame=pause, resume_at_frame=resume, resumed_source_cursor=pause,
                paused_output_frames=resume-pause,
                boundaries_right_left=[[i, *frames[i]] for i in (pause-1,pause,resume-1,resume)],
                pause_count=receipt["pause_count"], resume_count=receipt["resume_count"],
                pause_trigger_ordinal=receipt["pause_trigger_ordinal"],
                resume_trigger_ordinal=receipt["resume_trigger_ordinal"],
                leading_silent_callbacks=receipt["leading_silent_callbacks"])


def live_gain_evidence(data, receipt):
    frames = list(struct.iter_unpack(">hh", data))
    first_new = next((i for i, (right, _) in enumerate(frames) if right != 2*i-3000), None)
    if first_new is None or first_new == 0:
        raise ValueError(f"{receipt['backend']}: PCM live gain requires both gain phases")
    for i, pair in enumerate(frames):
        want = (2*i-3000 if i < first_new else 4*i-6000, 4096)
        if pair != want:
            raise ValueError(f"{receipt['backend']}: independent PCM live gain cursor/marker differs at frame {i}: {pair}")
    return dict(pcm_sha256=hashlib.sha256(data).hexdigest(), oracle_frames=len(frames),
                first_new_gain_frame=first_new, source_cursor_at_change=first_new,
                boundary_right_left=[[i, *frames[i]] for i in (first_new-1, first_new)],
                gain_change_count=receipt["gain_change_count"], gain_trigger_ordinal=receipt["gain_trigger_ordinal"],
                leading_silent_callbacks=receipt["leading_silent_callbacks"])


def read_capture(directory, backend):
    receipt = json.loads((directory / "receipt.json").read_text())
    data = (directory / "banks.pcm").read_bytes()
    if not isinstance(receipt, dict):
        raise ValueError(f"{backend}: expected a receipt object")
    if receipt["backend"] != backend or receipt["dsp"] != "LLE interpreter":
        raise ValueError(f"{backend}: wrong capture backend or DSP mode")
    rate = receipt.get("source_rate")
    if type(rate) is not int or rate not in (24000, 32000, 48000, 96000):
        raise ValueError(f"{backend}: missing or unsupported source rate {rate!r}")
    profile = receipt.get("profile")
    valid_rates = ((24000, 48000) if profile == "single" else (32000,) if profile == "pcm-32k"
                   else (96000,) if profile == "pcm-96k"
                   else (24000,) if profile in ("adpcm-half-rate", "adpcm-half-rate-end") else (48000,))
    if profile not in PROFILES or rate not in valid_rates:
        raise ValueError(f"{backend}: invalid capture profile {profile!r} at {rate} Hz")
    count = (5 if profile == "pcm-live-gain" else 6 if profile == "pcm-pause" else EXIT_BANKS if profile in ("loop-exit", "adpcm-loop-exit") else ADPCM_END_BANKS if profile in ("adpcm-end", "adpcm-half-rate-end")
             else ADPCM_STARVE_BANKS if profile == "adpcm-starve" else
             ADPCM_RESTART_BANKS if profile == "adpcm-restart" else 4 if profile == "pcm-delay-long" else 3)
    if len(data) != count * 960:
        raise ValueError(f"{backend}: wrong capture bank count")
    if profile in ("pcm-32k", "pcm-96k"):
        banks = [data[i:i+960] for i in range(0, len(data), 960)]
        if len(set(banks)) != 3 or any(not any(bank) for bank in banks):
            rate_khz = 96 if profile == "pcm-96k" else 32
            raise ValueError(f"{backend}: PCM {rate_khz} kHz requires three distinct active banks")
    if profile == "pcm-stereo":
        banks = [data[i:i+960] for i in range(0, len(data), 960)]
        if len(set(banks)) != 3 or any(not any(bank) for bank in banks):
            raise ValueError(f"{backend}: PCM stereo requires three distinct active banks")
    if profile == "pcm-mono8":
        banks = [data[i:i+960] for i in range(0, len(data), 960)]
        if len(set(banks)) != 3 or any(not any(bank) for bank in banks):
            raise ValueError(f"{backend}: PCM mono8 requires three distinct active banks")
    if profile == "pcm-stereo8":
        banks = [data[i:i+960] for i in range(0, len(data), 960)]
        if len(set(banks)) != 3 or any(not any(bank) for bank in banks):
            raise ValueError(f"{backend}: PCM stereo8 requires three distinct active banks")
    if profile in ("pcm-delay", "pcm-delay-long"):
        delay = receipt.get("requested_delay_us")
        required = 12500 if profile == "pcm-delay-long" else 2500
        if type(delay) is not int or delay != required:
            raise ValueError(f"{backend}: missing or incorrect {required} us PCM delay request")
    if profile == "pcm-live-gain":
        events = receipt.get("gain_change_count"), receipt.get("gain_trigger_ordinal")
        if any(type(x) is not int for x in events) or events[0] != 1 or not 0 <= events[1] < count:
            raise ValueError(f"{backend}: invalid PCM live gain change metadata {events!r}")
        p = receipt.get("bank_pointers")
        if not isinstance(p, list) or len(p) != count or p[0] == p[1] or p != [p[i%2] for i in range(count)]:
            raise ValueError(f"{backend}: PCM live gain banks did not alternate")
    if profile == "pcm-pause":
        events = tuple(receipt.get(k) for k in ("pause_count", "resume_count", "pause_trigger_ordinal", "resume_trigger_ordinal"))
        if any(type(x) is not int for x in events) or events[:2] != (1, 1) or not 0 <= events[2] < events[3] < count:
            raise ValueError(f"{backend}: invalid PCM pause commands or trigger ordinals {events!r}")
        p = receipt.get("bank_pointers")
        if not isinstance(p, list) or len(p) != count or p[0] == p[1] or p != [p[i%2] for i in range(count)]:
            raise ValueError(f"{backend}: PCM pause banks did not alternate")
    if profile in ("loop-exit", "adpcm-loop-exit"):
        event = tuple(receipt.get(key) for key in ("command_count", "finished_count", "trigger_ordinal"))
        if any(type(value) is not int for value in event) or event != (1, 1, 0 if backend == "c" else 2):
            raise ValueError(f"{backend}: invalid exit event metadata {event!r}")
    if profile in ("adpcm-end", "adpcm-half-rate-end"):
        finished = receipt.get("finished_count"), receipt.get("finished_retained")
        if any(type(value) is not int for value in finished) or finished[0] != 1 or not 0 <= finished[1] <= count:
            raise ValueError(f"{backend}: invalid ADPCM completion metadata {finished!r}")
    if profile == "adpcm-stream":
        offered = receipt.get("refill_offers")
        if type(offered) is not int or offered != 1:
            raise ValueError(f"{backend}: expected exactly one offered ADPCM stream refill")
    if profile == "adpcm-starve":
        e = tuple(receipt.get(key) for key in STARVE_EVENT_KEYS)
        if (any(type(value) is not int for value in e) or e[0] <= 0 or
                e[1:5] != (1, 1, 0, 0) or not 0 <= e[5] <= count - 2):
            raise ValueError(f"{backend}: invalid ADPCM starvation observations {e!r}")
    if profile == "adpcm-restart":
        e = tuple(receipt.get(key) for key in RESTART_EVENT_KEYS)
        if (any(type(value) is not int for value in e) or
                (e[0], e[1], e[5]) != (2, 1, 1) or
                not 0 <= e[3] <= e[2] <= e[4] <= count or e[2] < 5):
            raise ValueError(f"{backend}: invalid ADPCM restart observations {e!r}")
    if profile == "adpcm-loop":
        finished = receipt.get("finished_count")
        if type(finished) is not int or finished != 0:
            raise ValueError(f"{backend}: looping ADPCM unexpectedly finished: {finished!r}")
    leading = receipt.get("leading_silent_callbacks")
    if type(leading) is not int or leading < 0:
        raise ValueError(f"{backend}: invalid leading silence count {leading!r}")
    digests = [hashlib.sha256(data[i:i+960]).hexdigest() for i in range(0, len(data), 960)]
    if digests != receipt["bank_sha256"]:
        raise ValueError(f"{backend}: capture bytes do not match the receipt")
    return receipt, data


def approved_adpcm_end(expected, actual, observed, mode, source_rate):
    end = ADPCM_END_LOGICAL_FRAMES * 4
    terminal = bytes(len(actual) - end)
    native_tail = struct.pack(">hh", *ADPCM_END_GUARD) + terminal[4:]
    if expected[:end] != actual[:end] or expected[end:] != native_tail or actual[end:] != terminal:
        raise ValueError("unexpected PCM outside the approved ADPCM end boundary difference")
    if (observed["c"]["pcm_sha256"], observed["rust"]["pcm_sha256"]) != (
        ADPCM_END_C_SHA256, ADPCM_END_RUST_SHA256
    ):
        raise ValueError("ADPCM end hashes do not match the approved fixture")
    if (observed["c"]["finished_retained"], observed["rust"]["finished_retained"]) != (1, 2):
        raise ValueError("ADPCM end raw FINISHED retained ordinals changed")
    return dict(mode=mode, profile="adpcm-end", source_rate=source_rate,
                differential_pass=False, approved_difference_pass=True,
                approved_difference="rust_stops_at_declared_adpcm_decoded_length",
                compared_bytes=len(actual), logical_body_matched_bytes=end,
                oracle_frames_per_backend=ADPCM_END_LOGICAL_FRAMES,
                callback_timing_parity_qualified=False, observed=observed)


def approved_adpcm_stream(expected, actual, observed, mode, source_rate):
    boundary = ADPCM_END_LOGICAL_FRAMES
    native, rust = observed["c"], observed["rust"]
    if (expected[:4 * boundary] != actual[:4 * boundary]
            or native["observed_guard_frame"] != [boundary, *ADPCM_END_GUARD]
            or rust["observed_guard_frame"] is not None
            or (native["first_chunk_b_frame"], rust["first_chunk_b_frame"]) !=
               (boundary + 1, boundary)):
        raise ValueError("unexpected PCM outside the approved ADPCM stream boundary difference")
    if (native["pcm_sha256"], rust["pcm_sha256"]) != (ADPCM_STREAM_C_SHA256, ADPCM_STREAM_RUST_SHA256):
        raise ValueError("ADPCM stream hashes do not match the approved fixture")
    return dict(mode=mode, profile="adpcm-stream", source_rate=source_rate,
                differential_pass=False, approved_difference_pass=True,
                approved_difference="rust_refills_at_declared_adpcm_decoded_length",
                compared_bytes=len(actual), logical_chunk_a_matched_bytes=4 * boundary,
                oracle_capture_frames_per_backend=len(actual) // 4,
                callback_timing_parity_qualified=False, observed=observed)


def approved_adpcm_starve(expected, actual, observed, mode, source_rate):
    boundary = ADPCM_END_LOGICAL_FRAMES
    byte = 4 * boundary
    native, rust = observed["c"], observed["rust"]
    if (expected[:byte] != actual[:byte] or expected[byte+4:] != actual[byte+4:]
            or native["observed_guard_frame"] != [boundary, *ADPCM_END_GUARD]
            or rust["observed_guard_frame"] is not None
            or (native["permanent_silence_start"], rust["permanent_silence_start"]) !=
               (boundary + 1, boundary)):
        raise ValueError("unexpected PCM outside the approved ADPCM starvation boundary difference")
    if (native["pcm_sha256"], rust["pcm_sha256"]) != (ADPCM_STARVE_C_SHA256, ADPCM_STARVE_RUST_SHA256):
        raise ValueError("ADPCM starvation hashes do not match the approved fixture")
    if (tuple(native["events"][key] for key in STARVE_EVENT_KEYS),
            tuple(rust["events"][key] for key in STARVE_EVENT_KEYS)) != (
                (3, 1, 1, 0, 0, 1), (3, 1, 1, 0, 0, 2)):
        raise ValueError("ADPCM starvation raw event observations changed")
    return dict(mode=mode, profile="adpcm-starve", source_rate=source_rate,
                differential_pass=False, approved_difference_pass=True,
                approved_difference="rust_stops_starved_adpcm_at_declared_decoded_length",
                compared_bytes=len(actual), logical_chunk_a_matched_bytes=byte,
                oracle_capture_frames_per_backend=len(actual) // 4,
                callback_timing_parity_qualified=False, observed=observed)


def approved_adpcm_restart(expected, actual, observed, mode, source_rate):
    native, rust = observed["c"], observed["rust"]
    if (native["first_b_frame"], rust["first_b_frame"]) != (RESTART_B_ONSET, RESTART_B_ONSET):
        raise ValueError(f"ADPCM restart B onset must match the raw frame {RESTART_B_ONSET} on both backends")
    a = ADPCM_END_LOGICAL_FRAMES
    b = RESTART_B_ONSET + RESTART_B_FRAMES
    if (expected[:4*a] != actual[:4*a] or expected[4*a+4:4*b] != actual[4*a+4:4*b]
            or expected[4*b+4:] != actual[4*b+4:]
            or (native["a_guard_frame"], native["b_guard_frame"]) !=
               ([a, *ADPCM_END_GUARD], [b, *RESTART_B_GUARD])
            or rust["a_guard_frame"] is not None or rust["b_guard_frame"] is not None):
        raise ValueError("unexpected PCM outside the two approved ADPCM restart guard frames")
    if (native["pcm_sha256"], rust["pcm_sha256"]) != (RESTART_C_SHA256, RESTART_RUST_SHA256):
        raise ValueError("ADPCM restart hashes do not match the approved fixture")
    if (tuple(native["events"][key] for key in RESTART_EVENT_KEYS),
            tuple(rust["events"][key] for key in RESTART_EVENT_KEYS)) != (
                (2, 1, 5, 1, 7, 1), (2, 1, 6, 2, 8, 1)):
        raise ValueError("ADPCM restart raw event observations changed")
    return dict(mode=mode, profile="adpcm-restart", source_rate=source_rate,
                differential_pass=False, approved_difference_pass=True,
                approved_difference="rust_stops_each_restarted_adpcm_voice_at_declared_decoded_length",
                compared_bytes=len(actual), logical_bodies_matched_frames=a + RESTART_B_FRAMES,
                oracle_capture_frames_per_backend=len(actual)//4,
                callback_timing_parity_qualified=False, observed=observed)


def approved_adpcm_loop_exit(expected, actual, observed, mode, source_rate):
    # This exception is only the pinned native C declared-length overrun.
    # The fixture retains the original raw callback ordinals without aligning PCM.
    c, rust = observed["c"], observed["rust"]
    boundary = 812 * 4
    if any(r["first_tail_frame"] != 784 or r["last_logical_frame"] != 811
           or r["oracle_capture_frames"] != 1200 for r in (c, rust)):
        raise ValueError("ADPCM loop-exit tail and end must retain their measured raw phase")
    if (c["boundary_frame"] != [812, 2560, 5120] or rust["boundary_frame"] != [812, 0, 0]
            or c["first_permanent_silent_frame"] != 813 or rust["first_permanent_silent_frame"] != 812
            or expected[:boundary] != actual[:boundary] or expected[boundary+4:] != actual[boundary+4:]
            or expected[boundary:boundary+4] != struct.pack(">hh", 2560, 5120)
            or actual[boundary:boundary+4] != bytes(4)):
        raise ValueError("unexpected PCM outside the approved ADPCM loop-exit guard sample")
    if (c["pcm_sha256"], rust["pcm_sha256"]) != (
            "3d317c23d0bff374b05e24d3190c1f1f0b29f1e0a772f5b518736bc8985ef559",
            "1b4619653e73f19bdf4b0fa546ee0b595eb1a7aa8b2993e9bbd71d86df5355a8"):
        raise ValueError("ADPCM loop-exit PCM does not match the retained per-backend digests")
    return dict(mode=mode, profile="adpcm-loop-exit", source_rate=source_rate,
                differential_pass=False, approved_difference_pass=True,
                approved_difference="rust_stops_adpcm_loop_exit_at_declared_decoded_length",
                compared_bytes=len(expected), logical_matched_frames=812,
                oracle_capture_frames_per_backend=1200,
                callback_timing_parity_qualified=False, observed=observed)


def approved_adpcm_half_rate_end(expected, actual, observed, mode, source_rate):
    # Allow only the measured PCM response to the pinned C DSP's single
    # extra decoded guard read. Keep both full banks and per-mode phases.
    goldens = {
        "Wii": (505, "abeeb47a2309ba458d5779b1b3d4f1b9e4082892066fbd44aaa1796c26124b22",
                "3c1dad50e5f1fb0bbe0592d639a112700104f1bca743d8c9519a190268780e31"),
        "GameCube": (506, "5bef58800783c1c3d26cd791cf7562f4a4af03dc90fbc601d33f1f28f3f6f55d",
                     "864dfd893bae7d1c5ffe360bf0684d56cfa3a39e06e935d7521504fdf5d82290"),
    }
    first, c_hash, rust_hash = goldens[mode]
    c, rust = observed["c"], observed["rust"]
    events = tuple((r["finished_count"], r["raw_finished_retained"]) for r in (c, rust))
    endings = tuple((r["last_nonzero_frame"], r["permanent_silence_start"]) for r in (c, rust))
    if events != ((1, 1), (1, 2)) or endings != ((first+7, first+8), (first+5, first+6)):
        raise ValueError("ADPCM half-rate end raw completion or silence phase changed")
    delta = [[frame, *a, *b] for frame, (a, b) in enumerate(
        zip(struct.iter_unpack(">hh", expected), struct.iter_unpack(">hh", actual))) if a != b]
    if [row[0] for row in delta] != list(range(first, first+8)):
        raise ValueError("unexpected PCM outside the approved ADPCM half-rate end guard response")
    if (c["pcm_sha256"], rust["pcm_sha256"]) != (c_hash, rust_hash):
        raise ValueError("ADPCM half-rate end PCM does not match the retained per-mode digests")
    return dict(mode=mode, profile="adpcm-half-rate-end", source_rate=source_rate,
                differential_pass=False, approved_difference_pass=True,
                approved_difference="rust_stops_resampled_adpcm_at_declared_decoded_length",
                compared_bytes=len(expected), capture_frames_per_backend=960,
                different_frame_count=len(delta), differences_c_right_left_then_rust=delta,
                callback_timing_parity_qualified=False, observed=observed)


def main(c_directory, rust_directory, profile="single", approved_difference=False,
         approved_stream_difference=False, approved_starve_difference=False,
         approved_restart_difference=False, approved_loop_exit_difference=False,
         approved_half_rate_end_difference=False):
    if approved_difference and profile != "adpcm-end":
        raise ValueError("--adpcm-end-approved-difference requires --profile adpcm-end")
    if approved_stream_difference and profile != "adpcm-stream":
        raise ValueError("--adpcm-stream-approved-difference requires --profile adpcm-stream")
    if approved_starve_difference and profile != "adpcm-starve":
        raise ValueError("--adpcm-starve-approved-difference requires --profile adpcm-starve")
    if approved_restart_difference and profile != "adpcm-restart":
        raise ValueError("--adpcm-restart-approved-difference requires --profile adpcm-restart")
    if approved_loop_exit_difference and profile != "adpcm-loop-exit":
        raise ValueError("--adpcm-loop-exit-approved-difference requires --profile adpcm-loop-exit")
    if approved_half_rate_end_difference and profile != "adpcm-half-rate-end":
        raise ValueError("--adpcm-half-rate-end-approved-difference requires --profile adpcm-half-rate-end")
    c, expected = read_capture(c_directory, "c")
    rust, actual = read_capture(rust_directory, "rust")
    if c["mode"] != rust["mode"] or c["mode"] not in ("Wii", "GameCube"):
        raise ValueError("compare captures from the same console")
    if c["source_rate"] != rust["source_rate"]:
        raise ValueError("compare captures at the same source rate")
    if c["profile"] != rust["profile"]:
        raise ValueError("compare captures from the same profile")
    if c["profile"] != profile:
        raise ValueError(f"capture profile {c['profile']} does not match requested {profile}")
    source_rate = c["source_rate"]
    end = None
    if profile == "adpcm-end":
        end = {"c": adpcm_end_evidence(expected, c), "rust": adpcm_end_evidence(actual, rust)}
        if approved_difference:
            print(json.dumps(approved_adpcm_end(expected, actual, end, c["mode"], source_rate), indent=2))
            return
        if actual != expected or any(r["post_logical_nonzero_count"] for r in end.values()):
            print(json.dumps(dict(mode=c["mode"], profile=profile, source_rate=source_rate,
                                  differential_pass=False, observed=end), indent=2))
            if actual == expected:
                raise ValueError("both ADPCM captures emitted samples past the logical end")
    stream = None
    if profile == "adpcm-stream":
        stream = {"c": adpcm_stream_evidence(expected, c), "rust": adpcm_stream_evidence(actual, rust)}
        if approved_stream_difference:
            print(json.dumps(approved_adpcm_stream(expected, actual, stream, c["mode"], source_rate),
                             indent=2))
            return
        if actual != expected:
            print(json.dumps(dict(mode=c["mode"], profile=profile, source_rate=source_rate,
                                  differential_pass=False, observed=stream), indent=2))
    starve = None
    if profile == "adpcm-starve":
        starve = {"c": adpcm_starve_evidence(expected, c), "rust": adpcm_starve_evidence(actual, rust)}
        if approved_starve_difference:
            print(json.dumps(approved_adpcm_starve(expected, actual, starve, c["mode"], source_rate),
                             indent=2))
            return
        if actual != expected:
            print(json.dumps(dict(mode=c["mode"], profile=profile, source_rate=source_rate,
                                  differential_pass=False, observed=starve), indent=2))
    restart = None
    if profile == "adpcm-restart":
        restart = {"c": adpcm_restart_evidence(expected, c), "rust": adpcm_restart_evidence(actual, rust)}
        if approved_restart_difference:
            print(json.dumps(approved_adpcm_restart(expected, actual, restart, c["mode"], source_rate),
                             indent=2))
            return
        if actual != expected:
            print(json.dumps(dict(mode=c["mode"], profile=profile, source_rate=source_rate,
                                  differential_pass=False, observed=restart), indent=2))
    adpcm_exit = None
    if profile == "adpcm-loop-exit":
        adpcm_exit = {"c": adpcm_loop_exit_evidence(expected, c),
                      "rust": adpcm_loop_exit_evidence(actual, rust)}
        if approved_loop_exit_difference:
            print(json.dumps(approved_adpcm_loop_exit(expected, actual, adpcm_exit, c["mode"], source_rate),
                             indent=2))
            return
        if actual != expected:
            print(json.dumps(dict(mode=c["mode"], profile=profile, source_rate=source_rate,
                                  differential_pass=False, observed=adpcm_exit), indent=2))
    half_rate_end = None
    if profile == "adpcm-half-rate-end":
        half_rate_end = {"c": adpcm_half_rate_end_evidence(expected, c),
                         "rust": adpcm_half_rate_end_evidence(actual, rust)}
        if approved_half_rate_end_difference:
            print(json.dumps(approved_adpcm_half_rate_end(expected, actual, half_rate_end, c["mode"], source_rate),
                             indent=2))
            return
        if actual != expected:
            delta = [[frame, *a, *b] for frame, (a,b) in enumerate(
                zip(struct.iter_unpack(">hh",expected),struct.iter_unpack(">hh",actual))) if a != b]
            print(json.dumps(dict(mode=c["mode"], profile=profile, source_rate=source_rate,
                                  differential_pass=False, observed=half_rate_end,
                                  different_frame_count=len(delta), differences_c_right_left_then_rust=delta[:32]),
                             indent=2))
    if profile == "pcm-delay-long":
        observed = {"c": long_delay_evidence(expected, c), "rust": long_delay_evidence(actual, rust)}
        print(json.dumps(dict(mode=c["mode"], profile=profile, source_rate=source_rate,
                              differential_pass=actual == expected and all(x["first_delayed_right_frame"] == 360 for x in observed.values()),
                              compared_bytes=len(actual), timing_anchor="first retained left marker bank", observed=observed), indent=2))
        if actual == expected:
            if any(x["first_delayed_right_frame"] != 360 for x in observed.values()):
                raise ValueError("PCM delay-long first right output must be frame 360 on both backends")
            return
    if profile == "pcm-pause":
        observed = {"c": pause_evidence(expected, c), "rust": pause_evidence(actual, rust)}
        print(json.dumps(dict(mode=c["mode"], profile=profile, source_rate=source_rate,
                              differential_pass=actual == expected, compared_bytes=len(actual),
                              timing_anchor="first retained left marker bank", observed=observed), indent=2))
        if actual == expected:
            return
    if profile == "pcm-live-gain":
        observed = {"c": live_gain_evidence(expected, c), "rust": live_gain_evidence(actual, rust)}
        print(json.dumps(dict(mode=c["mode"], profile=profile, source_rate=source_rate,
                              differential_pass=actual == expected, compared_bytes=len(actual),
                              timing_anchor="first retained left marker bank", observed=observed), indent=2))
        if actual == expected:
            return
    if actual != expected:
        index = next(i for i, (c_byte, rust_byte) in enumerate(zip(expected, actual))
                     if c_byte != rust_byte)
        raise ValueError(f"PCM differs at byte {index}: C={expected[index]:02x}, Rust={actual[index]:02x}")
    digest = hashlib.sha256(actual).hexdigest()
    landmarks = {}
    if profile == "adpcm-half-rate-end":
        print(json.dumps(dict(mode=c["mode"], profile=profile, source_rate=source_rate,
                              differential_pass=True, matched_bytes=len(actual), pcm_sha256=digest,
                              callback_timing_parity_qualified=False, observed=half_rate_end), indent=2))
        return
    if profile == "adpcm-loop-exit":
        print(json.dumps(dict(mode=c["mode"], profile=profile, source_rate=source_rate,
                              differential_pass=True, matched_bytes=len(actual), oracle_frames=len(actual) // 4,
                              oracle_max_error=0, pcm_sha256=digest, observed=adpcm_exit), indent=2))
        return
    if profile == "adpcm-restart":
        output = dict(mode=c["mode"], source_rate=source_rate, profile=profile,
                      differential_pass=True, matched_bytes=len(actual), oracle_frames=len(actual) // 4,
                      oracle_max_error=0, pcm_sha256=digest, observed=restart)
        print(json.dumps(output, indent=2))
        return
    if profile == "adpcm-starve":
        output = dict(mode=c["mode"], source_rate=source_rate, profile=profile,
                      differential_pass=True, matched_bytes=len(actual), oracle_frames=len(actual) // 4,
                      oracle_max_error=0, pcm_sha256=digest, observed=starve)
        print(json.dumps(output, indent=2))
        return
    if profile == "adpcm-stream":
        # Each raw capture already passed its independent oracle above.
        output = dict(mode=c["mode"], source_rate=source_rate, profile=profile,
                      differential_pass=True, matched_bytes=len(actual), oracle_frames=len(actual) // 4,
                      oracle_max_error=0, pcm_sha256=digest, observed=stream)
        print(json.dumps(output, indent=2))
        return
    if profile == "clip":
        # Full gain is Q15 0x7fff. The DSP stores the signed high word
        # after each mix, so ±4096 contributes +4095 or -4096 per voice.
        checks = ((60 + 120 * i, (level, level), 0)
                  for i, level in enumerate(CLIP_LEVELS))
    elif profile in VOICE_ORDER:
        levels = [ordered_level(value, VOICE_ORDER[profile]) for value in ORDER_INPUT]
        checks = ((60 + 120 * i, (level, level), 0)
                  for i, level in enumerate(levels))
    elif profile == "gains":
        checks = ((60 + 120 * i, pair, 0)
                  for i, pair in enumerate(gain_levels()))
    elif profile == "loop":
        checks = ((frame, pair, 0) for frame, pair in enumerate(loop_levels()))
    elif profile in ("adpcm", "adpcm-end"):
        count = ADPCM_END_LOGICAL_FRAMES if profile == "adpcm-end" else 720
        checks = ((frame, pair, 0) for frame, pair in enumerate(adpcm_levels(count)))
        if end is not None:
            landmarks = dict(differential_pass=True, observed=end)
    elif profile == "adpcm-loop":
        checks = ((frame, pair, 0) for frame, pair in enumerate(adpcm_loop_levels()))
        wrap_frames = range(ADPCM_LOOP_END, LOOP_CAPTURE_FRAMES, ADPCM_LOOP_END - ADPCM_LOOP_START)
        pairs = tuple(struct.iter_unpack(">hh", actual))
        landmarks = dict(differential_pass=True,
                         finished_counts={"c": c["finished_count"], "rust": rust["finished_count"]},
                         wrap_history_landmarks=[
                             dict(frame=i, before=pairs[i-1], at=pairs[i], after=pairs[i+1])
                             for i in wrap_frames
                         ])
    elif profile == "loop-exit":
        levels, landmarks = exit_landmarks(actual)
        landmarks["raw_trigger_ordinals"] = {r["backend"]: r["trigger_ordinal"] for r in (c, rust)}
        checks = ((frame, pair, 0) for frame, pair in enumerate(levels))
    elif profile == "adpcm-half-rate":
        # Predictor zero: signed nibble times 2**8, then 1/4 right
        # and 1/2 left. Probe the middle of each 112-input-frame
        # plateau, well away from the sinc kernel's transitions.
        # A small independent gain tolerance is not the parity gate:
        # all bytes above were compared exactly against the same console.
        positions = (112, 336, 560)
        checks = ((frame, (code * 64, code * 128), 16)
                  for frame, code in zip(positions, (6, -5, 3)))
        landmarks = dict(differential_pass=True,
                         settled_right_left=[[frame, *struct.unpack_from(">hh", actual, 4 * frame)]
                                             for frame in positions])
    elif profile == "pcm-32k":
        # An input plateau of 120 frames spans about 180 output
        # frames at the 2/3 input step; all probes are well clear of
        # sinc transitions on either console. Whole bytes already matched.
        positions = (90, 270, 450, 630)
        checks = ((frame, pair, 16) for frame, pair in zip(positions, ORACLE[:4]))
        landmarks = dict(differential_pass=True,
                         settled_right_left=[[frame, *struct.unpack_from(">hh", actual, 4 * frame)]
                                             for frame in positions])
    elif profile == "pcm-96k":
        # At roughly two input frames per output, 120-input-frame
        # plateaus span about 60 output frames. Probe their interiors,
        # independently of the exact byte equality above on this console.
        positions = (30, 90, 150, 210)
        checks = ((frame, pair, 16) for frame, pair in zip(positions, ORACLE[:4]))
        landmarks = dict(differential_pass=True,
                         settled_right_left=[[frame, *struct.unpack_from(">hh", actual, 4 * frame)]
                                             for frame in positions])
    elif profile == "pcm-stereo":
        # Source is interleaved signed L/R; DSP banks are signed R/L.
        # Each channel has its own non-unity gain and deliberately has
        # solo, jointly active, and silent settled plateaus. No leakage
        # allowance when the independent channel reference is zero.
        left = (16000, 0, -8000, 12000, -4000, 0)
        right = (0, -12000, 6000, 0, 8000, -4000)
        positions = tuple(60 + 120 * i for i in range(len(left)))
        settled = [[frame, *struct.unpack_from(">hh", actual, 4 * frame)] for frame in positions]
        desired = [(r // 4, l // 2) for l, r in zip(left, right)]
        zero_checks = 0
        for (frame, *measured), pair in zip(settled, desired):
            for channel, got, ideal in zip(("right", "left"), measured, pair):
                if ideal == 0:
                    zero_checks += 1
                    if got != 0:
                        raise ValueError(f"PCM stereo zero {channel} channel leaked at frame {frame}: {got}")
        checks = ((frame, pair, 1) for frame, pair in zip(positions, desired))
        landmarks = dict(differential_pass=True, settled_right_left=settled, zero_channel_checks=zero_checks)
    elif profile == "pcm-mono8":
        # The signed byte is scaled by 256 at decode. Output DMA is
        # right/left, with 1/4 right and 1/2 left. One sample unit only
        # guards fixed-point rounding; parity above is byte-for-byte.
        source = (-100, 70, -31, 19, 100, -80)
        positions = tuple(60 + 120 * i for i in range(len(source)))
        checks = ((frame, (sample * 64, sample * 128), 1) for frame, sample in zip(positions, source))
        landmarks = dict(differential_pass=True,
                         settled_right_left=[[frame, *struct.unpack_from(">hh", actual, 4 * frame)]
                                             for frame in positions])
    elif profile == "pcm-stereo8":
        # Decode signed interleaved L/R bytes as sample*256, then
        # apply independent gains 1/2 left and 1/4 right. DMA is R/L.
        left = (-100, 0, 60, -32, 0, 100)
        right = (0, 75, -45, 0, -112, -1)
        positions = tuple(60 + 120 * i for i in range(len(left)))
        settled = [[frame, *struct.unpack_from(">hh", actual, 4 * frame)] for frame in positions]
        desired = [(r * 64, l * 128) for l, r in zip(left, right)]
        zero_checks = 0
        for (frame, *measured), pair in zip(settled, desired):
            for channel, got, ideal in zip(("right", "left"), measured, pair):
                if ideal == 0:
                    zero_checks += 1
                    if got != 0:
                        raise ValueError(f"PCM stereo8 zero {channel} channel leaked at frame {frame}: {got}")
        # One unit guards nonzero fixed-point gains only. Exact
        # whole-capture parity and exact silent checks are separate.
        checks = ((frame, pair, 1) for frame, pair in zip(positions, desired))
        landmarks = dict(differential_pass=True, settled_right_left=settled, zero_channel_checks=zero_checks)
    elif profile == "pcm-delay":
        # At nominal 48 kHz the 2.5 ms subcycle delay is 120
        # frames on both clocks. The undelayed left marker anchors
        # frame zero independently of any leading silent callbacks.
        delay = 120
        right = (4096, -2048, 1024, -3072, 1536, -1024)
        checks = ((frame, (0 if frame < delay else right[((frame-delay)//120) % len(right)], 4096), 0)
                  for frame in range(len(actual)//4))
        landmarks = dict(differential_pass=True, requested_delay_us=2500, first_delayed_right_frame=delay,
                         delay_boundary_right_left=[[frame, *struct.unpack_from(">hh", actual, 4*frame)]
                                                    for frame in (0,119,120,121,239,240)],
                         timing_anchor="first retained left marker bank")
    elif source_rate == 48000:
        if digest != UNITY_SHA256:
            raise ValueError("unity-rate PCM did not reproduce the retained SHA-256")
        checks = ((60 + 120 * i, pair, 0) for i, pair in enumerate(ORACLE))
    else:
        # At half the output rate, each 120-input-frame plateau spans 240
        # output frames. Check its ideal gains away from transitions. Allow
        # 16 signed PCM units for fixed-point filtering and gain rounding.
        # This is only a gain guard; the native comparison above is bit exact.
        checks = ((frame, pair, 16) for frame, pair in zip((120, 360, 600), ORACLE))
    max_error = 0
    checked = 0
    for frame, pair, tolerance in checks:
        checked += 1
        measured = struct.unpack_from(">hh", actual, 4 * frame)
        error = max(abs(value - ideal) for value, ideal in zip(measured, pair))
        max_error = max(max_error, error)
        if error > tolerance:
            raise ValueError(
                f"independent right/left PCM check failed at frame {frame}: "
                f"error {error} exceeds {tolerance}"
            )
    if profile == "loop-exit" and digest != EXIT_SHA256:
        raise ValueError("loop-exit PCM did not reproduce the retained native SHA-256")
    print(json.dumps(dict(mode=c["mode"], source_rate=source_rate, profile=profile,
                          matched_bytes=len(actual), oracle_frames=checked,
                          oracle_max_error=max_error,
                          leading_silent_callbacks=dict(c=c["leading_silent_callbacks"],
                                                       rust=rust["leading_silent_callbacks"]),
                          pcm_sha256=digest, **landmarks), indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("c", type=Path)
    parser.add_argument("rust", type=Path)
    parser.add_argument("--profile", choices=PROFILES, default="single")
    parser.add_argument("--adpcm-end-approved-difference", action="store_true",
                        help="validate only the approved guarded ADPCM end fixture difference")
    parser.add_argument("--adpcm-stream-approved-difference", action="store_true",
                        help="validate only the approved guarded ADPCM stream fixture difference")
    parser.add_argument("--adpcm-starve-approved-difference", action="store_true",
                        help="validate only the approved guarded ADPCM starvation fixture difference")
    parser.add_argument("--adpcm-restart-approved-difference", action="store_true",
                        help="validate only the approved two ADPCM restart guard frames")
    parser.add_argument("--adpcm-loop-exit-approved-difference", action="store_true",
                        help="validate only the approved ADPCM loop-exit guard sample")
    parser.add_argument("--adpcm-half-rate-end-approved-difference", action="store_true",
                        help="validate only the approved native guard response in the 24 kHz ADPCM end fixture")
    args = parser.parse_args()
    try:
        main(args.c, args.rust, args.profile, args.adpcm_end_approved_difference,
             args.adpcm_stream_approved_difference, args.adpcm_starve_approved_difference,
             args.adpcm_restart_approved_difference, args.adpcm_loop_exit_approved_difference,
             args.adpcm_half_rate_end_approved_difference)
    except (KeyError, OSError, ValueError) as error:
        raise SystemExit(f"FAIL: {error}")
