#!/bin/sh
# pps_run の Ctrl-C（SIGINT）のテスト（CTest の tools.pps_run_sigint、DESIGN.md §10.10）
#   pps_run_sigint.sh PPS PPS_RUN WORK SRC_DIR
# 止まらないスクリプト（tests/tools/spin.pico）を動かして SIGINT を送ると、「trap: STOPPED」と止まった位置を表示して終了コード 130
set -eu
PPS=$1; RUN=$2; W=$3; SRC=$4
rm -rf "$W" && mkdir -p "$W"
fail() { echo "FAIL: $*" >&2; exit 1; }
"$PPS" build "$SRC/tests/tools/spin.pico" -g -o "$W/spin.ppb" || fail "build"
"$RUN" "$W/spin.ppb" >"$W/out" 2>"$W/err" &
pid=$!
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
    grep -q '^spinning' "$W/out" 2>/dev/null && break
    sleep 0.1
done
kill -INT $pid
code=0; wait $pid || code=$?
[ "$code" = 130 ] || fail "exit code $code: $(cat "$W/err")"
grep -q '^trap: STOPPED at pc=' "$W/err" || fail "no STOPPED: $(cat "$W/err")"
grep -q 'spin.pico:7:9' "$W/err" || fail "no source position: $(cat "$W/err")"
echo "pps_run sigint: ok"
