#!/usr/bin/env bash
# Test only private files created here. Never use a real storage device.
set -euo pipefail
cd "$(dirname "$0")/.."
command -v mkfs.exfat >/dev/null
command -v fsck.exfat >/dev/null
tmp=$(mktemp -d)
trap 'rm -r -- "$tmp"' EXIT
for sector in 512 1024 2048 4096; do
    fixture="$tmp/exfat-$sector.img"
    truncate -s 32M "$fixture"
    mkfs.exfat -q -s "$sector" -c 4096 "$fixture"
    fsck.exfat -n "$fixture"
    OGC_EXFAT_TEST_IMAGE="$fixture" OGC_EXFAT_TEST_SECTOR="$sector" \
        cargo test --locked -p ogc-exfat test_exfatprogs_image_when_supplied -- --ignored
    fsck.exfat -n "$fixture"
done
