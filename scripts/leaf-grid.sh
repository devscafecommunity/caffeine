#!/usr/bin/env bash
# Leaf grid: renders every kind of leaf alone, from fixed angles, and lays the pictures out as one sheet.
# Usage: scripts/leaf-grid.sh [OUT_DIR]     (default: doppio/target/leaf-grid; needs ImageMagick for the sheet)
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${1:-$root/doppio/target/leaf-grid}"
export CAFFEINE_CAPI_LIB="${CAFFEINE_CAPI_LIB:-$root/build/libcaffeine-capi.so}"
if [[ ! -f "$CAFFEINE_CAPI_LIB" ]]; then
    echo "missing $CAFFEINE_CAPI_LIB: build it with 'cmake --build build --target caffeine-capi -j'" >&2
    exit 1
fi
mkdir -p "$out"
export DOPPIO_LEAF_GRID="$(cd "$out" && pwd)"
(cd "$root/doppio" && cargo test -p doppio-ui --lib leaf_grid -- --nocapture)
magick montage -label '%t' "$DOPPIO_LEAF_GRID"/cells/*.png -tile 6x -geometry +4+4 -pointsize 13 \
    "$DOPPIO_LEAF_GRID/leaf-grid.png"
echo "The sheet is $DOPPIO_LEAF_GRID/leaf-grid.png"
