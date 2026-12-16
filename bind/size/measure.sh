#!/bin/sh
# バインド1関数あたりの Flash 使用量を ARM（Cortex-M33、-Os）向けに測る（DESIGN.md §6.1、bind/README.md）。
# hal.pico の5関数を C（ppsbind）・C++（pps_bind.hpp）・Rust（pps-native）でバインドし、
# サンクと登録表（.text と .rodata）の大きさを出す。呼ばれる関数の本体は含まない。
#
# 必要なもの：clang（thumbv8m.main-none-eabi を出せるもの）、llvm-size、cargo、
#   rustup target add thumbv8m.main-none-eabi
# 使い方：sh bind/size/measure.sh（リポジトリのどこからでも）
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
out=${TMPDIR:-/tmp}/pps-bind-size
mkdir -p "$out/sys"
# フリースタンディングの clang には string.h が無いので、pps_bind.h が使う memcpy の宣言だけを置く
cat > "$out/sys/string.h" <<'H'
#include <stddef.h>
void *memcpy(void *d, const void *s, size_t n);
H
target=thumbv8m.main-none-eabi
flags="--target=$target -mcpu=cortex-m33 -mthumb -Os -ffreestanding -ffunction-sections -fdata-sections -isystem $out/sys -I$root/vm/include -I$here"

cd "$root"
cargo build -q -p ppsc --bin ppsbind
target/debug/ppsbind "$here/hal.pico" -o "$out/c_bind.c" --table hal_natives
clang $flags -std=c99 -c "$out/c_bind.c" -o "$out/c.o"
clang++ $flags -std=c++17 -fno-exceptions -fno-rtti -c "$here/cxx.cpp" -o "$out/cxx.o"
cargo build -q -p pps-native --release --target $target --target-dir "$out/cargo"
rustc --edition 2021 --crate-type lib --emit obj -C opt-level=s -C panic=abort -C target-cpu=cortex-m33 \
    --target $target --extern pps_native="$out/cargo/$target/release/libpps_native.rlib" \
    "$here/rust.rs" -o "$out/rust.o"

echo "5 関数（gpio_write, millis, add, slen, check）、Cortex-M33 -Os"
printf '%-22s %6s %8s %6s %10s\n' binding text rodata total "per fn"
for x in c cxx rust; do
    # .text* と .rodata*（Rust の static は .rodata、C++ の constexpr 表も .rodata）を足す
    llvm-size -A "$out/$x.o" | awk -v name="$x" '
        $1 ~ /^\.text/ { t += $2 }
        $1 ~ /^\.rodata/ || $1 ~ /^\.data\.rel\.ro/ { r += $2 }
        END { printf "%-22s %6d %8d %6d %10.1f\n", name, t, r, t + r, (t + r) / 5 }'
done
