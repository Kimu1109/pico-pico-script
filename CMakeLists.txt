cmake_minimum_required(VERSION 3.16)
project(tinyscript C)

option(TS_ENABLE_F32          "f32 命令を有効にする"                         ON)
option(TS_TRUSTED_BYTECODE    "ロード時検証（spec §6 手順5・6）を省く"        OFF)
option(TS_USE_COMPUTED_GOTO   "computed goto でディスパッチする（GCC/Clang）" ON)
option(TS_SANITIZE            "ASan と UBSan を有効にする（PC 上のテスト用）" OFF)
option(TS_FUZZ                "libFuzzer のファジング対象 fuzz_load をビルドする（clang のみ）" OFF)
option(TS_BUILD_TOOLS         "Rust のツール（tsasm/tsdis/tstest）をビルドして VM テストを回す" ON)

if(TS_USE_COMPUTED_GOTO AND NOT CMAKE_C_COMPILER_ID MATCHES "GNU|Clang")
    message(STATUS "computed goto はこのコンパイラでは使えないため switch にします")
    set(TS_USE_COMPUTED_GOTO OFF CACHE BOOL "" FORCE)
endif()

set(CMAKE_C_STANDARD 99)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_C_EXTENSIONS OFF)

if(CMAKE_C_COMPILER_ID MATCHES "GNU|Clang")
    add_compile_options(-Wall -Wextra -Wpedantic -Werror)
    if(TS_SANITIZE)
        add_compile_options(-fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer)
        add_link_options(-fsanitize=address,undefined)
    endif()
endif()

enable_testing()

add_subdirectory(vm)
add_subdirectory(tests)
