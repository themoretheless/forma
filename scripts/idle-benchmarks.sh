#!/usr/bin/env bash
# Nine measurements matching the Wave 7B baseline. Keep each run's raw output and admission load.
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:-.forma/perf/idle-$(date +%Y%m%d-%H%M%S)}"
mkdir -p "$out"
git rev-parse HEAD > "$out/revision.txt"
swift -e 'import Metal; guard let d = MTLCreateSystemDefaultDevice() else { fatalError("Metal device unavailable") }; print(d.name)' > "$out/metal.txt"
cargo build --locked --release -p forma --features native --example runtime_load_phases --example multicontrol_perf --example gpu_scene_bench --example window_bench
npm --prefix packages/svet run build:package
measure() {
  local label="$1" deadline=$((SECONDS + 480)) load
  shift
  while true; do
    load=$(sysctl -n vm.loadavg)
    if awk -v n="$(awk '{print $2}' <<<"$load")" 'BEGIN {exit !(n > 0 && n < 1)}'; then break; fi
    if (( SECONDS >= deadline )); then
      echo "No idle window for $label: $load" | tee -a "$out/admission.log"
      return 1
    fi
    sleep 10
  done
  echo "$(date -u +%FT%TZ) $label $load" | tee -a "$out/admission.log"
  "$@" 2>&1 | tee "$out/$label.log"
}
measure transport node scripts/transport-fixture.mjs "$out/transport" 1,8,32,96,256
measure runtime env FORMA_TRANSPORT_DIR="$out/transport" target/release/examples/runtime_load_phases 8 32 96 256
measure raster target/release/examples/multicontrol_perf 8 32 96 256
measure gpu env FORMA_BENCH_CONTROLS=8,32,96,256 FORMA_BENCH_FRAMES=200 target/release/examples/gpu_scene_bench
measure window target/release/examples/window_bench bench/fixtures/window-256/scene.ui bench/fixtures/window-256/Button.ui 1280 800 20
measure compiler node scripts/compiler-bench.mjs "$out/compiler"
measure session node scripts/compiler-session-bench.mjs "$out/session"
measure studio node scripts/studio-tools-bench.mjs "$out/studio"
measure svet npm --prefix packages/svet run bench:scaling
