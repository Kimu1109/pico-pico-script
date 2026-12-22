cmake_minimum_required(VERSION 3.16)
project(pico-pico-script VERSION 1.0.0 LANGUAGES C)

option(PPS_ENABLE_F32          "f32 命令を有効にする"                         ON)
option(PPS_TRUSTED_BYTECODE    "ロード時検証（spec §6 手順5・6）を省く"        OFF)
option(PPS_USE_COMPUTED_GOTO   "computed goto でディスパッチする（GCC/Clang）" ON)
option(PPS_SANITIZE            "ASan と UBSan を有効にする（PC 上のテスト用）" OFF)
option(PPS_FUZZ                "libFuzzer のファジング対象 fuzz_load をビルドする（clang のみ）" OFF)
option(PPS_BUILD_TOOLS         "Rust のツール（ppsasm/ppsdis/ppstest）をビルドして VM テストを回す" ON)
option(PPS_BIND_TESTS          "C・C++・Rust でバインドしたネイティブを pps_run に入れ、e2e で呼ぶ（C++ と cargo が必要）" ON)

if(PPS_USE_COMPUTED_GOTO AND NOT CMAKE_C_COMPILER_ID MATCHES "GNU|Clang")
    message(STATUS "computed goto はこのコンパイラでは使えないため switch にします")
    set(PPS_USE_COMPUTED_GOTO OFF CACHE BOOL "" FORCE)
endif()

set(CMAKE_C_STANDARD 99)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_C_EXTENSIONS OFF)

# バインドのテスト（DESIGN.md §6.1、tests/bind/）は C++17 の pps_bind.hpp を使う
if(PPS_BUILD_TOOLS AND PPS_BIND_TESTS)
    enable_language(CXX)
    set(CMAKE_CXX_STANDARD 17)
    set(CMAKE_CXX_STANDARD_REQUIRED ON)
    set(CMAKE_CXX_EXTENSIONS OFF)
endif()

if(CMAKE_C_COMPILER_ID MATCHES "GNU|Clang")
    add_compile_options(-Wall -Wextra -Wpedantic -Werror)
    if(PPS_SANITIZE)
        add_compile_options(-fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer)
        add_link_options(-fsanitize=address,undefined)
    endif()
endif()

enable_testing()

add_subdirectory(vm)
add_subdirectory(tests)
