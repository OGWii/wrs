#!/bin/sh
# Build the read-only pinned native reference with the prebuilt libogc2 base archives.
set -eu
if [ "$#" -lt 4 ] || [ "$#" -gt 6 ]; then
    echo "Usage: $0 WRS LIBANSND LIBOGC2 WORK [SOURCE_RATE [PROFILE]]" >&2
    exit 2
fi
sdk=$(cd "$1" && pwd)
reference=$(cd "$2" && pwd)
libogc2=$(cd "$3" && pwd)
work=$(cd "$4" && pwd)
fixture="$sdk/probes/ansnd-pcm-parity"
source_rate=${5-48000}
case "$source_rate" in
    24000|32000|48000|96000) ;;
    *)
        echo "SOURCE_RATE must be 24000, 32000, 48000, or 96000" >&2
        exit 2
        ;;
esac
profile=${6-single}
case "$profile" in
    single) profile_code=0 ;;
    clip) profile_code=1 ;;
    order-a) profile_code=2 ;;
    order-b) profile_code=3 ;;
    gains) profile_code=4 ;;
    loop) profile_code=5 ;;
    loop-exit) profile_code=6 ;;
    adpcm) profile_code=7 ;;
    adpcm-end) profile_code=8 ;;
    adpcm-stream) profile_code=9 ;;
    adpcm-starve) profile_code=10 ;;
    adpcm-restart) profile_code=11 ;;
    adpcm-loop) profile_code=12 ;;
    adpcm-loop-exit) profile_code=13 ;;
    adpcm-half-rate) profile_code=14 ;;
    adpcm-half-rate-end) profile_code=15 ;;
    pcm-32k) profile_code=16 ;;
    pcm-96k) profile_code=17 ;;
    pcm-stereo) profile_code=18 ;;
    pcm-mono8) profile_code=19 ;;
    pcm-stereo8) profile_code=20 ;;
    pcm-delay) profile_code=21 ;;
    pcm-delay-long) profile_code=22 ;;
    pcm-pause) profile_code=23 ;;
    pcm-live-gain) profile_code=24 ;;
    *)
        echo "PROFILE must be single, clip, order-a, order-b, gains, loop, loop-exit, adpcm, adpcm-end, adpcm-stream, adpcm-starve, adpcm-restart, adpcm-loop, adpcm-loop-exit, adpcm-half-rate, adpcm-half-rate-end, pcm-32k, pcm-96k, pcm-stereo, pcm-mono8, pcm-stereo8, pcm-delay, pcm-delay-long, pcm-pause, or pcm-live-gain" >&2
        exit 2
        ;;
esac
if [ "$profile" = pcm-32k ] && [ "$source_rate" != 32000 ]; then
    echo "The pcm-32k profile requires a 32000 Hz source" >&2
    exit 2
elif [ "$profile" != pcm-32k ] && [ "$source_rate" = 32000 ]; then
    echo "The 32000 Hz source is only supported by pcm-32k" >&2
    exit 2
fi
if [ "$profile" = pcm-96k ] && [ "$source_rate" != 96000 ]; then
    echo "The pcm-96k profile requires a 96000 Hz source" >&2
    exit 2
elif [ "$profile" != pcm-96k ] && [ "$source_rate" = 96000 ]; then
    echo "The 96000 Hz source is only supported by pcm-96k" >&2
    exit 2
fi
if [ "$profile_code" -ge 18 ] && [ "$source_rate" != 48000 ]; then
    echo "The $profile profile requires a 48000 Hz source" >&2
    exit 2
fi
if [ "$profile_code" -ge 14 ] && [ "$profile_code" -le 15 ] && [ "$source_rate" != 24000 ]; then
    echo "The $profile profile requires a 24000 Hz source" >&2
    exit 2
fi
if [ "$profile_code" -ne 0 ] && [ "$profile_code" -lt 14 ] && [ "$source_rate" != 48000 ]; then
    if [ "$profile" = loop ]; then
        echo "The loop profile requires a 48000 Hz source" >&2
    elif [ "$profile" = loop-exit ]; then
        echo "The loop-exit profile requires a 48000 Hz source" >&2
    elif [ "$profile" = adpcm ]; then
        echo "The ADPCM profile requires a 48000 Hz source" >&2
    elif [ "$profile" = adpcm-loop-exit ]; then
        echo "The ADPCM-loop-exit profile requires a 48000 Hz source" >&2
    elif [ "$profile" = adpcm-loop ]; then
        echo "The ADPCM-loop profile requires a 48000 Hz source" >&2
    elif [ "$profile" = adpcm-restart ]; then
        echo "The ADPCM-restart profile requires a 48000 Hz source" >&2
    elif [ "$profile" = adpcm-starve ]; then
        echo "The ADPCM-starve profile requires a 48000 Hz source" >&2
    elif [ "$profile" = adpcm-stream ]; then
        echo "The ADPCM-stream profile requires a 48000 Hz source" >&2
    elif [ "$profile" = adpcm-end ]; then
        echo "The ADPCM-end profile requires a 48000 Hz source" >&2
    else
        echo "The multivoice profiles require a 48000 Hz source" >&2
    fi
    exit 2
fi
: "${DEVKITPRO:?Set DEVKITPRO}"
: "${DEVKITPPC:?Set DEVKITPPC}"
test "$(git -C "$reference" rev-parse HEAD)" = 2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7
test "$(git -C "$libogc2" rev-parse HEAD)" = 17ad8523181bc71258c4eb4ac4aacdd5169298ac
test -z "$(git -C "$reference" status --porcelain)"
test -z "$(git -C "$libogc2" diff HEAD --name-only)"
mkdir "$work/pcm-c" "$work/pcm-c/dsp" "$work/pcm-c/generated"
cd "$work/pcm-c"
ln -s "$reference/src/dspmixer.s" dsp/dspmixer.s
rustc --edition 2024 "$sdk/crates/media/ansnd/build.rs" -o assemble-mixer
OUT_DIR="$PWD/generated" ./assemble-mixer
python3 -B - <<'PY'
import hashlib
from pathlib import Path

root = Path("generated")
data = (root / "dspmixer.bin").read_bytes()
if (len(data), hashlib.sha256(data).hexdigest()) != (
    1184, "28bdcc1abb9083df745187ad9beac5e1e4823e628d8a2a6590a823f0d442823b"
):
    raise SystemExit("C DSP source did not reproduce the pinned upstream digest")
lines = [", ".join(f"0x{b:02x}" for b in data[i:i+16]) for i in range(0, len(data), 16)]
(root / "dspmixer.h").write_text(
    "static const unsigned char dspmixer[] __attribute__((aligned(32))) = {\n"
    + ",\n".join(lines)
    + "\n};\nstatic const unsigned dspmixer_size = sizeof(dspmixer);\n"
)
PY
for spec in wii:mrvl:HW_RVL cube:mogc:HW_DOL; do
    target=${spec%%:*}
    rest=${spec#*:}
    machine=${rest%:*}
    define=${rest#*:}
    cc="$DEVKITPPC/bin/powerpc-eabi-gcc"
    "$cc" "-$machine" -O2 -mcpu=750 -meabi -mhard-float -DGEKKO "-D$define" \
        -fno-math-errno -I"$libogc2/include" -I"$reference/include" -I"$PWD/generated" \
        -c "$reference/src/ansndlib.c" -o "$target-reference.o"
    "$cc" "-$machine" -O2 -mcpu=750 -meabi -mhard-float -DGEKKO "-D$define" \
        "-DANSND_TEST_SOURCE_RATE=$source_rate" "-DANSND_TEST_PROFILE=$profile_code" \
        -I"$libogc2/include" -I"$reference/include" "$fixture/oracle.c" "$target-reference.o" \
        -L"$libogc2/lib/$target" -Wl,--gc-sections -logc -lm -o "c-$target.elf"
    "$DEVKITPRO/tools/bin/elf2dol" "c-$target.elf" "c-$target.dol"
done
