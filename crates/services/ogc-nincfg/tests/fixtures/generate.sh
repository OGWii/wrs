#!/bin/sh
# Compile the original layouts for PowerPC and extract synthetic records.
set -eu
if [ "$#" -ne 3 ]; then
    echo "usage: $0 NINTENDONT_INCLUDE_DIR USB_LOADER_GX_GAMECUBE_DIR OUTPUT_DIR" >&2
    echo "Set LIBOGC_INCLUDE to the directory containing gctypes.h." >&2
    exit 2
fi
nin=$1
gx=$2
out=$3
: "${LIBOGC_INCLUDE:?set LIBOGC_INCLUDE to libogc's gctypes.h directory}"
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT HUP INT TERM
mkdir -p -- "$out"

emit() {
    name=$1
    shift
    "${PPC_CC:-powerpc-eabi-gcc}" -std=gnu11 -DGEKKO -DHW_RVL -ffreestanding -fno-lto \
        -c "$here/layout-probe.c" -o "$tmp/layout-probe.o" "$@"
    "${PPC_OBJCOPY:-powerpc-eabi-objcopy}" -j .nincfg -O binary \
        "$tmp/layout-probe.o" "$tmp/$name.bin"
    test "$(wc -c < "$tmp/$name.bin")" -eq 548
}

emit nintendont-v11 -I"$nin"
emit usbloader-gx-v10 -DUSB_LOADER_GX -I"$gx" -I"$LIBOGC_INCLUDE"
cp -- "$tmp/nintendont-v11.bin" "$tmp/usbloader-gx-v10.bin" "$out/"
