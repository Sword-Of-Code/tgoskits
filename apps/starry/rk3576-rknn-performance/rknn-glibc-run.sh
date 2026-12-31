#!/bin/sh
# Runs each model alone, then both at once on separate NPU cores. rknn-bench is
# started through the glibc loader stored next to it.
set -eu
RUNS=${RUNS:-50}
CORE_A=${CORE_A:-0}
CORE_B=${CORE_B:-1}
A=$1
B=$2

bench() {
    ./glibc/lib/ld-linux-aarch64.so.1 --library-path "$PWD/glibc/lib:$PWD" ./rknn-bench "$@"
}

output_hash() {
    sed -n 's/.*output_hash=\([0-9a-f]*\).*/\1/p' "$1"
}

bench "$A" --runs "$RUNS" --core "$CORE_A" --label A-single > a-single.txt
bench "$B" --runs "$RUNS" --core "$CORE_B" --label B-single > b-single.txt
bench "$A" --runs "$RUNS" --core "$CORE_A" --label A-concurrent \
    --expect "$(output_hash a-single.txt)" --trace > a-concurrent.txt &
PID_A=$!
bench "$B" --runs "$RUNS" --core "$CORE_B" --label B-concurrent \
    --expect "$(output_hash b-single.txt)" --trace > b-concurrent.txt &
PID_B=$!
wait "$PID_A"
wait "$PID_B"
cat a-single.txt b-single.txt a-concurrent.txt b-concurrent.txt
