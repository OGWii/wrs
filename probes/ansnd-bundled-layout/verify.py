#!/usr/bin/env python3
"""Read the exact production ANSND bundled DSP layout probe from private Wii Dolphin."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import os
import time

FIELDS = (
    "marker", "linked_mixer_virtual", "work_physical", "bank0_physical", "bank1_physical",
    "layout_code_physical", "layout_code_bytes",
    "zero_work", "unaligned_work", "zero_bank", "unaligned_bank0", "unaligned_bank1",
    "equal_banks", "overlapping_banks", "bank_over_work", "work_over_code", "bank_over_code",
    "work_crosses_mem1", "bank_crosses_mem1", "bank_in_gap", "work_wraps",
    "exact_mem2_ends", "bank_crosses_mem2", "work_crosses_mem2",
)
PROGRAM_BYTES = 1184
PROGRAM_SHA256 = "28bdcc1abb9083df745187ad9beac5e1e4823e628d8a2a6590a823f0d442823b"
PHYSICAL_MASK = 0x3fff_ffff

def run(args):
    sys.dont_write_bytecode = True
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
        if name in {"BUNDLED_LAYOUT_RESULT", "bundled_layout_complete", "BUNDLED_WORK", "BUNDLED_BANKS"}:
            if name in names:
                raise RuntimeError(f"duplicate ELF symbol: {name}")
            names[name] = int(address, 16)
    if len(names) != 4:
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

    forced = False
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
                debugger.breakpoint(names["bundled_layout_complete"])
                debugger.send("c")
                stopped = debugger.stopped_at(names["bundled_layout_complete"], 30)
                data = debugger.memory(names["BUNDLED_LAYOUT_RESULT"], 4 * len(FIELDS))
                actual = dict(zip(FIELDS, struct.unpack(f">{len(FIELDS)}I", data), strict=True))
                virtual = actual["linked_mixer_virtual"]
                if virtual % 32 or not 0x8000_0000 <= virtual <= 0x8180_0000 - PROGRAM_BYTES:
                    raise RuntimeError("invalid resident mixer virtual address")
                program = debugger.memory(virtual, PROGRAM_BYTES)
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    forced = True
                    process.kill()
                    process.wait(timeout=4)
            endpoint.remove_socket()

    raw = (run_dir / "stdout.log").read_text(errors="replace")
    if raw.count("Starting core = Wii mode") != 1:
        raise RuntimeError("missing/duplicate Wii boot")
    if forced or process.returncode != 0:
        raise RuntimeError(f"Dolphin did not shut down cleanly: {process.returncode}")
    expected = {
        "marker": 0x424c4159,
        "work_physical": names["BUNDLED_WORK"] & PHYSICAL_MASK,
        "bank0_physical": names["BUNDLED_BANKS"] & PHYSICAL_MASK,
        "bank1_physical": (names["BUNDLED_BANKS"] + 960) & PHYSICAL_MASK,
        "layout_code_physical": virtual & PHYSICAL_MASK,
        "layout_code_bytes": PROGRAM_BYTES,
        **dict.fromkeys(FIELDS[7:], 1),
    }
    differences = {name: {"expected": expected[name], "actual": actual[name]}
                   for name in expected if actual[name] != expected[name]}
    digest = hashlib.sha256(program).hexdigest()
    if digest != PROGRAM_SHA256:
        differences["program_sha256"] = {"expected": PROGRAM_SHA256, "actual": digest}
    if program[1160:] != bytes(24):
        differences["program_padding"] = {"expected": "24 zero bytes", "actual": program[1160:].hex()}
    receipt = dict(dol_sha256=hashlib.sha256(dol_data).hexdigest(), command=command,
                   elf_sha256=hashlib.sha256(args.elf.read_bytes()).hexdigest(),
                   mode="Wii", hardware_audio_used=False, exit_code=process.returncode,
                   symbols=names, stop=stopped, raw_ram=data.hex(), actual=actual,
                   program_sha256=digest, program_padding=program[1160:].hex(),
                   differences=differences, passed=not differences)
    (run_dir / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0 if not differences else 1


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for flag in ("dol", "elf", "dolphin", "support", "xtask", "run"):
        parser.add_argument(f"--{flag}", type=Path, required=True)
    parser.add_argument("--nm", default=os.getenv("POWERPC_NM", "powerpc-eabi-nm"))
    try:
        raise SystemExit(run(parser.parse_args()))
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        raise SystemExit(2)
