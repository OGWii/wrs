#!/usr/bin/env python3
"""Read the exact production ANSND ADPCM address probe from private Wii Dolphin."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import os
import time

ROWS = 6
FRAMES = 240
REPORT_WORDS = 4 + ROWS * 4
RESULT = "ANSND_ADPCM_REPORT"
PCM = "ANSND_ADPCM_PCM"
STOP = "ansnd_adpcm_complete"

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
        if name in {RESULT, PCM, STOP}:
            if name in names:
                raise RuntimeError(f"duplicate ELF symbol: {name}")
            names[name] = int(address, 16)
    if set(names) != {RESULT, PCM, STOP}:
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
                debugger.breakpoint(names[STOP])
                debugger.send("c")
                stopped = debugger.stopped_at(names[STOP], 30)
                data = debugger.memory(names[RESULT], 4 * REPORT_WORDS)
                pcm = debugger.memory(names[PCM], 2 * ROWS * FRAMES)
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
    report = struct.unpack(f">{REPORT_WORDS}I", data)
    header = report[:4]
    rows = [report[start:start + 4] for start in range(4, len(report), 4)]
    decoded = struct.unpack(f">{ROWS * FRAMES}h", pcm)
    samples = [decoded[start:start + FRAMES] for start in range(0, len(decoded), FRAMES)]
    prefix = [row[:24] for row in samples]
    expected_addresses = [
        (2, 15, 0, 0), (2, 15, 0, 0), (2, 18, 0, 0), (2, 18, 0, 0),
        (2, 15, 3, 4096), (2, 15, 3, 61440),
    ]
    # Coefficients (1024, 1024) and zero residuals preserve equal histories.
    # With a half-volume mix, history 4096 gives output 2048. A second-frame
    # residual is +7 or -7 at scale 12. Add it to 4096, clip to i16, then halve.
    prefix_14 = (2048,) * 14
    whole_frame = prefix_14 + (0,) * (FRAMES - 14)
    positive_guard = prefix_14 + (16383,) + (0,) * (FRAMES - 15)
    negative_guard = prefix_14 + (-12288,) + (0,) * (FRAMES - 15)
    positive_loop = (2048,) * FRAMES
    negative_loop = prefix_14 + (-2048,) * (FRAMES - 14)
    checks = {
        "attach_capture_retire": header == (0x4144504D, 1, ROWS, 1),
        "packed_start_end_loop_history": rows == expected_addresses,
        "declared_frame_exact_despite_both_guards": samples[0] == samples[1] == whole_frame,
        "c_end_equivalent_reads_positive_guard": samples[2] == positive_guard,
        "c_end_equivalent_reads_negative_guard": samples[3] == negative_guard,
        "loop_restores_positive_history": samples[4] == positive_loop,
        "loop_restores_negative_history": samples[5] == negative_loop,
    }
    receipt = dict(dol_sha256=hashlib.sha256(dol_data).hexdigest(), command=command,
                   elf_sha256=hashlib.sha256(args.elf.read_bytes()).hexdigest(),
                   mode="Wii", dsp="LLE interpreter", exit_code=process.returncode,
                   symbols=names, stop=stopped, report_header=header, address_rows=rows,
                   first_24_left_samples=prefix,
                   final_8_left_samples=[row[-8:] for row in samples],
                   sample_sha256=[hashlib.sha256(pcm[i:i + FRAMES * 2]).hexdigest()
                                  for i in range(0, len(pcm), FRAMES * 2)],
                   checks=checks, passed=all(checks.values()))
    (run_dir / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0 if receipt['passed'] else 1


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
