#!/usr/bin/env python3
"""Replay the opt-in startup-IP probe in private Wii Dolphin via RAM.

Build probes/startup-ip-ram using the normal Wii target and linker script
with a frozen offline standalone lock. Convert its ELF with SDK xtask.
Supply both files and the existing WeeToolz dolphin_test_support tools.
--run must name a new short private directory (Unix GDB socket limit).
Named value mismatches return 1; bad launch, binary, stop or trace return 2.
No adapter, device, user profile or network is required.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
import sys
import time

FIELDS = (
    "marker", "address", "starts", "queries", "waits", "local_timeout",
    "ios_timeout", "transport_error", "zero_only_result",
    "zero_queries", "zero_waits",
)
EXPECTED = dict(zip(FIELDS, (
    0x53544152, 0xC0A80203, 1, 3, 2, -116, -116, -76, -116, 101, 100,
), strict=True))
SIGNED = frozenset(("local_timeout", "ios_timeout", "transport_error", "zero_only_result"))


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
    if re.search(r"ogc_(?:system|ios|ipc|exi(?!t)|std_runtime|network)|sys_pre_main|__wii_std_", nm):
        raise RuntimeError("unexpected broad runtime, device, or IOS linkage")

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
    file_log = run_dir / "Logs" / "dolphin.log"
    service_trace = raw + (file_log.read_text(errors="replace") if file_log.exists() else "")
    if raw.count("Starting core = Wii mode") != 1:
        raise RuntimeError("missing/duplicate Wii boot")
    # This is a negative trace check, not a claim about Dolphin's own IOS boot.
    # Both the guest link check and control data are independently required.
    if re.search(r"/dev/(?:stm|es|fs|net|usb)|Opening device|IPCCommand", service_trace, re.I):
        raise RuntimeError("unexpected emulated service in captured trace")
    actual = dict(zip(FIELDS, struct.unpack(f">{len(FIELDS)}I", data), strict=True))
    for name in SIGNED:
        if actual[name] & 0x80000000:
            actual[name] -= 1 << 32
    differences = {name: {"expected": EXPECTED[name], "actual": value}
                   for name, value in actual.items() if value != EXPECTED[name]}
    receipt = dict(dol_sha256=hashlib.sha256(dol_data).hexdigest(), command=command,
                   symbols=names, stop=stopped, raw_ram=data.hex(), actual=actual,
                   no_service_symbols=True, no_guest_service_trace=True,
                   differences=differences, passed=not differences)
    (run_dir / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0 if not differences else 1


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for flag in ("dol", "elf", "dolphin", "support", "xtask", "run"):
        parser.add_argument(f"--{flag}", type=Path, required=True)
    parser.add_argument("--nm", type=Path, default=Path("/opt/devkitpro/devkitPPC/bin/powerpc-eabi-nm"))
    try:
        raise SystemExit(run(parser.parse_args()))
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        raise SystemExit(2)
