#!/bin/sh
# pps upload と NuttX のアプリの pps recv のテスト（CTest の tools.pps_upload、DESIGN.md §8 P14）
#   pps_upload.sh PPS PPS_NUTTX_HOST WORK SRC_DIR
# 機器の代わりに、偽の NSH（fake_nsh.sh）が PC でビルドした NuttX のアプリ（pps_nuttx_host）を動かす。
# - pps recv -：受けてすぐ実行。端末のエコーがあってもよい
# - pps recv PATH：ファイルに書き、--run で実行。--save だけなら実行しない
# - トラップの pc を .ppd でソースの位置にする（.pico と、隣に .ppd がある .ppb）
# - 壊れた本体（CRC・長さ・base64）を pps recv が拒み、ファイルを残さない
# - pps recv がない機器・プロンプトが出ない機器・使い方の誤り
set -eu
PPS=$1; HOST=$2; W=$3; SRC=$4
rm -rf "$W" && mkdir -p "$W"
fail() { echo "FAIL: $*" >&2; exit 1; }
FAKE="sh '$SRC/tests/tools/fake_nsh.sh' '$HOST' '$W'"
cd "$SRC/tests/e2e"
STD=$(printf '%s\n' -5 4000000000 hello '0 7 10 4294967295 -2147483648 2147483647' ab-1 true)

got=$("$PPS" upload std.pico --exec "$FAKE") || fail "upload std.pico"
[ "$got" = "$STD" ] || fail "upload std.pico: output: $got"
got=$(PPS_FAKE_ECHO=1 "$PPS" upload std.pico --exec "$FAKE") || fail "upload with echo"
[ "$got" = "$STD" ] || fail "upload with echo: output: $got"

# --save と --run
"$PPS" build std.pico -o "$W/std.ppb"
size=$(wc -c <"$W/std.ppb" | tr -d ' ')
got=$("$PPS" upload std.pico --save s.ppb --exec "$FAKE") || fail "--save"
[ "$got" = "saved $size bytes to s.ppb" ] || fail "--save: output: $got"
cmp "$W/s.ppb" "$W/std.ppb" || fail "--save: file differs"
got=$("$PPS" upload "$W/std.ppb" --save t.ppb --run main --exec "$FAKE") || fail "--save --run"
[ "$got" = "$(printf 'saved %s bytes to t.ppb\n%s' "$size" "$STD")" ] || fail "--save --run: output: $got"

# トラップとバックトレース（終了コード 1）
if got=$(PPS_FAKE_ECHO=1 "$PPS" upload trap_backtrace.pico --exec "$FAKE"); then fail "trap: exit code"; fi
printf '%s\n' "$got" | grep -q '^trap: BOUNDS at pc=' || fail "trap: $got"
printf '%s\n' "$got" | grep -qx '  at get (inc/backtrace_lib.pico:5:5)' || fail "trap: at: $got"
printf '%s\n' "$got" | grep -qx '  called from main (trap_backtrace.pico:26:9)' || fail "trap: caller: $got"
"$PPS" build trap_backtrace.pico -g -o "$W/bt.ppb"
if got=$("$PPS" upload "$W/bt.ppb" --save bt.ppb --run --exec "$FAKE"); then fail "trap .ppb: exit code"; fi
printf '%s\n' "$got" | grep -qx '  called from step (trap_backtrace.pico:20:5)' || fail "trap .ppb: $got"
# .ppd がなければ pc だけ
rm "$W/bt.ppd"
if got=$("$PPS" upload "$W/bt.ppb" --exec "$FAKE"); then fail "trap no ppd: exit code"; fi
printf '%s\n' "$got" | grep -q '^  called from pc=[0-9]*$' || fail "trap no ppd: $got"
if got=$("$PPS" upload std.pico --run nosuch --exec "$FAKE"); then fail "no export: exit code"; fi
[ "$got" = "export not found: nosuch" ] || fail "no export: $got"

# pps recv が壊れた本体を拒む（PC の側を通さずに直接）
body() { # body LEN CRC LINES...
    printf 'PPB %s %s\n' "$1" "$2"; shift 2; printf '%s\n' "$@" end
}
crc=8c736521 # zlib の crc32(b"foo")
body 3 "$crc" Zm9v | "$HOST" recv "$W/ok.bin" | grep -qx 'pps recv: ok 3 bytes' || fail "recv ok"
[ "$(cat "$W/ok.bin")" = foo ] || fail "recv ok: content"
check_bad() { # check_bad WHY BODY...
    why=$1; shift
    out=$(body "$@" | "$HOST" recv "$W/bad.bin") && fail "recv accepted ($why)"
    printf '%s\n' "$out" | grep -qx "pps recv: error: $why" || fail "recv ($why): $out"
    [ ! -e "$W/bad.bin" ] || fail "recv left a file ($why)"
}
check_bad "CRC mismatch" 3 00000000 Zm9v
check_bad "length mismatch" 4 "$crc" Zm9v
check_bad "more data than the header says" 2 "$crc" Zm9v
check_bad "bad base64" 3 "$crc" 'Zm9*'
check_bad "bad base64" 3 "$crc" 'Zm9=v'
printf 'hello\n' | "$HOST" recv "$W/bad.bin" | grep -qx 'pps recv: error: bad header' || fail "bad header"
printf 'PPB 99999999 0\n' | "$HOST" recv - | grep -q 'pps recv: error: 99999999 bytes is larger than the buffer' || fail "too large"
printf 'PPB 3 %s\nZm9v\n' "$crc" | "$HOST" recv - | grep -qx 'pps recv: error: unexpected end of input' || fail "eof"
# エラーのあとも "end" まで読み捨てる（送り手の残りの行が NSH にコマンドとして渡らない）。
# 読み捨てずに先に終わると、あとから書く送り手が SIGPIPE で死に、done が出ない
for hdr in 'PPB 99999999 0' "PPB 2 $crc"; do
    rm -f "$W/drain.done"
    { sh -c "printf '%s\n' '$hdr'; sleep 0.3; printf 'Zm9v\nZm9v\nend\n'; echo done >'$W/drain.done'" | "$HOST" recv - >/dev/null; } 2>/dev/null || true
    [ -e "$W/drain.done" ] || fail "recv did not read to the end after an error ($hdr)"
done

# pps recv のない機器、プロンプトの出ない機器
out=$("$PPS" upload std.pico --exec "sh '$SRC/tests/tools/fake_nsh.sh' /bin/false" --timeout 1 2>&1) && fail "no recv: exit code"
printf '%s\n' "$out" | grep -q 'pps recv' || fail "no recv: $out"
out=$("$PPS" upload std.pico --exec "exec sleep 10" --timeout 0.3 2>&1) && fail "no prompt: exit code"
printf '%s\n' "$out" | grep -q 'no `nsh>` prompt' || fail "no prompt: $out"
out=$("$PPS" upload std.pico --port "$W/nosuch" 2>&1) && fail "no port: exit code"
printf '%s\n' "$out" | grep -q 'no such port' || fail "no port: $out"
"$PPS" upload 2>/dev/null && fail "usage"
"$PPS" upload std.pico --port a --exec b 2>/dev/null && fail "usage: --port and --exec"
# Ctrl-C：機器に 0x03 を送る → 端末つきの偽の NSH が実行中の pps に SIGINT → pps が STOPPED でトラップ → 終了コード 130
if command -v python3 >/dev/null 2>&1; then
    TTY="python3 -I '$SRC/tests/tools/fake_nsh_tty.py' '$HOST' '$W'"
    "$PPS" upload "$SRC/tests/tools/spin.pico" --exec "$TTY" >"$W/spin.out" 2>&1 &
    up=$!
    for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
        grep -q '^spinning' "$W/spin.out" && break
        sleep 0.2
    done
    grep -q '^spinning' "$W/spin.out" || { kill -9 $up 2>/dev/null; fail "ctrl-c: the script did not start: $(cat "$W/spin.out")"; }
    kill -INT $up
    code=0; wait $up || code=$?
    [ "$code" = 130 ] || fail "ctrl-c: exit code $code: $(cat "$W/spin.out")"
    grep -q '^trap: STOPPED at pc=' "$W/spin.out" || fail "ctrl-c: no STOPPED: $(cat "$W/spin.out")"
    grep -q '^  at main (.*spin.pico:[0-9]*:[0-9]*)' "$W/spin.out" || fail "ctrl-c: no source position: $(cat "$W/spin.out")"
else
    echo "python3 not found: skipping the ctrl-c test"
fi
echo "pps upload: ok"
