#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
source bench.env
[[ "$BENCH_DATA_DIR" = /* ]] || BENCH_DATA_DIR="$PWD/$BENCH_DATA_DIR"
export BENCH_PHASE=${1:?usage: bench.sh <setup|verify|prove|sync|auth|size> [target]}
[[ "$BENCH_PHASE" != setup ]] || export BENCH_TRIALS=1
targets=${2:-all}
[[ "$targets" != all ]] || targets="$BENCH_TARGETS"

for name in $targets; do
    key_dir="$BENCH_DATA_DIR/$name"
    mkdir -p "$key_dir"
    (
        echo "$BENCH_CASE $name: $BENCH_PHASE"
        case "$name/$BENCH_PHASE" in
            */size)
                xonsh size/measure.xsh "$name" ;;
            classic/*)
                CLASSIC_KEY_DIR="$key_dir" go -C ablation test ./bench -run '^$' -bench '^BenchmarkSync$' -benchtime "${BENCH_TRIALS:-1}x" -timeout 0 ;;
            snarkblock/setup)
                python3 snarkblock/cargo.py run --release --example chunk_setup -- "${SNARKBLOCK_CHUNK_SIZE:-90}" "$key_dir"
                python3 snarkblock/cargo.py run --release --example chunk_setup -- "${SNARKBLOCK_HEAD_CHUNK_SIZE:-731}" "$key_dir" 1 ;;
            snarkblock/*)
                SNARKBLOCK_KEY_DIR="$key_dir" python3 snarkblock/cargo.py bench --bench bench -- --sample-size 20 ;;
            alpaca/*)
                cd alpaca/alpaca
                cargo run --release --example bench -- "$BENCH_PHASE" "$key_dir" ;;
            *) exit 2 ;;
        esac
    ) 2>&1 | tee "$key_dir/$BENCH_PHASE.log"
done
