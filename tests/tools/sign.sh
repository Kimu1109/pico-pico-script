#!/bin/sh
# 署名つきの入れ物 .ppbs（CTest の tools.sign、DESIGN.md §10.12）：pps keygen・pps sign と pps_run --pubkey
#   sign.sh PPS PPS_RUN WORK SRC_DIR
set -eu
PPS=$1; RUN=$2; W=$3; SRC=$4
rm -rf "$W" && mkdir -p "$W"
fail() { echo "FAIL: $*" >&2; exit 1; }
cat >"$W/hello.pico" <<'PICO'
export fn main() {
    println("signed ok")
}
PICO
"$PPS" build "$W/hello.pico" "$SRC/std/std.pico" -o "$W/hello.ppb" >/dev/null || fail "build"
"$PPS" keygen "$W/k1" >/dev/null || fail "keygen"
"$PPS" keygen "$W/k2" >/dev/null || fail "keygen 2"
[ -f "$W/k1.sec" ] && [ -f "$W/k1.pub" ] || fail "key files"
"$PPS" keygen "$W/k1" >/dev/null 2>&1 && fail "keygen overwrote an existing key"
"$PPS" sign "$W/hello.ppb" --key "$W/k1.sec" >/dev/null || fail "sign"
[ -f "$W/hello.ppbs" ] || fail "no .ppbs"

# 正しい鍵：走る
out=$("$RUN" --pubkey "$W/k1.pub" "$W/hello.ppbs") || fail "verified run failed"
[ "$out" = "signed ok" ] || fail "output: $out"

# 別の鍵・署名なし・壊れた入れ物：走らない
"$RUN" --pubkey "$W/k2.pub" "$W/hello.ppbs" >/dev/null 2>"$W/err" && fail "wrong key accepted"
grep -q 'bad signature' "$W/err" || fail "wrong key message: $(cat "$W/err")"
"$RUN" --pubkey "$W/k1.pub" "$W/hello.ppb" >/dev/null 2>"$W/err" && fail "unsigned accepted with --pubkey"
grep -q 'not signed' "$W/err" || fail "unsigned message: $(cat "$W/err")"
# 本体の 1 バイトを変える（12 バイト目の後）
cp "$W/hello.ppbs" "$W/bad.ppbs"
printf '\377' | dd of="$W/bad.ppbs" bs=1 seek=20 conv=notrunc 2>/dev/null
"$RUN" --pubkey "$W/k1.pub" "$W/bad.ppbs" >/dev/null 2>"$W/err" && fail "tampered accepted"
grep -q 'bad signature' "$W/err" || fail "tampered message: $(cat "$W/err")"
# 途中で切れた入れ物
head -c 60 "$W/hello.ppbs" >"$W/short.ppbs"
"$RUN" --pubkey "$W/k1.pub" "$W/short.ppbs" >/dev/null 2>"$W/err" && fail "short accepted"
# 鍵なしで入れ物を渡すと、署名を無視して走らせない
"$RUN" "$W/hello.ppbs" >/dev/null 2>"$W/err" && fail "container run without --pubkey"
# ふつうの .ppb は今までどおり
"$RUN" "$W/hello.ppb" >/dev/null || fail "plain ppb"
# 公開鍵は生の 32 バイトでもよい
xxd -r -p "$W/k1.pub" >"$W/k1.raw" 2>/dev/null || python3 -c "import sys;open(sys.argv[2],'wb').write(bytes.fromhex(open(sys.argv[1]).read().strip()))" "$W/k1.pub" "$W/k1.raw"
"$RUN" --pubkey "$W/k1.raw" "$W/hello.ppbs" >/dev/null || fail "raw pubkey"
echo "sign: ok"
