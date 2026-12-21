#!/bin/sh
# NuttX ポートのホスト版（pps_nuttx_host_event）のイベントのテスト（CTest の nuttx.host_event、DESIGN.md §10.11）
#   event_nuttx.sh PPS PPS_NUTTX_HOST_EVENT WORK SRC_DIR
set -eu
PPS=$1; RUN=$2; W=$3; SRC=$4
rm -rf "$W" && mkdir -p "$W"
fail() { echo "FAIL: $*" >&2; exit 1; }
"$PPS" build "$SRC/tests/tools/event_nuttx.pico" -o "$W/ev.ppb" || fail "build"
"$RUN" "$W/ev.ppb" >"$W/out" 2>&1 || fail "run: $(cat "$W/out")"
printf 'gpio -1\ntick 1\ntick 2\ntick 3\n' >"$W/want"
cmp "$W/out" "$W/want" || fail "output: $(cat "$W/out")"
echo "nuttx event: ok"
