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

  nuttx_add_application(
    NAME
    ${CONFIG_PPS_PROGNAME}
    SRCS
    pps_main.c
    pps_natives.c
    pps_tests.c
    ${PPS_VM}/src/interp.c
    ${PPS_VM}/src/loader.c
    ${PPS_VM}/src/verify.c
    ${PPS_VM}/src/mem.c
    INCLUDE_DIRECTORIES
    ${PPS_VM}/include
    ${PPS_VM}/src
    ${PPS_PORT_DIR}
    DEFINITIONS
    ${PPS_DEFS}
    STACKSIZE
    ${CONFIG_PPS_STACKSIZE}
    PRIORITY
    ${CONFIG_PPS_PRIORITY}
    MODULE
    ${CONFIG_PICO_PICO_SCRIPT})
endif()
