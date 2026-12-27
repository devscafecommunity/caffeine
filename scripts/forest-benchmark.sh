#!/usr/bin/env bash
# Forest benchmark: renders the fixed forest scene and writes one picture per camera, report.json and the project.
# Usage: scripts/forest-benchmark.sh [OUT_DIR]     (default: doppio/target/forest-benchmark)
#   DOPPIO_FOREST_WIDTH / DOPPIO_FOREST_HEIGHT change the resolution (default 1920x1080).
# Compare reports only when their `version` and resolution are the same and they come from the same machine.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${1:-$root/doppio/target/forest-benchmark}"
export CAFFEINE_CAPI_LIB="${CAFFEINE_CAPI_LIB:-$root/build/libcaffeine-capi.so}"
if [[ ! -f "$CAFFEINE_CAPI_LIB" ]]; then
    echo "missing $CAFFEINE_CAPI_LIB: build it with 'cmake --build build --target caffeine-capi -j'" >&2
    exit 1
fi
mkdir -p "$out"
export DOPPIO_FOREST_BENCHMARK="$(cd "$out" && pwd)"
cd "$root/doppio"
cargo test -p doppio-ui --lib forest_benchmark -- --nocapture
echo "Pictures, report.json and project/Scenes/forest.caf are in $DOPPIO_FOREST_BENCHMARK"
