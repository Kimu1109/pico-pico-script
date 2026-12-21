#!/bin/sh
# pps_run のイベントのループの Ctrl-C のテスト（CTest の tools.event_sigint、DESIGN.md §10.11）
#   event_sigint.sh PPS PPS_RUN WORK SRC_DIR
# main が戻った後、タイマーを待ち続けるスクリプトに SIGINT を送ると、「trap: STOPPED (event loop)」で終了コード 130
set -eu
PPS=$1; RUN=$2; W=$3; SRC=$4
rm -rf "$W" && mkdir -p "$W"
fail() { echo "FAIL: $*" >&2; exit 1; }
"$PPS" build "$SRC/tests/tools/event_sigint.pico" -g -o "$W/ev.ppb" || fail "build"
"$RUN" "$W/ev.ppb" >"$W/out" 2>"$W/err" &
pid=$!
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
    grep -q '^waiting' "$W/out" 2>/dev/null && break
    sleep 0.1
done
sleep 0.2
kill -INT $pid
code=0; wait $pid || code=$?
[ "$code" = 130 ] || fail "exit code $code: $(cat "$W/err")"
grep -q '^trap: STOPPED (event loop)' "$W/err" || fail "no STOPPED: $(cat "$W/err")"
echo "event sigint: ok"
