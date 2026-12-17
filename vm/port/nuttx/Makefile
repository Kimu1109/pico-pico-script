# pico-pico-script の VM を NSH のコマンドとしてビルドする（README.md を参照）
include $(APPDIR)/Make.defs

PROGNAME  = $(CONFIG_PPS_PROGNAME)
PRIORITY  = $(CONFIG_PPS_PRIORITY)
STACKSIZE = $(CONFIG_PPS_STACKSIZE)
MODULE    = $(CONFIG_PICO_PICO_SCRIPT)

# VM のソース：build.sh がコピーした ./vm があればそれ、なければリポジトリの中（../..）
PPS_VM := $(if $(wildcard $(CURDIR)/vm/src/interp.c),$(CURDIR)/vm,$(abspath $(CURDIR)/../..))

VPATH  += $(PPS_VM)/src
CSRCS   = interp.c loader.c verify.c mem.c pps_natives.c pps_tests.c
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

include $(APPDIR)/Application.mk
