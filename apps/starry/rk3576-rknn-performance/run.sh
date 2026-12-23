#!/bin/sh
# Runs each model alone, then both at once on separate NPU cores.
set -eu
BENCH=${BENCH:-./rknn-bench}
RUNS=${RUNS:-50}
CORE_A=${CORE_A:-0}
CORE_B=${CORE_B:-1}
A=$1
B=$2

output_hash() {
    sed -n 's/.*output_hash=\([0-9a-f]*\).*/\1/p' "$1"
}

"$BENCH" "$A" --runs "$RUNS" --core "$CORE_A" --label A-single > a-single.txt
"$BENCH" "$B" --runs "$RUNS" --core "$CORE_B" --label B-single > b-single.txt
"$BENCH" "$A" --runs "$RUNS" --core "$CORE_A" --label A-concurrent \
    --expect "$(output_hash a-single.txt)" --trace > a-concurrent.txt &
PID_A=$!
"$BENCH" "$B" --runs "$RUNS" --core "$CORE_B" --label B-concurrent \
    --expect "$(output_hash b-single.txt)" --trace > b-concurrent.txt &
PID_B=$!
wait "$PID_A"
wait "$PID_B"
cat a-single.txt b-single.txt a-concurrent.txt b-concurrent.txt
