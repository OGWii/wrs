#!/usr/bin/env python3
"""Verify detached production ANSND Layout::bundled in private GameCube Dolphin."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import time

FIELDS = (
    "marker", "program_virtual", "program_physical", "program_bytes", "work_virtual",
    "bank0_virtual", "bank1_virtual", "descriptor_iram_physical", "descriptor_iram_bytes",
    "descriptor_iram_addr", "descriptor_dram_physical", "descriptor_dram_bytes",
    "descriptor_dram_addr", "init_vector", "resume_vector", "callback_bindings",
    "descriptor_remains_detached", "missing_callback_guard", "overlap_guard_mask",
    "alignment_guard_mask", "range_guard_mask", "gamecube_mem1_guard_mask",
    "exact_mem1_boundary_mask", "adjacent_disjoint_regions",
)
MIXER_SHA256 = "28bdcc1abb9083df745187ad9beac5e1e4823e628d8a2a6590a823f0d442823b"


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
                actual = dict(zip(FIELDS, struct.unpack(f">{len(FIELDS)}I", data), strict=True))
                virtual = actual["program_virtual"]
                read_safe = (
                    actual["marker"] == 0x424E444C
                    and actual["program_bytes"] == 1184
                    and 0x80000000 <= virtual <= 0x81800000 - 1184
                    and virtual % 32 == 0
                )
                mixer = debugger.memory(virtual, 1184) if read_safe else b""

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
    if process.returncode != 0:
        raise RuntimeError(f"Dolphin did not shut down cleanly: {process.returncode}")
    code = actual["program_virtual"] - 0x80000000
    work = actual["work_virtual"] - 0x80000000
    bank0 = actual["bank0_virtual"] - 0x80000000
    bank1 = actual["bank1_virtual"] - 0x80000000
    checks = {
        "valid_aligned_guest_blob": read_safe,
        "full_padded_blob_matches_recorded_reference": hashlib.sha256(mixer).hexdigest() == MIXER_SHA256,
        "expected_tail_padding": len(mixer) == 1184 and mixer[1160:] == bytes(24),
        "expected_vector_instructions": (
            mixer[0x10 * 2:0x10 * 2 + 6] == bytes.fromhex("0e0002bf020a")
            and mixer[0x15 * 2:0x15 * 2 + 6] == bytes.fromhex("0e0102bf020a")
        ),
        "physical_code_mapping": actual["program_physical"] == code,
        "program_length": actual["program_bytes"] == 1184,
        "detached_descriptor_iram": (
            actual["descriptor_iram_physical"], actual["descriptor_iram_bytes"], actual["descriptor_iram_addr"]
        ) == (code, 1184, 0),
        "detached_descriptor_dram": (
            actual["descriptor_dram_physical"], actual["descriptor_dram_bytes"], actual["descriptor_dram_addr"]
        ) == (work, 8192, 0),
        "detached_descriptor_entry_vectors": (actual["init_vector"], actual["resume_vector"]) == (0x10, 0x15),
        "distinct_callback_binding": actual["callback_bindings"] == 1,
        "descriptor_remains_detached": actual["descriptor_remains_detached"] == 1,
        "all_three_missing_callback_guards": actual["missing_callback_guard"] == 1,
        "aligned_disjoint_live_regions": (
            all(start > 0 and start % 32 == 0 and start + size <= 0x01800000
                for start, size in [(code, 1184), (work, 8192), (bank0, 960), (bank1, 960)])
            and (code + 1184 <= work or bank1 + 960 <= code)
            and actual["adjacent_disjoint_regions"] == 1
        ),
        "four_overlap_controls": actual["overlap_guard_mask"] == 0xF,
        "four_alignment_or_zero_controls": actual["alignment_guard_mask"] == 0xF,
        "four_boundary_or_overflow_controls": actual["range_guard_mask"] == 0xF,
        "three_gamecube_address_space_controls": actual["gamecube_mem1_guard_mask"] == 0x7,
        "two_exact_upper_edge_controls": actual["exact_mem1_boundary_mask"] == 0x3,
    }
    differences = [name for name, passed in checks.items() if not passed]
    (run_dir / "guest-mixer.bin").write_bytes(mixer)
    receipt = dict(dol_sha256=hashlib.sha256(dol_data).hexdigest(), command=command,
                   symbols=names, stop=stopped, exit_code=process.returncode, raw_ram=data.hex(), actual=actual,
                   mixer_sha256=hashlib.sha256(mixer).hexdigest(), checks=checks,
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
