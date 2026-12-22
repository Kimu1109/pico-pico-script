#!/bin/sh
# NuttX ポートのホスト版の pps multi のテスト（CTest の tools.multi_nuttx、DESIGN.md §10.15）
#   multi_nuttx.sh PPS PPS_NUTTX_HOST PPS_NUTTX_HOST_EVENT WORK SRC_DIR
# 二重起動を断る確認は、別々の pps が静的な領域を共有する NuttX の flat ビルドでしか起きないので、build.sh sim でする
set -eu
PPS=$1; RUN=$2; EV=$3; W=$4; SRC=$5
rm -rf "$W" && mkdir -p "$W"
fail() { echo "FAIL: $*" >&2; exit 1; }
for n in a b trap event; do
    "$PPS" build "$SRC/tests/tools/multi/$n.pico" -o "$W/$n.ppb" || fail "build $n"
done
"$PPS" build "$SRC/tests/tools/spin.pico" -o "$W/spin.ppb" || fail "build spin"
cd "$W"

# 2 本が同時に動き、行は混ざらない。入力を読めるのは 1 番目だけ
printf 'x' | "$RUN" multi a.ppb b.ppb >out || fail "two: $(cat out)"
[ "$(grep -c '^a [0-4] end$' out)" = 5 ] && [ "$(grep -c '^b [0-4] end$' out)" = 5 ] || fail "lines: $(cat out)"
[ "$(wc -l <out | tr -d ' ')" = 11 ] || fail "extra lines: $(cat out)"
grep -qx 'b read -1' out || fail "read_byte: $(cat out)"
first_b=$(grep -n '^b 0' out | cut -d: -f1); last_a=$(grep -n '^a 4' out | cut -d: -f1)
[ "$first_b" -lt "$last_a" ] || fail "not concurrent: $(cat out)"

# FILE:EXPORT。同じファイルを 2 回指定してもよい
"$RUN" multi a.ppb:step a.ppb:step >out || fail "export: $(cat out)"
[ "$(grep -c '^a step$' out)" = 2 ] || fail "export: $(cat out)"

# 1 本がトラップしても、ほかは最後まで走る。終了コード 1
code=0; "$RUN" multi trap.ppb a.ppb >out || code=$?
[ "$code" = 1 ] || fail "trap: exit $code: $(cat out)"
grep -qx 'partial' out && grep -q '^trap.ppb: trap: BOUNDS at pc=' out && grep -qx 'a 4 end' out || fail "trap: $(cat out)"

# ロードできないファイルがあれば、どれも走らせない
code=0; "$RUN" multi a.ppb none.ppb >out || code=$?
[ "$code" = 2 ] && grep -qx 'none.ppb: cannot open' out && ! grep -q '^a ' out || fail "missing: $code $(cat out)"
code=0; "$RUN" multi a.ppb a.ppb:nothing >out || code=$?
[ "$code" = 1 ] && grep -qx 'a.ppb: export not found: nothing' out && ! grep -q '^a 0' out || fail "export: $code $(cat out)"

# 本数の上限（既定 4）
code=0; "$RUN" multi a.ppb a.ppb a.ppb a.ppb a.ppb >out || code=$?
[ "$code" = 2 ] && grep -q '^usage: pps multi' out || fail "too many: $code $(cat out)"

# Ctrl-C で全部止まる。終了コード 130
"$RUN" multi spin.ppb spin.ppb spin.ppb >out &
pid=$!
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
    [ "$(grep -c '^spinning' out 2>/dev/null || true)" = 3 ] && break
    sleep 0.1
done
kill -INT $pid
code=0; wait $pid || code=$?
[ "$code" = 130 ] || fail "sigint: exit $code: $(cat out)"
[ "$(grep -c '^spin.ppb: trap: STOPPED at pc=' out)" = 3 ] || fail "sigint: $(cat out)"

# タイマーは 1 番目の本だけ
"$EV" multi event.ppb a.ppb >out || fail "event first: $(cat out)"
grep -qx 'id 0' out && grep -qx 'tick 3' out && grep -qx 'a 4 end' out || fail "event first: $(cat out)"
"$EV" multi a.ppb event.ppb >out || fail "event second: $(cat out)"
grep -qx 'id -1' out && ! grep -q '^tick' out || fail "event second: $(cat out)"
echo "nuttx multi: ok"
