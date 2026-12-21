#!/bin/sh
# プレイグラウンド（DESIGN.md §5.2）をビルドする：web/dist/ にページ一式（wasm のコンパイラと VM を含む）を作る
#   sh web/build.sh            # 要るもの：cargo（rustup target add wasm32-unknown-unknown）、clang（wasm32）、wasm-ld
# できたら、python3 -m http.server -d web/dist などで開く（file:// では wasm を読めない）
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=${PPS_WEB_OUT:-$ROOT/web/dist}
GEN=$ROOT/target/web-gen
CLANG=${CLANG:-clang}
mkdir -p "$OUT" "$GEN"

# 1. コンパイラ（Rust → wasm）。大きさを優先する（opt-level=z、codegen-units=1、シンボルを落とす）
CARGO_PROFILE_RELEASE_OPT_LEVEL=z CARGO_PROFILE_RELEASE_LTO=true CARGO_PROFILE_RELEASE_PANIC=abort \
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_STRIP=true \
    cargo build --quiet --release -p ppsc-wasm --target wasm32-unknown-unknown --manifest-path "$ROOT/Cargo.toml"
cp "$ROOT/target/wasm32-unknown-unknown/release/ppsc_wasm.wasm" "$OUT/ppsc.wasm"

# 2. ボードのネイティブ関数のグルー（ppsbind）。ボードの入出力は std/gpio.pico だけ（割り込み・イベントの std/event.pico も入れる。ボタンのピン 8・9 とタイマー）（web/vm/pps_hal.h が JavaScript から import）。数学のネイティブ（std/math_libm.pico）は web/vm/include/math.h が
#    JavaScript の Math を import する
cargo run --quiet -p ppsc --bin ppsbind --manifest-path "$ROOT/Cargo.toml" -- \
    "$ROOT/std/std.pico" "$ROOT/std/io.pico" "$ROOT/std/gpio.pico" "$ROOT/std/event.pico" "$ROOT/web/vm/board.pico" "$ROOT/std/math_libm.pico" -o "$GEN/board_bind.c" --header "$GEN/board_bind.h" --table board_natives

# 3. VM（C → wasm、libc なし）
RES=$("$CLANG" -print-resource-dir)
CFLAGS="--target=wasm32 -std=c99 -O2 -Wall -Wextra -Wpedantic -Werror -ffreestanding -nostdinc
        -isystem $ROOT/web/vm/include -isystem $RES/include -I$ROOT/vm/include -I$ROOT/vm/port/event -I$ROOT/web/vm -I$GEN
        -DPPS_ENABLE_F32"   # wasm に間接ジャンプはないので computed goto は使わない（switch）
OBJS=""
for f in "$ROOT"/vm/src/*.c "$ROOT/vm/port/event/pps_event.c" "$ROOT/web/vm/host.c" "$GEN/board_bind.c"; do
    o="$GEN/$(basename "$f" .c).o"
    # shellcheck disable=SC2086
    "$CLANG" $CFLAGS -c "$f" -o "$o"
    OBJS="$OBJS $o"
done
# memcpy などは自分自身の呼び出しにされないよう -fno-builtin で
# shellcheck disable=SC2086
"$CLANG" $CFLAGS -fno-builtin -c "$ROOT/web/vm/libc.c" -o "$GEN/libc.o"
# shellcheck disable=SC2086
"$CLANG" --target=wasm32 -nostdlib -Wl,--no-entry -Wl,--export-dynamic -Wl,-z,stack-size=1048576 \
    -o "$OUT/pps_vm.wasm" $OBJS "$GEN/libc.o"

# 4. ページ（web/playground）とボードの宣言、標準のライブラリ
cp "$ROOT"/web/playground/* "$OUT/"
cp "$ROOT/web/vm/board.pico" "$OUT/board.pico"
cp "$ROOT/std/std.pico" "$OUT/std.pico"
cp "$ROOT/std/math.pico" "$ROOT/std/math_f32.pico" "$ROOT/std/math_libm.pico" "$ROOT/std/str.pico" "$ROOT/std/bits.pico" \
    "$ROOT/std/crc.pico" "$ROOT/std/time.pico" "$ROOT/std/io.pico" "$ROOT/std/gpio.pico" "$ROOT/std/hal.pico" "$ROOT/std/event.pico" "$ROOT/std/collections.pico" "$OUT/"
ls -l "$OUT"/*.wasm
