#!/usr/bin/env python3
"""Verify production ANSND ADPCM wire words in private Wii/GameCube Dolphin."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import time

FIELDS = (
    "marker", "block_bytes", "block_alignment",
    "loop_base", "loop_last", "loop_current", "loop_start",
    "initial_predictor_scale", "initial_y1", "initial_y2",
    "loop_predictor_scale", "loop_y1", "loop_y2", "gain", "accelerator_format", "flags",
    "unloop_14_last", "unloop_14_current", "unloop_15_last", "unloop_15_current", "guards",
) + tuple(f"coefficient_{index}" for index in range(16))


def run(args):
    sys.path.insert(0, str(args.support.resolve()))
    from dolphin_test_support import Debugger, LocalDebuggerEndpoint, write_dolphin_config

    run_dir = args.run.resolve()
    run_dir.mkdir(mode=0o700)
    trial = run_dir / "converted.dol"
    subprocess.run([str(args.xtask.resolve()), "elf-to-dol", str(args.elf.resolve()), str(trial)],
                   check=True, capture_output=True, timeout=10)
    dol_data = args.dol.read_bytes()
    if trial.read_bytes() != dol_data:
        raise RuntimeError("supplied ELF does not reproduce supplied DOL")
    nm = subprocess.check_output([str(args.nm), "--defined-only", str(args.elf)], text=True, timeout=10)
    names = {}
    for line in nm.splitlines():
        address, _, name = line.split(maxsplit=2)
        if name in {"STARTUP_RESULT", "startup_probe_complete"}:
            if name in names:
                raise RuntimeError(f"duplicate ELF symbol: {name}")
            names[name] = int(address, 16)
    if len(names) != 2:
        raise RuntimeError("missing completion or RAM result symbol")
    config = run_dir / "Config"
    config.mkdir()
    write_dolphin_config(config, """
[Core]
CPUThread=False
SerialPort1=0
WiiSDCard=False
[Interface]
UsePanicHandlers=False
DebugModeEnabled=True
""")
    categories = ("BOOT", "WII_IPC", "IOS_STM", "IOS_ES", "IOS_FS", "IOS_NET", "IOS_USB")
    (config / "Logger.ini").write_text("[Options]\nWriteToFile=True\nVerbosity=5\n[Logs]\n"
        + "".join(f"{category}=True\n" for category in categories))
    endpoint = LocalDebuggerEndpoint(run_dir)
    endpoint.require_unused()
    command = [str(args.dolphin.resolve()), "-p", "headless", "-u", str(run_dir),
               "-e", str(args.dol.resolve()), "-v", "Null", "-C", endpoint.config,
               "-C", "Dolphin.Core.SerialPort1=0", "-C", "Dolphin.DSP.Backend=No Audio Output"]

    with (run_dir / "stdout.log").open("wb") as log:
        process = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
        try:
            deadline = time.monotonic() + 8
            while True:
                try:
                    connection = endpoint.connect(.25)
                    break
                except OSError:
                    if process.poll() is not None or time.monotonic() >= deadline:
                        raise RuntimeError("Unix debugger did not start")
                    time.sleep(.05)
            with connection:
                debugger = Debugger(connection, names)
                debugger.command("?")
                debugger.breakpoint(names["startup_probe_complete"])
                debugger.send("c")
                stopped = debugger.stopped_at(names["startup_probe_complete"], 8)
                data = debugger.memory(names["STARTUP_RESULT"], 4 * len(FIELDS))
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=4)
            endpoint.remove_socket()

    raw = (run_dir / "stdout.log").read_text(errors="replace")
    console = "GameCube" if args.console == "gamecube" else "Wii"
    if raw.count(f"Starting core = {console} mode") != 1:
        raise RuntimeError(f"missing/duplicate {console} boot")
    actual = dict(zip(FIELDS, struct.unpack(f">{len(FIELDS)}I", data), strict=True))
    base = 0x8400 if args.console == "gamecube" else 0x20008000
    # 0..13 -> nibbles 2..15; 14..27 -> nibbles 18..31.
    # The loop starts at sample 14 and ends before 27, so last is sample 26.
    coefficients = (2048, -2048, 1, -2, 3, -4, 5, -6, 7, -8, 9, -10, 11, -12, 32767, -32768)
    expected = dict(zip(FIELDS, (
        0x414E534E, 128, 32, base, base + 30, base + 15, base + 18,
        0x12, 321, 0xFE38, 0x43, 0xFCEB, 987, 0x456, 0, 0x0806,
        base + 15, base + 2, base + 18, base + 18, 0x7F,
        *(value & 0xFFFF for value in coefficients),
    ), strict=True))
    differences = {name: {"expected": expected[name], "actual": actual[name]}
                   for name in FIELDS if actual[name] != expected[name]}
    receipt = dict(dol_sha256=hashlib.sha256(dol_data).hexdigest(), command=command,
                   symbols=names, stop=stopped, raw_ram=data.hex(), actual=actual,
                   differences=differences, passed=not differences)
    (run_dir / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0 if not differences else 1


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for flag in ("dol", "elf", "dolphin", "support", "xtask", "run"):
        parser.add_argument(f"--{flag}", type=Path, required=True)
    parser.add_argument("--console", choices=("wii", "gamecube"), required=True)
    parser.add_argument("--nm", type=Path, default=Path("/opt/devkitpro/devkitPPC/bin/powerpc-eabi-nm"))
    try:
        raise SystemExit(run(parser.parse_args()))
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        raise SystemExit(2)
