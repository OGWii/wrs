#!/usr/bin/env python3
"""Build and replay the opt-in Wii mailbox ordering probe.

From the SDK root, set sdk=$PWD and cd probes/tuxedo-mailbox-order.
Generate the local lock offline; repository convention does not track it:
  cargo +nightly-2026-10-05 generate-lockfile --offline
  RUSTFLAGS="--check-cfg=cfg(gamecube) -C linker=rust-lld -C linker-flavor=ld.lld -C panic=abort -C link-arg=-T$sdk/targets/powerpc-nintendo-none.ld" \
    cargo +nightly-2026-10-05 build --locked --offline --release \
    --target "$sdk/targets/powerpc-nintendo-none.json" \
    -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem -Zjson-target-spec

Use the SDK xtask elf-to-dol command on target/powerpc-nintendo-none/release/
tuxedo-mailbox-order (or the same path under CARGO_TARGET_DIR). Pass the ELF
and DOL to this checker together, plus an SDK xtask executable, headless
Dolphin with Unix GDB socket support, and --support pointing at the local
WeeToolz hbc-rs/tools directory containing dolphin_test_support.py.
--run must name a new, short private directory (the Unix socket path is capped).
No hardware, physical console, adapter, or user Dolphin profile is used.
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
    "marker", "receiver_entered", "word_at_send_return", "received_word",
    "sender_join", "receiver_join", "joined_empty", "initial_empty",
    "filled", "full_rejected", "fifo_wrap", "drained",
)
WORD = 0x11223344
EXPECTED = dict(zip(FIELDS, (0x4D424F58, 1, WORD, WORD, 41, 42, 1, 1, 1, 1, 1, 1), strict=True))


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
        if name in {"MAILBOX_RESULT", "mailbox_complete"}:
            if name in names:
                raise RuntimeError(f"duplicate ELF symbol: {name}")
            names[name] = int(address, 16)
    if len(names) != 2:
        raise RuntimeError("missing completion or RAM result symbol")
    if re.search(r"ogc_(?:system|ios|ipc|exi(?!t)|std_runtime)|sys_pre_main|__wii_std_", nm):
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
                debugger.breakpoint(names["mailbox_complete"])
                debugger.send("c")
                stopped = debugger.stopped_at(names["mailbox_complete"], 8)
                data = debugger.memory(names["MAILBOX_RESULT"], 4 * len(FIELDS))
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
    if raw.count("Starting core = Wii mode") != 1:
        raise RuntimeError("missing/duplicate Wii boot")
    # This is a negative trace check, not a claim about Dolphin's own IOS boot.
    # Both the guest link check and control data are independently required.
    if re.search(r"/dev/(?:stm|es|fs|net|usb)|Opening device|IPCCommand", raw, re.I):
        raise RuntimeError("unexpected emulated service in captured trace")
    actual = dict(zip(FIELDS, struct.unpack(f">{len(FIELDS)}I", data), strict=True))
    differences = {name: {"expected": EXPECTED[name], "actual": value}
                   for name, value in actual.items() if value != EXPECTED[name]}
    diagnostic_red = differences == {"word_at_send_return": {"expected": WORD, "actual": 0}}
    receipt = dict(dol_sha256=hashlib.sha256(dol_data).hexdigest(), command=command,
                   symbols=names, stop=stopped, raw_ram=data.hex(), actual=actual,
                   differences=differences, diagnostic_red=diagnostic_red, passed=not differences)
    (run_dir / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0 if (diagnostic_red if args.expect_red else not differences) else 1


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for flag in ("dol", "elf", "dolphin", "support", "xtask", "run"):
        parser.add_argument(f"--{flag}", type=Path, required=True)
    parser.add_argument("--nm", type=Path, default=Path("/opt/devkitpro/devkitPPC/bin/powerpc-eabi-nm"))
    parser.add_argument("--expect-red", action="store_true", help="Require exactly the historical ordering failure")
    try:
        raise SystemExit(run(parser.parse_args()))
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        raise SystemExit(2)
