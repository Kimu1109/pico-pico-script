#!/bin/sh
# NuttX のポートの署名の検証（CTest の tools.sign_nuttx、DESIGN.md §10.12）
#   sign_nuttx.sh PPS HOST HOST_REQ WORK SRC_DIR
# HOST は PPS_SIGN だけ、HOST_REQ は PPS_SIGN_REQUIRED も入れた pps（PC 用のビルド）。公開鍵はテスト用の固定の鍵（seed は 01 が 32 個）
set -eu
PPS=$1; HOST=$2; REQ=$3; W=$4; SRC=$5
rm -rf "$W" && mkdir -p "$W"
fail() { echo "FAIL: $*" >&2; exit 1; }
printf '%s\n' 0101010101010101010101010101010101010101010101010101010101010101 >"$W/test.sec"
cat >"$W/hello.pico" <<'PICO'
export fn main() {
    println("signed ok")
}
PICO
"$PPS" build "$W/hello.pico" "$SRC/std/std.pico" -o "$W/hello.ppb" >/dev/null || fail "build"
"$PPS" sign "$W/hello.ppb" --key "$W/test.sec" >/dev/null || fail "sign"

# 署名つき：どちらも走る
for h in "$HOST" "$REQ"; do
    out=$("$h" "$W/hello.ppbs") || fail "signed run ($h): $out"
    echo "$out" | grep -q 'signed ok' || fail "signed output ($h): $out"
done
# 署名のない .ppb：REQUIRED でなければ走り、REQUIRED なら拒否
"$HOST" "$W/hello.ppb" | grep -q 'signed ok' || fail "plain ppb should run"
if out=$("$REQ" "$W/hello.ppb"); then fail "plain ppb accepted by REQUIRED"; fi
echo "$out" | grep -q 'not signed' || fail "REQUIRED message: $out"
# 本体を変えた・別の鍵・途中で切れた：どちらも拒否
cp "$W/hello.ppbs" "$W/bad.ppbs"
printf '\377' | dd of="$W/bad.ppbs" bs=1 seek=20 conv=notrunc 2>/dev/null
for h in "$HOST" "$REQ"; do
    if out=$("$h" "$W/bad.ppbs"); then fail "tampered accepted ($h)"; fi
    echo "$out" | grep -q 'bad signature' || fail "tampered message: $out"
done
head -c 60 "$W/hello.ppbs" >"$W/short.ppbs"
if out=$("$HOST" "$W/short.ppbs"); then fail "short accepted"; fi
echo "$out" | grep -q 'bad signed container' || fail "short message: $out"
printf '%s\n' 0202020202020202020202020202020202020202020202020202020202020202 >"$W/other.sec"
"$PPS" sign "$W/hello.ppb" --key "$W/other.sec" -o "$W/other.ppbs" >/dev/null || fail "sign other"
if out=$("$HOST" "$W/other.ppbs"); then fail "wrong key accepted"; fi
echo "$out" | grep -q 'bad signature' || fail "wrong key message: $out"
echo "sign nuttx: ok"
