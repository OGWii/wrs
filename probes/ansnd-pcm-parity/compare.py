#!/usr/bin/env python3
"""Compare the three complete C and Rust banks and check fixed PCM values."""
import argparse
import hashlib
import json
from pathlib import Path
import struct


def read_capture(directory, backend):
    receipt = json.loads((directory / "receipt.json").read_text())
    data = (directory / "banks.pcm").read_bytes()
    if receipt["backend"] != backend or receipt["dsp"] != "LLE interpreter" or len(data) != 2880:
        raise ValueError(f"{backend}: wrong capture backend, DSP mode, or bank size")
    digests = [hashlib.sha256(data[i:i+960]).hexdigest() for i in range(0, len(data), 960)]
    if digests != receipt["bank_sha256"]:
        raise ValueError(f"{backend}: capture bytes do not match the receipt")
    return receipt, data


def main(c_directory, rust_directory):
    c, expected = read_capture(c_directory, "c")
    rust, actual = read_capture(rust_directory, "rust")
    if c["mode"] != rust["mode"] or c["mode"] not in ("Wii", "GameCube"):
        raise ValueError("compare captures from the same console")
    if actual != expected:
        index = next(i for i, (c_byte, rust_byte) in enumerate(zip(expected, actual))
                     if c_byte != rust_byte)
        raise ValueError(f"PCM differs at byte {index}: C={expected[index]:02x}, Rust={actual[index]:02x}")
    # Check the signed right/left outputs well inside each input plateau.
    oracle = [(-2560, -5120), (-2048, -4096), (-1536, -3072),
              (-1024, -2048), (-512, -1024), (0, 0)]
    for plateau, pair in enumerate(oracle):
        frame = 60 + plateau * 120
        if struct.unpack_from(">hh", actual, 4 * frame) != pair:
            raise ValueError(f"independent right/left PCM check failed at frame {frame}")
    print(json.dumps(dict(mode=c["mode"], matched_bytes=len(actual), oracle_frames=len(oracle),
                          leading_silent_callbacks=dict(c=c["leading_silent_callbacks"],
                                                       rust=rust["leading_silent_callbacks"]),
                          pcm_sha256=hashlib.sha256(actual).hexdigest()), indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("c", type=Path)
    parser.add_argument("rust", type=Path)
    args = parser.parse_args()
    try:
        main(args.c, args.rust)
    except (KeyError, OSError, ValueError) as error:
        raise SystemExit(f"FAIL: {error}")
