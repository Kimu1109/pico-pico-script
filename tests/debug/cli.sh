#!/bin/sh
# デバッグ情報（spec/debug.md）のコマンドのテスト（CTest の debug.cli）
#   cli.sh PPSC PPSDIS PPS_RUN WORK SRC_DIR
# - ppsc -g を付けても .ppb は1バイトも変わらない
# - ppsdis --pc がトラップの位置と呼び出し元をソースの位置にする
# - ppsdis が隣の .ppd を読んで文の位置と行をはさむ、合わない .ppd は警告して使わない
# - pps_run --ppd で別の場所の .ppd を読む
set -eu
PPSC=$1; PPSDIS=$2; PPS_RUN=$3; W=$4; SRC=$5
mkdir -p "$W"
cd "$SRC"   # .ppd のファイル名を tests/e2e からの相対パスにする
fail() { echo "FAIL: $*" >&2; exit 1; }

"$PPSC" trap_backtrace.pico inc/backtrace_lib.pico ../../std/std.pico -o "$W/a.ppb"
"$PPSC" trap_backtrace.pico inc/backtrace_lib.pico ../../std/std.pico -o "$W/b.ppb" -g
cmp "$W/a.ppb" "$W/b.ppb" || fail "-g changed the .ppb"
[ -f "$W/b.ppd" ] || fail "no b.ppd"
[ ! -f "$W/a.ppd" ] || rm -f "$W/a.ppd"

# トラップの位置と呼び出し元の pc を pps_run から取り、ppsdis --pc で引く
"$PPS_RUN" "$W/a.ppb" > /dev/null 2> "$W/trap.txt" && fail "expected a trap"
pc=$(sed -n 's/^trap: BOUNDS at pc=\([0-9]*\).*/\1/p' "$W/trap.txt")
callers=$(sed -n 's/^  called from pc=\([0-9]*\)$/\1/p' "$W/trap.txt" | tr '\n' ' ')
[ -n "$pc" ] && [ -n "$callers" ] || fail "no pc in: $(cat "$W/trap.txt")"
args=""
for p in $pc $callers; do args="$args --pc $p"; done
# shellcheck disable=SC2086
"$PPSDIS" "$W/b.ppb" $args | sed 's/^[0-9]*: //' > "$W/where.txt"
cat > "$W/want.txt" <<'X'
get (inc/backtrace_lib.pico:5:5)
apply (trap_backtrace.pico:16:5)
step (trap_backtrace.pico:20:5)
main (trap_backtrace.pico:26:9)
X
cmp "$W/where.txt" "$W/want.txt" || fail "ppsdis --pc: $(cat "$W/where.txt")"
"$PPSDIS" "$W/b.ppb" --pc 0x7fffffff > /dev/null && fail "--pc outside the code should fail"

# 逆アセンブルにソースの行をはさむ
"$PPSDIS" "$W/b.ppb" > "$W/dis.txt"
grep -q '^        ; inc/backtrace_lib.pico:5:5  return a\[i\]' "$W/dis.txt" || fail "no source line in disassembly"
grep -q '; apply$' "$W/dis.txt" || fail "no function name from .ppd"

# 合わない .ppd：隣のものは警告して使わない、--ppd で渡したものはエラー
"$PPSC" ../e2e/exprs.pico ../../std/std.pico -o "$W/c.ppb"
cp "$W/b.ppd" "$W/c.ppd"
"$PPSDIS" "$W/c.ppb" 2> "$W/warn.txt" > /dev/null
grep -q 'does not match the module' "$W/warn.txt" || fail "no warning for a stale .ppd"
"$PPSDIS" "$W/c.ppb" --ppd "$W/b.ppd" > /dev/null 2>&1 && fail "--ppd with a stale file should fail"

# pps_run --ppd
"$PPS_RUN" --ppd "$W/b.ppd" "$W/a.ppb" > /dev/null 2> "$W/trap2.txt" || true
grep -q '^  at get (inc/backtrace_lib.pico:5:5)$' "$W/trap2.txt" || fail "pps_run --ppd: $(cat "$W/trap2.txt")"
echo ok
