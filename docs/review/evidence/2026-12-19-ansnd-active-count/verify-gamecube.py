#!/usr/bin/env python3
"""Read the exact production ANSND publication count probe from private GameCube Dolphin."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import time

FIELDS = (
    "marker", "pre_attach", "aram_ready", "attach_success", "before_publication",
    "idle_count", "idle_flags", "running_count", "running_flags", "part_stopped_count",
    "part_stopped_flags", "all_stopped_count", "all_stopped_flags", "postmix_callbacks",
)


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
               "-C", "Dolphin.Core.SerialPort1=0", "-C", "Dolphin.Core.DSPHLE=False", "-C", "Dolphin.DSP.EnableJIT=False", "-C", "Dolphin.DSP.Backend=No Audio Output"]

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
    if raw.count("Starting core = GameCube mode") != 1:
        raise RuntimeError("missing/duplicate GameCube boot")
    actual = dict(zip(FIELDS, struct.unpack(f">{len(FIELDS)}I", data), strict=True))
    expected = dict(zip(FIELDS[:-1], (
        0x414E534E, 0xFFFFFFFE, 1, 1, 0xFFFFFFFE,
        0, 0, 3, 0x90A080, 2, 0x00A080, 0, 0x002000,
    ), strict=True))
    differences = {name: {"expected": expected[name], "actual": actual[name]}
                   for name in expected if actual[name] != expected[name]}
    if actual["postmix_callbacks"] < 8:
        differences["postmix_callbacks"] = {"expected": "at least 8", "actual": actual["postmix_callbacks"]}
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
    parser.add_argument("--nm", type=Path, default=Path("/opt/devkitpro/devkitPPC/bin/powerpc-eabi-nm"))
    try:
        raise SystemExit(run(parser.parse_args()))
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        raise SystemExit(2)
