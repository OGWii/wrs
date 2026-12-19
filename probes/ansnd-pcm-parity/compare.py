#!/usr/bin/env python3
"""Compare the three complete C and Rust banks and check fixed PCM values."""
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
PROFILES = ("single", "clip", *VOICE_ORDER)


def ordered_level(level, signs):
    # C DSP mix_and_resample walks parameter blocks in ascending slots.
    # Each mix reloads and stores the signed, saturated sample. A
    # full-gain voice contributes floor(sample * 0x7fff / 0x8000).
    mixed = 0
    for sign in signs:
        contribution = sign * level * 0x7fff // 0x8000
        mixed = min(32767, max(-32768, mixed + contribution))
    return mixed


def read_capture(directory, backend):
    receipt = json.loads((directory / "receipt.json").read_text())
    data = (directory / "banks.pcm").read_bytes()
    if receipt["backend"] != backend or receipt["dsp"] != "LLE interpreter" or len(data) != 2880:
        raise ValueError(f"{backend}: wrong capture backend, DSP mode, or bank size")
    rate = receipt.get("source_rate")
    if type(rate) is not int or rate not in (24000, 48000):
        raise ValueError(f"{backend}: missing or unsupported source rate {rate!r}")
    profile = receipt.get("profile")
    if profile not in PROFILES or (profile != "single" and rate != 48000):
        raise ValueError(f"{backend}: invalid capture profile {profile!r} at {rate} Hz")
    digests = [hashlib.sha256(data[i:i+960]).hexdigest() for i in range(0, len(data), 960)]
    if digests != receipt["bank_sha256"]:
        raise ValueError(f"{backend}: capture bytes do not match the receipt")
    return receipt, data


def main(c_directory, rust_directory, profile="single"):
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
    if actual != expected:
        index = next(i for i, (c_byte, rust_byte) in enumerate(zip(expected, actual))
                     if c_byte != rust_byte)
        raise ValueError(f"PCM differs at byte {index}: C={expected[index]:02x}, Rust={actual[index]:02x}")
    digest = hashlib.sha256(actual).hexdigest()
    if profile == "clip":
        # Full gain is Q15 0x7fff. The DSP stores the signed high word
        # after each mix, so ±4096 contributes +4095 or -4096 per voice.
        checks = ((60 + 120 * i, (level, level), 0)
                  for i, level in enumerate(CLIP_LEVELS))
    elif profile in VOICE_ORDER:
        levels = [ordered_level(value, VOICE_ORDER[profile]) for value in ORDER_INPUT]
        checks = ((60 + 120 * i, (level, level), 0)
                  for i, level in enumerate(levels))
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
    print(json.dumps(dict(mode=c["mode"], source_rate=source_rate, profile=profile,
                          matched_bytes=len(actual), oracle_frames=checked,
                          oracle_max_error=max_error,
                          leading_silent_callbacks=dict(c=c["leading_silent_callbacks"],
                                                       rust=rust["leading_silent_callbacks"]),
                          pcm_sha256=digest), indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("c", type=Path)
    parser.add_argument("rust", type=Path)
    parser.add_argument("--profile", choices=PROFILES, default="single")
    args = parser.parse_args()
    try:
        main(args.c, args.rust, args.profile)
    except (KeyError, OSError, ValueError) as error:
        raise SystemExit(f"FAIL: {error}")
