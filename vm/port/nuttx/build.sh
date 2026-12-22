#!/bin/sh
# NuttX に pps を入れてビルドする（README.md を参照。CI の nuttx ジョブもこれを使う）。
#
#   sh vm/port/nuttx/build.sh sim               NuttX の sim（Linux 上で動く NuttX）でビルドし、
#                                               NSH から pps selftest を走らせ、cargo があれば pps upload → pps recv も確かめる
#   sh vm/port/nuttx/build.sh rp2350 [CONFIG]   Raspberry Pi Pico 2（RP2350）向けにビルドする。
#                                               CONFIG は nsh（UART0、既定）か usbnsh（USB の CDC/ACM）。
#                                               picotool が PATH にあれば nuttx.uf2 も作る
#
# 環境変数：WORK（作業ディレクトリ、既定 build-nuttx）、NUTTX_DIR・APPS_DIR（既にあるソースを使うとき）、
#           PPS_BENCH=1（Lua 5.4 との比較 pps bench も入れる。Lua のソースを lua.org から取る）、
#           PPS_MATH_LIBM=1（C の libm を呼ぶ数学のネイティブ std/math_libm.pico も入れる。Kconfig の PPS_MATH_LIBM）、
#           PPS_HAL=1（ボードの入出力 std/gpio.pico などのネイティブと、そのドライバを入れる。Kconfig の PPS_HAL）、
#           PPS_EVENT=1（割り込み・イベント std/event.pico も入れる。PPS_HAL=1 が前提。Kconfig の PPS_EVENT）、
#           PPS_SIGN=1 PPS_SIGN_PUBKEY=64桁の16進（署名つきの .ppbs を検証して走らせる。Kconfig の PPS_SIGN。署名のない .ppb を拒むなら PPS_SIGN_REQUIRED=1）。
# 既定では下の NUTTX_REV・APPS_REV を取ってくる（動作を確かめた版）。
# 必要なもの：git、make、python3、kconfig-frontends（kconfig-tweak）、genromfs、xxd、
#   rp2350 では arm-none-eabi-gcc。
set -eu

NUTTX_REV=d389871aea6e55602e6e32355976929600e8dccb
APPS_REV=ce27b02c5f9067c7eae73cc0fbda032738522962

target=${1:-}
port=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$port/../../.." && pwd)
WORK=${WORK:-$root/build-nuttx}
mkdir -p "$WORK"

fetch() { # fetch DIR URL REV
    if [ ! -d "$1/.git" ]; then
        git init -q "$1"
        git -C "$1" remote add origin "$2"
    fi
    if [ "$(git -C "$1" rev-parse HEAD 2>/dev/null || true)" != "$3" ]; then
        git -C "$1" fetch -q --depth 1 origin "$3"
        git -C "$1" checkout -q FETCH_HEAD
    fi
}

NUTTX_DIR=${NUTTX_DIR:-$WORK/nuttx}
APPS_DIR=${APPS_DIR:-$WORK/apps}
fetch "$NUTTX_DIR" https://github.com/apache/nuttx.git "$NUTTX_REV"
fetch "$APPS_DIR" https://github.com/apache/nuttx-apps.git "$APPS_REV"
# NuttX は ../apps を apps として探す
if [ "$(cd "$NUTTX_DIR/.." && pwd)/apps" != "$APPS_DIR" ]; then
    echo "APPS_DIR must be next to NUTTX_DIR (as ../apps)" >&2
    exit 2
fi
# apps/external にコピーする（make と CMake の両方のビルドで拾われる）。NuttX はオブジェクトを
# ソースの隣に作るので、シンボリックリンクではリポジトリの中が汚れ、ビルドの間でオブジェクトが混ざる
ext="$APPS_DIR/external"
rm -rf "$ext"
mkdir -p "$ext/vm"
cp "$port"/Kconfig "$port"/Make.defs "$port"/Makefile "$port"/CMakeLists.txt "$port"/*.c "$port"/*.h "$ext/"
cp -R "$root/vm/src" "$root/vm/include" "$ext/vm/"
mkdir -p "$ext/vm/port/hal" "$ext/vm/port/event" "$ext/vm/port/sign"
cp "$root/vm/port/hal/pps_hal.h" "$ext/vm/port/hal/"
cp "$root/vm/port/event/pps_event.h" "$root/vm/port/event/pps_event.c" "$ext/vm/port/event/"
cp "$root"/vm/port/sign/pps_sign.[ch] "$root"/vm/port/sign/pps_signed.[ch] "$ext/vm/port/sign/"

# PPS_BENCH=1：Lua 5.4 との比較（pps bench、bench/README.md）も入れる。Lua は 32 ビット整数・float の構成にする
LUA_VERSION=5.4.9
LUA_SHA256=2335b6c582a52654f94612bf10d2f4672805d05329aa6568b1d8cd9e5c6fb8e6
if [ "${PPS_BENCH:-0}" = 1 ]; then
    if [ ! -f "$WORK/lua-$LUA_VERSION/src/lua.h" ]; then
        curl -sSfL -o "$WORK/lua.tar.gz" "https://www.lua.org/ftp/lua-$LUA_VERSION.tar.gz"
        echo "$LUA_SHA256  $WORK/lua.tar.gz" | sha256sum -c - >/dev/null
        tar xzf "$WORK/lua.tar.gz" -C "$WORK"
    fi
    cp -R "$WORK/lua-$LUA_VERSION/src" "$ext/lua"
    sed "s/^#define LUA_32BITS[[:space:]].*/#define LUA_32BITS	1/" "$WORK/lua-$LUA_VERSION/src/luaconf.h" >"$ext/lua/luaconf.h"
    mkdir -p "$ext/bench"
    cp "$root"/bench/bench.c "$root"/bench/bench.h "$root"/bench/bench_data.c "$ext/bench/"
fi

configure() { # configure BOARD:CONFIG
    cd "$NUTTX_DIR"
    if [ -f .config ]; then
        make distclean >/dev/null 2>&1 || true
    fi
    ./tools/configure.sh -l "$1" >/dev/null
    kconfig-tweak --enable PICO_PICO_SCRIPT
    # pps recv PATH・pps FILE のための /tmp（RAM の上の tmpfs。pps が無ければマウントする、Kconfig の PPS_MOUNT_TMPFS）
    kconfig-tweak --enable FS_TMPFS
    # コンソールの Ctrl-C（0x03）を前面のタスクの SIGINT にする。pps は SIGINT でスクリプトを止める（DESIGN.md §10.10）
    kconfig-tweak --enable TTY_SIGINT
    # 割り込みの文字は 0x03（Ctrl-C）にする。NuttX の既定は SERIAL_CONSOLE が無いと 0x04（Ctrl-D）で、
    # usbnsh（CDC/ACM のコンソール）では Ctrl-C が効かず、PC の pps upload が送る 0x03 も無視された（実機で確認）
    kconfig-tweak --set-val TTY_SIGINT_CHAR 0x03
    # pps multi のスレッドを時間切れでも切り替える（待たずに回り続けるスクリプトがあっても、ほかが動く）
    kconfig-tweak --set-val RR_INTERVAL 10
    if [ "${PPS_BENCH:-0}" = 1 ]; then
        kconfig-tweak --enable PPS_BENCH_LUA
        kconfig-tweak --set-val PPS_STACKSIZE 16384
    fi
    # PPS_MATH_LIBM=1：数学のネイティブ。libm はツールチェーンのもの（LIBM_NONE の構成なら切り替える）
    if [ "${PPS_MATH_LIBM:-0}" = 1 ]; then
        kconfig-tweak --enable PPS_MATH_LIBM
        kconfig-tweak --set-val PPS_MAX_SLOTS 40
        if grep -q '^CONFIG_LIBM_NONE=y' .config; then
            kconfig-tweak --disable LIBM_NONE
            kconfig-tweak --enable LIBM_TOOLCHAIN
        fi
    fi
    # PPS_HAL=1：ボードの入出力。ドライバの設定はボードごと（rp2350 は下で足す）。UART は termios で速さを変える。
    # STANDARD_SERIAL：UART の上位のドライバ（/dev/ttySN）。usbnsh のようにコンソールがシリアルでない構成では、
    # これが無いと UART1 などを有効にしても /dev/ttyS* ができない
    if [ "${PPS_HAL:-0}" = 1 ]; then
        kconfig-tweak --enable PPS_HAL
        kconfig-tweak --enable STANDARD_SERIAL
        kconfig-tweak --set-val PPS_MAX_SLOTS 40
        kconfig-tweak --enable SERIAL_TERMIOS
        kconfig-tweak --enable DEV_GPIO
    fi
    # PPS_SIGN=1：署名つきの .ppbs の検証（DESIGN.md §10.12）。公開鍵は PPS_SIGN_PUBKEY（pps keygen が作る NAME.pub の中身）
    if [ "${PPS_SIGN:-0}" = 1 ]; then
        case "${PPS_SIGN_PUBKEY:-}" in
            *[!0-9a-fA-F]*|"") echo "PPS_SIGN=1 needs PPS_SIGN_PUBKEY=<64 hex digits>" >&2; exit 2 ;;
        esac
        [ "${#PPS_SIGN_PUBKEY}" = 64 ] || { echo "PPS_SIGN_PUBKEY must be 64 hex digits" >&2; exit 2; }
        kconfig-tweak --enable PPS_SIGN
        kconfig-tweak --set-str PPS_SIGN_PUBKEY "$PPS_SIGN_PUBKEY"
        [ "${PPS_SIGN_REQUIRED:-0}" = 1 ] && kconfig-tweak --enable PPS_SIGN_REQUIRED
        # 検証のあいだスタックを約 3KB 使う
        kconfig-tweak --set-val PPS_STACKSIZE 8192
    fi
    # PPS_EVENT=1：割り込み・イベント（std/event.pico）。PPS_HAL=1 が前提。GPIO の割り込みはシグナルで受ける
    if [ "${PPS_EVENT:-0}" = 1 ]; then
        [ "${PPS_HAL:-0}" = 1 ] || { echo "PPS_EVENT=1 needs PPS_HAL=1" >&2; exit 2; }
        kconfig-tweak --enable PPS_EVENT
        kconfig-tweak --set-val PPS_MAX_SLOTS 48
        kconfig-tweak --set-val DEV_GPIO_NSIGNALS 4
    fi
}

case "$target" in
sim)
    configure sim:nsh
    make olddefconfig >/dev/null
    make -j"$(nproc)" >/dev/null
    # NSH にコマンドを流し込む（sim は標準入力をコンソールにする）
    bench_cmd=""
    [ "${PPS_BENCH:-0}" = 1 ] && bench_cmd='pps bench 1'
    out=$( (sleep 2; printf 'pps info\n'; sleep 1; printf 'pps selftest\n'; sleep 5
            [ -n "$bench_cmd" ] && { printf '%s\n' "$bench_cmd"; sleep 10; }
            printf 'poweroff\n'; sleep 1) |
        timeout 60 ./nuttx 2>&1 | tr -d '\r' ) || true
    printf '%s\n' "$out" | sed -n '/pps info/,$p'
    summary=$(printf '%s\n' "$out" | grep -E '^[0-9]+ passed, [0-9]+ failed' || true)
    case "$summary" in
    *" 0 failed"*) echo "OK: $summary" ;;
    *) echo "selftest failed" >&2; exit 1 ;;
    esac
    if [ -n "$bench_cmd" ]; then
        printf '%s\n' "$out" | grep -q '^bench ok' || { echo "pps bench failed" >&2; exit 1; }
        echo "OK: pps bench"
    fi
    # pps multi（DESIGN.md §10.15）：2 本を同時に動かす。回り続けるスクリプトがあってもほかが動く、走っている間の
    # 2 つ目の pps は断る（flat ビルドは静的な領域を共有する）、Ctrl-C で全部止まる。モジュールは hostfs で渡す
    if command -v cargo >/dev/null 2>&1; then
        (cd "$root" && cargo build -q -p ppsc --bin pps)
        # NSH の 1 行は 80 文字まで（NSH_LINELEN）なので、mount に渡すディレクトリは短い場所に作る
        multi=$(mktemp -d /tmp/ppsm.XXXXXX)
        for f in "$root"/tests/tools/multi/a.pico "$root"/tests/tools/multi/b.pico "$root"/tests/tools/spin.pico; do
            "$root/target/debug/pps" build "$f" -o "$multi/$(basename "$f" .pico).ppb"
        done
        out=$( (sleep 2; printf 'mount -t hostfs -o fs=%s /host\n' "$multi"; sleep 1
                printf 'pps multi /host/spin.ppb /host/a.ppb /host/b.ppb\n'; sleep 3
                printf '\003'; sleep 2; printf 'echo exit=$?\n'; sleep 1
                printf 'pps multi /host/spin.ppb &\n'; sleep 1; printf 'pps /host/a.ppb\n'; sleep 1
                printf 'poweroff\n'; sleep 1) |
            timeout 60 ./nuttx 2>&1 | tr -d '\r' ) || true
        for want in 'a 4 end' 'b 4 end' '/host/spin.ppb: trap: STOPPED at pc=' 'exit=130' 'pps: already running'; do
            printf '%s\n' "$out" | grep -qF "$want" || { printf 'pps multi: no "%s"\n%s\n' "$want" "$out" >&2; exit 1; }
        done
        rm -rf "$multi"
        echo "OK: pps multi (2+1 scripts / Ctrl-C / already running)"
    fi
    # PC の pps upload から NSH の pps recv へ送る（DESIGN.md §8 P14）。sim の標準入出力を機器の代わりにする
    if command -v cargo >/dev/null 2>&1; then
        (cd "$root" && cargo build -q -p ppsc --bin pps)
        pps="$root/target/debug/pps"
        dev="cd '$NUTTX_DIR' && exec ./nuttx"
        e2e="$root/tests/e2e"
        std_expect=$(printf '%s\n' -5 4000000000 hello '0 7 10 4294967295 -2147483648 2147483647' ab-1 true)
        got=$(cd "$e2e" && timeout 60 "$pps" upload std.pico --exec "$dev") || { echo "pps upload failed" >&2; exit 1; }
        [ "$got" = "$std_expect" ] || { printf 'pps upload: unexpected output\n%s\n' "$got" >&2; exit 1; }
        got=$(cd "$e2e" && timeout 60 "$pps" upload std.pico --save /tmp/std.ppb --run main --exec "$dev") ||
            { echo "pps upload --save --run failed" >&2; exit 1; }
        [ "$got" = "$(printf 'saved %s bytes to /tmp/std.ppb\n%s' "$(cd "$e2e" && "$pps" build std.pico -o /tmp/pps-std.ppb && wc -c </tmp/pps-std.ppb | tr -d ' ')" "$std_expect")" ] ||
            { printf 'pps upload --save --run: unexpected output\n%s\n' "$got" >&2; exit 1; }
        if got=$(cd "$e2e" && timeout 60 "$pps" upload trap_backtrace.pico --exec "$dev"); then
            echo "pps upload: expected a trap" >&2; exit 1
        fi
        printf '%s\n' "$got" | grep -qx '  at get (inc/backtrace_lib.pico:5:5)' &&
            printf '%s\n' "$got" | grep -qx '  called from main (trap_backtrace.pico:26:9)' ||
            { printf 'pps upload: no backtrace\n%s\n' "$got" >&2; exit 1; }
        echo "OK: pps upload (pps recv - / pps recv PATH on tmpfs / backtrace)"
    else
        echo "cargo がないので pps upload の確認は飛ばします" >&2
    fi
    ;;
rp2350)
    configure "raspberrypi-pico-2:${2:-nsh}"
    # pps selftest の時間をサイクルカウンタで測る（ないとシステムティックの 10 ms 単位になる）
    kconfig-tweak --enable ARCH_PERF_EVENTS
    # memset・memmove を ARM-M 向けのアセンブリ版にする。既定の C 版は 1 バイトずつ書くループで、
    # ロードのたびに RAM 領域（既定 8 KB）を 0 で埋める memset が遅かった（ロードが約 310 µs 縮む）。
    # ARM_M_MEMCPY は有効にしない：実機で USB の NSH が応答しなくなる（bench/README.md の「実機での確認」）
    kconfig-tweak --enable ARM_M_MEMSET
    kconfig-tweak --enable ARM_M_MEMMOVE
    # PPS_HAL=1：RP2350 の I2C0（GPIO 4・5）、SPI0（16〜19）、UART1（20・21、/dev/ttyS1）、ADC（GPIO 26〜28 と温度）、
    # PWM1・PWM4（GPIO 2・3・8・9。UART0 の 0・1 とぶつからないもの）の
    # ドライバを入れる（ピンの割り当ては NuttX のボードの既定。README.md の「ボードの入出力」）
    if [ "${PPS_HAL:-0}" = 1 ]; then
        for o in I2C I2C_DRIVER RP23XX_I2C RP23XX_I2C0 RP23XX_I2C_DRIVER \
                 SPI SPI_DRIVER SPI_EXCHANGE RP23XX_SPI RP23XX_SPI0 RP23XX_SPI_DRIVER \
                 RP23XX_UART1 ADC ANALOG RP23XX_ADC RP23XX_ADC_CHANNEL0 RP23XX_ADC_CHANNEL1 \
                 RP23XX_ADC_CHANNEL2 RP23XX_ADC_TEMPERATURE PWM RP23XX_PWM RP23XX_PWM1 RP23XX_PWM4; do
            kconfig-tweak --enable "$o"
        done
        kconfig-tweak --set-val PWM_NCHANNELS 2
    fi
    if ! command -v picotool >/dev/null 2>&1; then
        echo "picotool がないので UF2 は作りません（ELF の nuttx だけ）" >&2
        kconfig-tweak --disable RP23XX_UF2_BINARY
    fi
    make olddefconfig >/dev/null
    make -j"$(nproc)" >/dev/null
    arm-none-eabi-size nuttx
    ls -l "$NUTTX_DIR"/nuttx "$NUTTX_DIR"/nuttx.uf2 2>/dev/null || true
    ;;
*)
    echo "usage: $0 sim | rp2350 [nsh|usbnsh]" >&2
    exit 2
    ;;
esac
