#!/usr/bin/env python3
"""Check collection choices on the host and in pinned Wii target objects."""

import argparse
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "tests/wii-std-collections/adapter.rs"
TARGET = ROOT / "targets/powerpc-nintendo-none.json"


def check_symbols(case, symbols):
    # Require a real definition. Empty nm output must not pass a negative check.
    lines = symbols.splitlines()
    if not any(line.endswith(f" T adapter::{case}_case") for line in lines):
        raise ValueError(f"{case}: missing compiled consumer")
    has_seed = any(line.endswith("U std::sys::random::hashmap_random_keys") for line in lines)
    has_bytes = any("U " in line and "SystemRng" in line and "fill_bytes" in line for line in lines)
    if case == "ordered" and (has_seed or has_bytes or "RandomState" in symbols):
        raise ValueError("ordered: unexpected dependency on randomness")
    if case in ("map", "set") and not has_seed:
        raise ValueError(f"{case}: expected the pinned hash seed call")
    if case == "system_rng" and not has_bytes:
        raise ValueError("system_rng: expected the pinned byte provider call")


def check(toolchain, nm):
    compiler = subprocess.check_output(
        [sys.executable, ROOT / "scripts/build-wii-std-sysroot.py", "--toolchain", toolchain],
        text=True,
    ).strip()
    rustc = [compiler, "--edition=2024", SOURCE]
    with tempfile.TemporaryDirectory(dir=ROOT / "target/wii-std") as directory:
        host = Path(directory) / "host"
        subprocess.run([*rustc, "--test", "-o", host], check=True)
        subprocess.run([host], check=True)
        for case in ("map", "set", "system_rng", "ordered"):
            obj = Path(directory) / (case + ".o")
            subprocess.run(
                [*rustc, "-Zunstable-options", "--target", TARGET, "--crate-type=lib",
                 "--emit=obj", "-Copt-level=2", "-Cpanic=abort", "--cfg", case, "-o", obj],
                check=True,
            )
            symbols = subprocess.check_output([nm, "--demangle", obj], text=True)
            check_symbols(case, symbols)
            print(f"PowerPC object: {case} OK", flush=True)
    print("Host tests and target symbol checks only. No Dolphin or Wii execution.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--toolchain", default="nightly")
    parser.add_argument("--llvm-nm", default="llvm-nm")
    args = parser.parse_args()
    nm = shutil.which(args.llvm_nm)
    if nm is None:
        parser.error("set --llvm-nm to the LLVM symbol reader")
    try:
        check(args.toolchain, nm)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Wii std collections check failed: {error}\n")


if __name__ == "__main__":
    main()
