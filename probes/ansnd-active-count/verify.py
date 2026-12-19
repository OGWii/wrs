#!/usr/bin/env python3
"""Read the exact production ANSND publication count and attachment probe from private Wii Dolphin."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import os
import time

from dsp_startup_trace import verify_dsp_startup

FIELDS = (
    "marker", "pre_attach", "attach_success", "idle", "normal", "normal_paused",
    "normal_paused_delayed", "all_stopped", "mixed_pcm", "retired",
    "unsupported_unchanged", "cold_dma_stopped", "duplicate_cold_unchanged",
    "duplicate_running_unchanged", "rejected_callbacks_unused", "retired_dma_stopped",
    "reattach_32khz_cold", "replacement_callbacks", "second_safe_retire",
    "default_starts_from_32khz", "registered_from_empty", "default_cold_48khz",
    "default_explicit_start", "default_registered_callback", "default_safe_retire",
    "registered_starts_from_48khz", "registered_first_registration", "registered_first_cold_32khz",
    "registered_first_postmix", "registered_first_safe_retire", "registered_detached_replacement",
    "registered_second_cold_32khz", "registered_second_postmix", "registered_second_safe_retire",
    "registered_cleanup",
)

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
        if name in {"ANSND_COUNT_RESULT", "ansnd_count_complete"}:
            if name in names:
                raise RuntimeError(f"duplicate ELF symbol: {name}")
            names[name] = int(address, 16)
    if len(names) != 2:
        raise RuntimeError("missing completion or RAM result symbol")
    config = run_dir / "Config"
    config.mkdir()
    trace_dir = run_dir / "Dump" / "DSP"
    trace_dir.mkdir(parents=True)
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
               "-C", "Dolphin.Core.SerialPort1=0", "-C", "Dolphin.Core.DSPHLE=False", "-C", "Dolphin.DSP.EnableJIT=False", "-C", "Dolphin.DSP.CaptureLog=True", "-C", "Dolphin.DSP.Backend=No Audio Output"]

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
                debugger.breakpoint(names["ansnd_count_complete"])
                debugger.send("c")
                stopped = debugger.stopped_at(names["ansnd_count_complete"], 30)
                data = debugger.memory(names["ANSND_COUNT_RESULT"], 4 * (len(FIELDS) + 3))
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
    if "| LLE" not in raw:
        raise RuntimeError("missing LLE DSP configuration evidence")
    if forced or process.returncode != 0:
        raise RuntimeError(f"Dolphin did not shut down cleanly: {process.returncode}")
    words = struct.unpack(f">{len(FIELDS) + 3}I", data)
    actual = dict(zip(FIELDS, words[:-3], strict=True))
    work, bank0, bank1 = words[-3:]
    if not all(0x80000000 <= address < 0x81800000 for address in (work, bank0, bank1)):
        raise RuntimeError("missing cached MEM1 callback addresses")
    dsp_startup = verify_dsp_startup(
        trace_dir / "dsp.pcap", work=work & 0x1fffffff,
        banks=(bank0 & 0x1fffffff, bank1 & 0x1fffffff), attachments=5,
    )
    expected = dict(zip(FIELDS, (
        0x414e5343, 1, 1, 0, 1, 2, 3, 0, 1, 1,
        1, 1, 1, 1, 1, 1, 1, 1, 1,
        1, 1, 1, 1, 1, 1,
        1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    ), strict=True))
    differences = {name: {"expected": expected[name], "actual": actual[name]}
                   for name in expected if actual[name] != expected[name]}
    receipt = dict(dsp_startup=dsp_startup, dol_sha256=hashlib.sha256(dol_data).hexdigest(), command=command,
                   elf_sha256=hashlib.sha256(args.elf.read_bytes()).hexdigest(),
                   mode="Wii", dsp="LLE interpreter", exit_code=process.returncode,
                   symbols=names, stop=stopped, raw_ram=data.hex(), actual=actual,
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
