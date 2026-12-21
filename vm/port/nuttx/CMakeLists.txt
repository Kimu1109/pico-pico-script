# pico-pico-script の VM を NSH のコマンドとしてビルドする（NuttX の CMake ビルド用。make 版は Makefile）
if(CONFIG_PICO_PICO_SCRIPT)
  # VM のソース：build.sh がコピーした ./vm があればそれ、なければリポジトリの中（../..）
  set(PPS_PORT_DIR ${CMAKE_CURRENT_LIST_DIR})
  if(EXISTS ${PPS_PORT_DIR}/vm/src/interp.c)
    set(PPS_VM ${PPS_PORT_DIR}/vm)
  else()
    get_filename_component(PPS_VM ${PPS_PORT_DIR}/../.. ABSOLUTE)
  endif()

  set(PPS_DEFS)
  if(CONFIG_PPS_ENABLE_F32)
    list(APPEND PPS_DEFS PPS_ENABLE_F32)
  endif()
  if(CONFIG_PPS_TRUSTED_BYTECODE)
    list(APPEND PPS_DEFS PPS_TRUSTED_BYTECODE)
  endif()
  if(CONFIG_PPS_USE_COMPUTED_GOTO)
    list(APPEND PPS_DEFS PPS_USE_COMPUTED_GOTO)
  endif()

  # pps bench（Lua との比較）。bench/ は build.sh がコピーしたものか、リポジトリの中。Lua は ./lua に置く
  set(PPS_BENCH_SRCS)
  set(PPS_BENCH_INCS)
  if(CONFIG_PPS_BENCH_LUA)
    if(EXISTS ${PPS_PORT_DIR}/bench/bench.c)
      set(PPS_BENCH ${PPS_PORT_DIR}/bench)
    else()
      get_filename_component(PPS_BENCH ${PPS_PORT_DIR}/../../../bench ABSOLUTE)
    endif()
    set(PPS_LUA ${PPS_PORT_DIR}/lua)
    file(GLOB PPS_LUA_ALL ${PPS_LUA}/*.c)
    foreach(f ${PPS_LUA_ALL})
      get_filename_component(n ${f} NAME)
      if(NOT n MATCHES "^(lua|luac|onelua|linit)\\.c$" AND NOT n MATCHES "lib\\.c$")
        list(APPEND PPS_BENCH_SRCS ${f})
      endif()
    endforeach()
    list(APPEND PPS_BENCH_SRCS ${PPS_LUA}/lauxlib.c ${PPS_BENCH}/bench.c ${PPS_BENCH}/bench_data.c)
    list(APPEND PPS_BENCH_INCS ${PPS_BENCH} ${PPS_LUA})
    # ロケールは使わない（CONFIG_LIBC_LOCALE なしでは strcoll がない。"C" ロケールの strcoll は strcmp と同じ）
    list(APPEND PPS_DEFS "lua_getlocaledecpoint()='.'" strcoll=strcmp)
  endif()

  # ネイティブの表：数学のネイティブ（Kconfig の PPS_MATH_LIBM）を入れるなら natives.pico と std/math_libm.pico から作った表
  # ボードの入出力（Kconfig の PPS_HAL）を入れるなら、std/gpio.pico などから作った表（_hal）と実装 pps_hal_nuttx.c
  set(PPS_NATIVES_NAME pps_natives)
  set(PPS_HAL_SRCS)
  if(CONFIG_PPS_HAL)
    string(APPEND PPS_NATIVES_NAME _hal)
    set(PPS_HAL_SRCS pps_hal_nuttx.c)
  endif()
  set(PPS_EVENT_SRCS)
  if(CONFIG_PPS_EVENT)
    string(APPEND PPS_NATIVES_NAME _event)
    set(PPS_EVENT_SRCS ${PPS_VM}/port/event/pps_event.c pps_events_nuttx.c)
  endif()
  set(PPS_SIGN_SRCS)
  if(CONFIG_PPS_SIGN)
    set(PPS_SIGN_SRCS ${PPS_VM}/port/sign/pps_sign.c ${PPS_VM}/port/sign/pps_signed.c)
  endif()
  if(CONFIG_PPS_MATH_LIBM)
    string(APPEND PPS_NATIVES_NAME _math)
  endif()
  set(PPS_NATIVES_SRC ${PPS_NATIVES_NAME}.c)

  # interp.c だけ -O2（振り分けを各命令に複製する。Kconfig の PPS_INTERP_O2）
  if(CONFIG_PPS_INTERP_O2)
    set_source_files_properties(${PPS_VM}/src/interp.c PROPERTIES COMPILE_OPTIONS -O2)
  endif()

  nuttx_add_application(
    NAME
    ${CONFIG_PPS_PROGNAME}
    SRCS
    pps_main.c
    ${PPS_NATIVES_SRC}
    ${PPS_HAL_SRCS}
    ${PPS_EVENT_SRCS}
    ${PPS_SIGN_SRCS}
    pps_tests.c
    pps_recv.c
    ${PPS_VM}/src/interp.c
    ${PPS_VM}/src/loader.c
    ${PPS_VM}/src/verify.c
    ${PPS_VM}/src/mem.c
    ${PPS_BENCH_SRCS}
    INCLUDE_DIRECTORIES
    ${PPS_VM}/include
    ${PPS_VM}/src
    ${PPS_VM}/port/hal
    ${PPS_VM}/port/event
    ${PPS_VM}/port/sign
    ${PPS_PORT_DIR}
    ${PPS_BENCH_INCS}
    DEFINITIONS
    ${PPS_DEFS}
    STACKSIZE
    ${CONFIG_PPS_STACKSIZE}
    PRIORITY
    ${CONFIG_PPS_PRIORITY}
    MODULE
    ${CONFIG_PICO_PICO_SCRIPT})
endif()
