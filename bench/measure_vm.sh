#!/bin/sh
# VM の Flash・RAM 使用量を測る（docs/DESIGN.md §1 の測定条件：Cortex-M33、arm-none-eabi-gcc -Os）。
# 結果は bench/README.md に記録する。
#
# 必要なもの：arm-none-eabi-gcc（newlib のヘッダ付き。Ubuntu なら gcc-arm-none-eabi と libnewlib-arm-none-eabi）
# 使い方：sh bench/measure_vm.sh（リポジトリのどこからでも）
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
out=${TMPDIR:-/tmp}/pps-vm-size
mkdir -p "$out"
CC=${CC:-arm-none-eabi-gcc}
SIZE=${SIZE:-arm-none-eabi-size}

"$CC" --version | head -1

# measure ID 表示名 CPUフラグ VMの定義...
measure() {
    id=$1; name=$2; cpu=$3; shift 3
    objs=""
    for f in interp loader verify mem; do
        "$CC" $cpu -mthumb -Os -std=c99 -Wall -Wextra -Wpedantic -Werror -ffunction-sections -fdata-sections \
            -I"$root/vm/include" -I"$root/vm/src" "$@" -c "$root/vm/src/$f.c" -o "$out/$id-$f.o"
        objs="$objs $out/$id-$f.o"
    done
    # text には定数（.rodata）も含まれる。data・bss は 0 のはず（VM は静的変数を持たない）
    $SIZE $objs | awk -v name="$name" '
        NR > 1 { t += $1; d += $2; b += $3; n = split($6, p, "-"); sub(/\.o$/, "", p[n]); per = per sprintf(" %s=%d", p[n], $1) }
        END { printf "%-28s text %5d  data %d  bss %d  |%s", name, t, d, b, per }'
    # リンクしたときの大きさ：公開 API を全部参照する小さなファイルとリンクし、使われない部分を捨てたもの。
    # libgcc（soft-float の __aeabi_f*、M0+ の除算）と newlib-nano（memcpy・memset）の分を含む
    "$CC" $cpu -mthumb -Os -I"$root/vm/include" "$@" -c "$out/use.c" -o "$out/$id-use.o"
    "$CC" $cpu -mthumb --specs=nano.specs -nostartfiles -Wl,--gc-sections -Wl,-e,pps_use \
        $objs "$out/$id-use.o" -lgcc -o "$out/$id.elf"
    $SIZE "$out/$id.elf" | awk 'NR == 2 { printf "  | linked %d\n", $1 - 8 }'
}

# リンク用：公開 API をすべて参照する（use.o 自身の大きさ 8 バイトほどは差し引く）
cat > "$out/use.c" <<'C'
#include "pps_vm.h"
void *const pps_use[] = {
    (void *)pps_vm_init, (void *)pps_load, (void *)pps_find_export, (void *)pps_call,
    (void *)pps_arena_reset, (void *)pps_trap_pc, (void *)pps_trap_arg, (void *)pps_rom_str, (void *)pps_fnv1a,
};
C

m33="-mcpu=cortex-m33"
m0="-mcpu=cortex-m0plus"
measure m33        "M33 f32なし（目標の条件）" "$m33"
measure m33-goto   "M33 f32なし goto"          "$m33" -DPPS_USE_COMPUTED_GOTO
measure m33-f32    "M33 f32あり soft-float"    "$m33 -mfloat-abi=soft" -DPPS_ENABLE_F32
measure m33-fpu    "M33 f32あり FPU"           "$m33 -mfpu=fpv5-sp-d16 -mfloat-abi=hard" -DPPS_ENABLE_F32
measure m33-trust  "M33 f32なし TRUSTED"       "$m33" -DPPS_TRUSTED_BYTECODE
measure m0         "M0+ f32なし"               "$m0"
measure m0-f32     "M0+ f32あり"               "$m0" -DPPS_ENABLE_F32

# pps_vm 構造体の大きさ（RAM の固定分）。sizeof を配列の大きさにして、オブジェクトのシンボルの大きさで読む
cat > "$out/sizeof.c" <<'C'
#include "pps_vm.h"
char pps_sizeof_vm[sizeof(pps_vm)];
char pps_sizeof_config[sizeof(pps_config)];
C
"$CC" $m33 -mthumb -Os -fcommon -I"$root/vm/include" -c "$out/sizeof.c" -o "$out/sizeof.o"
arm-none-eabi-nm -S "$out/sizeof.o" | while read -r addr size type sym; do
    echo "$sym: $((0x$size)) bytes"
done
