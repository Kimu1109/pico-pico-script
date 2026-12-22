#!/bin/sh
# VM の Flash が目標（DESIGN.md §1 の 16KB）と基準値（bench/size_baseline.txt）を超えていないか確かめる（CI 用）。
# 使い方：sh bench/check_size.sh（要 arm-none-eabi-gcc。測り方は bench/measure_vm.sh）
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
base=$root/bench/size_baseline.txt
get() { awk -v k="$1" '$1 == k { print $2 }' "$base"; }
margin=$(get MARGIN); limit=$(get LIMIT)
out=$(sh "$root/bench/measure_vm.sh")
printf '%s\n' "$out"
status=0
check() { # check 行の見出し 基準値のキー
    now=$(printf '%s\n' "$out" | grep -F "$1" | head -1 | sed 's/.* text *\([0-9]*\).*/\1/')
    ref=$(get "$2")
    [ -n "$now" ] && [ -n "$ref" ] || { echo "check_size: cannot read $2" >&2; status=1; return; }
    echo "check_size: $2 now=$now baseline=$ref (+$((now - ref)); allowed +$margin, limit $limit)"
    if [ "$now" -gt $((ref + margin)) ] || [ "$now" -gt "$limit" ]; then
        echo "check_size: $2 is too large. If intended, explain it in bench/README.md and update bench/size_baseline.txt" >&2
        status=1
    fi
}
check "M33 f32なし（目標の条件）" M33_NOF32
check "M33 f32あり FPU" M33_F32_FPU
exit $status
