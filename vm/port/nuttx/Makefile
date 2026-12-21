# pico-pico-script の VM を NSH のコマンドとしてビルドする（README.md を参照）
include $(APPDIR)/Make.defs

PROGNAME  = $(CONFIG_PPS_PROGNAME)
PRIORITY  = $(CONFIG_PPS_PRIORITY)
STACKSIZE = $(CONFIG_PPS_STACKSIZE)
MODULE    = $(CONFIG_PICO_PICO_SCRIPT)

# VM のソース：build.sh がコピーした ./vm があればそれ、なければリポジトリの中（../..）
PPS_VM := $(if $(wildcard $(CURDIR)/vm/src/interp.c),$(CURDIR)/vm,$(abspath $(CURDIR)/../..))

VPATH  += $(PPS_VM)/src
CSRCS   = interp.c loader.c verify.c mem.c pps_tests.c pps_recv.c
# ネイティブの表：数学のネイティブ（Kconfig の PPS_MATH_LIBM）を入れるなら natives.pico と std/math_libm.pico から作った表（_math）
# ボードの入出力（Kconfig の PPS_HAL）を入れるなら、std/gpio.pico などから作った表（_hal）と実装 pps_hal_nuttx.c
# 割り込み・イベント（PPS_EVENT。PPS_HAL が前提）を入れるなら std/event.pico も足した表（_hal_event）と vm/port/event と pps_events_nuttx.c
PPS_NATIVES = pps_natives$(if $(filter y,$(CONFIG_PPS_HAL)),_hal)$(if $(filter y,$(CONFIG_PPS_EVENT)),_event)$(if $(filter y,$(CONFIG_PPS_MATH_LIBM)),_math).c
CSRCS  += $(PPS_NATIVES)
ifeq ($(CONFIG_PPS_HAL),y)
CSRCS  += pps_hal_nuttx.c
CFLAGS += ${INCDIR_PREFIX}$(PPS_VM)/port/hal
endif
ifeq ($(CONFIG_PPS_EVENT),y)
CSRCS  += pps_event.c pps_events_nuttx.c
VPATH  += $(PPS_VM)/port/event
CFLAGS += ${INCDIR_PREFIX}$(PPS_VM)/port/event
endif
ifeq ($(CONFIG_PPS_SIGN),y)
CSRCS  += pps_sign.c pps_signed.c
VPATH  += $(PPS_VM)/port/sign
CFLAGS += ${INCDIR_PREFIX}$(PPS_VM)/port/sign
endif
MAINSRC = pps_main.c

CFLAGS += ${INCDIR_PREFIX}$(PPS_VM)/include ${INCDIR_PREFIX}$(PPS_VM)/src
CFLAGS += -std=gnu99

ifeq ($(CONFIG_PPS_ENABLE_F32),y)
CFLAGS += ${DEFINE_PREFIX}PPS_ENABLE_F32
endif
ifeq ($(CONFIG_PPS_TRUSTED_BYTECODE),y)
CFLAGS += ${DEFINE_PREFIX}PPS_TRUSTED_BYTECODE
endif
ifeq ($(CONFIG_PPS_USE_COMPUTED_GOTO),y)
CFLAGS += ${DEFINE_PREFIX}PPS_USE_COMPUTED_GOTO
endif
# interp.c だけ -O2（振り分けを各命令に複製する。Kconfig の PPS_INTERP_O2）。NuttX の COMPILE は
# 「ソースのパス_CFLAGS」をそのファイルにだけ足す（VPATH で見つけたパスになる）
ifeq ($(CONFIG_PPS_INTERP_O2),y)
$(PPS_VM)/src/interp.c_CFLAGS += -O2
endif

# pps bench（Lua との比較）。bench/ は build.sh がコピーしたものか、リポジトリの中。Lua は ./lua に置く
ifeq ($(CONFIG_PPS_BENCH_LUA),y)
PPS_BENCH := $(if $(wildcard $(CURDIR)/bench/bench.c),$(CURDIR)/bench,$(abspath $(CURDIR)/../../../bench))
PPS_LUA   := $(CURDIR)/lua
LUA_CORE  := $(filter-out lua.c luac.c onelua.c linit.c %lib.c,$(notdir $(wildcard $(PPS_LUA)/*.c))) lauxlib.c
VPATH     += $(PPS_BENCH) $(PPS_LUA)
CSRCS     += bench.c bench_data.c $(LUA_CORE)
CFLAGS    += ${INCDIR_PREFIX}$(PPS_BENCH) ${INCDIR_PREFIX}$(PPS_LUA)
# ロケールは使わない（CONFIG_LIBC_LOCALE なしでは strcoll がない。"C" ロケールの strcoll は strcmp と同じ）
CFLAGS    += "-Dlua_getlocaledecpoint()='.'" -Dstrcoll=strcmp
endif

include $(APPDIR)/Application.mk
