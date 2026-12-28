#!/usr/bin/env bash
# Builds every example project with Doppio's own tools, reopens it and takes a picture from each of its cameras.
# Usage: scripts/build-examples.sh [OUT_DIR]     (default: doppio/target/examples)
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${1:-$root/doppio/target/examples}"
export CAFFEINE_CAPI_LIB="${CAFFEINE_CAPI_LIB:-$root/build/libcaffeine-capi.so}"
if [[ ! -f "$CAFFEINE_CAPI_LIB" ]]; then
    echo "missing $CAFFEINE_CAPI_LIB: build it with 'cmake --build build --target caffeine-capi -j'" >&2
    exit 1
fi
mkdir -p "$out"
export DOPPIO_EXAMPLES_OUT="$(cd "$out" && pwd)"
cd "$root/doppio"
cargo test -p doppio-ui --lib examples_build_with_the_editor_tools -- --nocapture
echo "The projects and their pictures are in $DOPPIO_EXAMPLES_OUT"
