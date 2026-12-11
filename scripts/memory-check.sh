#!/usr/bin/env bash
# Reproducible memory verification for the JavaScript heap/runtime.
#
# Runs the GC/liveness test suite and the allocation-counting microbenchmarks in
# release mode. The examples use a counting global allocator, so the reported
# bytes are measured allocations rather than estimates.
#
# Usage:
#   scripts/memory-check.sh [output-dir]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-$ROOT/target/memory-report}"
mkdir -p "$OUT"

echo "== GC / liveness tests =="
cargo test -p pingnative-js-runtime --test gc_semantics 2>&1 | tee "$OUT/gc-tests.txt"

for example in measure measure_heap measure_gc; do
  echo "== $example =="
  cargo run --release --quiet -p pingnative-js-runtime --example "$example" \
    2>&1 | tee "$OUT/$example.txt"
done

echo
echo "Memory report written to $OUT"
