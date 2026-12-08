#!/usr/bin/env bash
# SPDX-License-Identifier: Zlib
set -euo pipefail

probe=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$probe/../.." && pwd -P)
arm_cc=${ARM_CC:-arm-none-eabi-gcc}
python=${PYTHON:-python3}
cargo=${CARGO:-cargo}
"$python" -c 'import elftools, unicorn'
command -v "$arm_cc" >/dev/null
command -v "$cargo" >/dev/null

out=$(mktemp -d "${TMPDIR:-/tmp}/starlet-abi.XXXXXX")
trap 'rm -rf -- "$out"' EXIT
target="$root/targets/armebv5te-nintendo-starlet.json"
cd "$root"
"$cargo" build --manifest-path "$probe/rust/Cargo.toml" --locked --release \
  --target-dir "$out" --target "$target" \
  -Z json-target-spec -Z build-std=core,alloc -Z build-std-features=compiler-builtins-mem

"$arm_cc" -march=armv5te -marm -mbig-endian -Os -std=c11 -Wall -Wextra -Werror \
  -ffreestanding -fno-stack-protector -fno-unwind-tables -fno-asynchronous-unwind-tables \
  -ffunction-sections -fdata-sections -nostdlib -static \
  -Wl,--gc-sections,--build-id=none,-z,noexecstack -Wl,-T,"$probe/fixture/probe.ld" \
  "$probe/fixture/probe.c" "$probe/fixture/hooks.S" \
  "$out/armebv5te-nintendo-starlet/release/libstarlet_abi_fixture.a" \
  -o "$out/probe.elf"

"$python" -B "$probe/test_replay.py" "$out/probe.elf"
