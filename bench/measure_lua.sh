#!/bin/sh
# Lua 5.4 との比較（docs/DESIGN.md §8 の P5）。結果は bench/README.md に記録する。
#
#   1. PC：bench/workloads/ の処理を、pps と Lua（64 ビット整数の既定の構成と LUA_32BITS）で走らせる
#   2. Flash：VM と Lua のコアを Cortex-M33・arm-none-eabi-gcc -Os でビルドし、大きさを比べる
#
# 必要なもの：cc、curl（Lua のソースを取るとき）、arm-none-eabi-gcc（newlib 付き。2 だけに使う）
# 環境変数：LUA_SRC（展開済みの Lua の src ディレクトリ。なければ lua.org から取って sha256 を確かめる）、
#           REPEAT（run を何回走らせて最小を取るか。既定 5）、SKIP_ARM=1（2 をしない）
# 使い方：sh bench/measure_lua.sh（リポジトリのどこからでも）
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
out=${TMPDIR:-/tmp}/pps-lua-bench
mkdir -p "$out"

LUA_VERSION=5.4.9
LUA_SHA256=2335b6c582a52654f94612bf10d2f4672805d05329aa6568b1d8cd9e5c6fb8e6

if [ -z "${LUA_SRC:-}" ]; then
    if [ ! -f "$out/lua-$LUA_VERSION/src/lua.h" ]; then
        curl -sSfL -o "$out/lua.tar.gz" "https://www.lua.org/ftp/lua-$LUA_VERSION.tar.gz"
        echo "$LUA_SHA256  $out/lua.tar.gz" | sha256sum -c - >/dev/null
        tar xzf "$out/lua.tar.gz" -C "$out"
    fi
    LUA_SRC=$out/lua-$LUA_VERSION/src
fi

# 構成ごとの Lua のソース（luaconf.h の LUA_32BITS だけを変えたコピー）
lua_copy() { # lua_copy DIR 0|1
    rm -rf "$1"
    cp -R "$LUA_SRC" "$1"
    sed "s/^#define LUA_32BITS[[:space:]].*/#define LUA_32BITS	$2/" "$LUA_SRC/luaconf.h" >"$1/luaconf.h"
}
lua_copy "$out/lua64" 0
lua_copy "$out/lua32" 1

# コア＋lauxlib（標準ライブラリ・スタンドアロンのインタプリタ・luac は使わない。比べる処理はライブラリを呼ばない）
lua_core() { # lua_core DIR
    for f in "$1"/*.c; do
        case $(basename "$f") in
        lua.c | luac.c | onelua.c | linit.c | lauxlib.c) ;;
        *lib.c) ;;
        *) echo "$f" ;;
        esac
    done
    echo "$1/lauxlib.c"
}

# ---- 1. PC ----
CC_HOST=${CC_HOST:-cc}
for bits in 64 32; do
    l=$out/lua$bits
    # shellcheck disable=SC2046
    "$CC_HOST" -O2 -std=c99 -DLUA_USE_POSIX -DPPS_ENABLE_F32 -DPPS_USE_COMPUTED_GOTO \
        -I"$root/vm/include" -I"$root/vm/src" -I"$l" -I"$root/bench" \
        "$root/bench/bench.c" "$root/bench/bench_host.c" "$root/bench/bench_data.c" "$root"/vm/src/*.c \
        $(lua_core "$l") -lm -o "$out/bench_host$bits"
    "$out/bench_host$bits" -r "${REPEAT:-5}"
    echo
done
"$CC_HOST" --version | head -1
uname -m

[ "${SKIP_ARM:-0}" = 1 ] && exit 0

# ---- 2. Flash（Cortex-M33、-Os、単精度 FPU。RP2350 の構成） ----
CC=${CC:-arm-none-eabi-gcc}
SIZE=${SIZE:-arm-none-eabi-size}
cpu="-mcpu=cortex-m33 -mthumb -mfpu=fpv5-sp-d16 -mfloat-abi=hard"
echo
"$CC" --version | head -1

# ホストが使う API を参照するだけのファイル（use.o 自身の数バイトは誤差）
cat >"$out/use_pps.c" <<'C'
#include "pps_vm.h"
void *const bench_use[] = {
    (void *)pps_vm_init, (void *)pps_load, (void *)pps_find_export, (void *)pps_call,
    (void *)pps_arena_reset, (void *)pps_trap_pc, (void *)pps_trap_arg, (void *)pps_rom_str, (void *)pps_fnv1a,
};
C
cat >"$out/use_lua.c" <<'C'
#include "lauxlib.h"
#include "lua.h"
void *const bench_use[] = {
    (void *)luaL_newstate, (void *)lua_newstate, (void *)lua_close, (void *)luaL_loadbufferx, (void *)lua_pcallk,
    (void *)lua_pushcclosure, (void *)lua_setglobal, (void *)lua_getglobal, (void *)lua_pushinteger,
    (void *)lua_tointegerx, (void *)luaL_checkinteger, (void *)lua_settop, (void *)lua_gc,
};
C
# パーサを除いたとき（strip したバイトコードだけを読む構成）の代わりのパーサ。テキストを渡されたらエラーにする
cat >"$out/noparser.c" <<'C'
#include "lprefix.h"
#include "lua.h"
#include "ldo.h"
#include "llex.h"
#include "lparser.h"
LClosure *luaY_parser(lua_State *L, ZIO *z, Mbuffer *buff, Dyndata *dyd, const char *name, int firstchar)
{
    (void)z; (void)buff; (void)dyd; (void)name; (void)firstchar;
    luaD_throw(L, LUA_ERRSYNTAX);
    return NULL;
}
void luaX_init(lua_State *L) { (void)L; }
C

# arm_size ID 表示名 ファイル...：オブジェクトの text の合計と、use.o とリンクして使われない部分を捨てた大きさ。
# リンクした大きさには newlib-nano（Lua は snprintf・strtod・setjmp など、pps は memcpy などだけ）と libgcc を含む
arm_size() {
    id=$1; name=$2; inc=$3; use=$4; shift 4
    objs=""
    for f in "$@"; do
        o=$out/arm-$id-$(basename "$f" .c).o
        "$CC" $cpu -Os -std=c99 -ffunction-sections -fdata-sections -I"$inc" -I"$root/vm/include" -I"$root/vm/src" \
            -c "$f" -o "$o"
        objs="$objs $o"
    done
    "$CC" $cpu -Os -I"$inc" -I"$root/vm/include" -c "$use" -o "$out/arm-$id-use.o"
    # shellcheck disable=SC2086
    "$CC" $cpu --specs=nano.specs --specs=nosys.specs -nostartfiles -Wl,--gc-sections -Wl,-e,bench_use \
        $objs "$out/arm-$id-use.o" -lm -lgcc -o "$out/arm-$id.elf" >"$out/arm-$id.link.log" 2>&1 ||
        { cat "$out/arm-$id.link.log" >&2; exit 1; } # nosys の「未実装」の警告は捨てる
    # shellcheck disable=SC2086
    t=$($SIZE $objs | awk 'NR > 1 { t += $1 } END { print t }')
    l=$($SIZE "$out/arm-$id.elf" | awk 'NR == 2 { print $1 }')
    printf '%-34s objects %6d  linked %6d\n' "$name" "$t" "$l"
}

pps_src="$root/vm/src/interp.c $root/vm/src/loader.c $root/vm/src/verify.c $root/vm/src/mem.c"
# shellcheck disable=SC2086
arm_size pps "pps（f32なし）" "$root/vm/src" "$out/use_pps.c" $pps_src
# f32 ありは -D を CFLAGS で渡せないので、定義だけのヘッダを挟む
mkdir -p "$out/f32"
for f in $pps_src; do
    printf '#define PPS_ENABLE_F32 1\n#include "%s"\n' "$f" >"$out/f32/$(basename "$f")"
done
arm_size pps-f32 "pps（f32あり）" "$root/vm/src" "$out/use_pps.c" "$out"/f32/*.c
# shellcheck disable=SC2046
arm_size lua32 "Lua $LUA_VERSION（LUA_32BITS、パーサあり）" "$out/lua32" "$out/use_lua.c" $(lua_core "$out/lua32")
# shellcheck disable=SC2046
arm_size lua32np "Lua $LUA_VERSION（LUA_32BITS、パーサなし）" "$out/lua32" "$out/use_lua.c" \
    $(lua_core "$out/lua32" | grep -vE '/(lparser|llex|lcode)\.c$') "$out/noparser.c"
