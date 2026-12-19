#!/usr/bin/env python3
"""Verify production ANSND attach_registered in private GameCube Dolphin."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import time

# Use the shared trace decoder from the SDK checkout.
sys.path.insert(0, str(Path(__file__).resolve().parents[4] / "probes/ansnd-active-count"))
from dsp_startup_trace import verify_dsp_startup

FIELDS = (
    "marker", "registration_initially_empty", "first_attach_32", "rate_32",
    "first_dma_off_before_start", "callback_a_prestart", "first_start",
    "callback_a_after_start", "callback_b_not_selected_first", "first_retired",
    "first_dma_off", "detached_replace_returned_a", "detached_not_ready", "callback_b_still_quiet",
    "second_attach_48", "rate_48", "second_dma_off_before_start", "callback_b_prestart_quiet",
    "callback_b_after_start", "callback_a_is_stale", "second_retired", "clear_returned_b",
    "third_attach_without_callback", "third_voice_publication", "third_no_stale_audio_callback",
    "third_retired", "third_dma_off", "third_detached_not_ready",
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
        if name in {"STARTUP_RESULT", "startup_probe_complete"}:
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
               "-C", "Dolphin.Core.SerialPort1=0", "-C", "Dolphin.Core.DSPHLE=False",
               "-C", "Dolphin.DSP.EnableJIT=False", "-C", "Dolphin.DSP.CaptureLog=True", "-C", "Dolphin.DSP.Backend=No Audio Output"]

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
                data = debugger.memory(names["STARTUP_RESULT"], 4 * (len(FIELDS) + 3))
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
    if "| LLE" not in raw:
        raise RuntimeError("missing LLE DSP configuration evidence")
    if process.returncode != 0:
        raise RuntimeError(f"Dolphin did not shut down cleanly: {process.returncode}")
    words = struct.unpack(f">{len(FIELDS) + 3}I", data)
    actual = dict(zip(FIELDS, words[:-3], strict=True))
    work, bank0, bank1 = words[-3:]
    if not all(0x80000000 <= address < 0x81800000 for address in (work, bank0, bank1)):
        raise RuntimeError("missing cached MEM1 callback addresses")
    dsp_startup = verify_dsp_startup(
        trace_dir / "dsp.pcap", work=work & 0x1fffffff,
        banks=(bank0 & 0x1fffffff, bank1 & 0x1fffffff), attachments=3,
    )
    expected = dict(zip(FIELDS, (
        0x41524547, 1, 1, 1,
        1, 0, 1,
        1, 0, 1,
        1, 1, 1, 0,
        1, 1, 1, 1,
        1, 1, 1, 1,
        1, 1, 1,
        1, 1, 1,
    ), strict=True))
    differences = {name: {"expected": expected[name], "actual": actual[name]}
                   for name in FIELDS if actual[name] != expected[name]}
    receipt = dict(dsp_startup=dsp_startup, dol_sha256=hashlib.sha256(dol_data).hexdigest(), command=command,
                   elf_sha256=hashlib.sha256(args.elf.read_bytes()).hexdigest(),
                   mode="GameCube", dsp="LLE interpreter", symbols=names, stop=stopped, exit_code=process.returncode, raw_ram=data.hex(), actual=actual,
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
