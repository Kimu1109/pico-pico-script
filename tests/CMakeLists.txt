# C の単体テスト（API・opcode 表の健全性）
add_executable(test_api unit/test_api.c)
target_link_libraries(test_api PRIVATE ppsvm)
add_test(NAME unit.api COMMAND test_api)

# pps_run が起動し、使い方の誤りを終了コード 2 で報告すること
add_test(NAME posix.usage COMMAND pps_run)
set_tests_properties(posix.usage PROPERTIES WILL_FAIL ON)

# VM テスト：tests/vm/*.ppsa を ppsasm でアセンブルし、pps_run で実行して期待結果と比べる。
# ランナー（ppstest）は Rust で書いてあるので cargo が必要。
if(PPS_BUILD_TOOLS)
    find_program(CARGO cargo)
    if(NOT CARGO)
        message(FATAL_ERROR "cargo が見つかりません。Rust を入れるか -DPPS_BUILD_TOOLS=OFF を指定してください")
    endif()
    set(PPS_CARGO_DIR ${CMAKE_BINARY_DIR}/cargo)
    add_custom_target(ppstools ALL
        COMMAND ${CARGO} build --quiet -p ppstools -p ppsc --target-dir ${PPS_CARGO_DIR}
        WORKING_DIRECTORY ${PROJECT_SOURCE_DIR}
        COMMENT "Building Rust tools (ppsasm, ppsdis, ppstest, ppsc, ppsctest)"
        USES_TERMINAL)
    set(PPSTEST ${PPS_CARGO_DIR}/debug/ppstest)
    set(PPSCTEST ${PPS_CARGO_DIR}/debug/ppsctest)

    file(GLOB PPS_VM_TESTS CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/vm/*.ppsa)
    foreach(t IN LISTS PPS_VM_TESTS)
        get_filename_component(name ${t} NAME_WE)
        add_test(NAME vm.${name}
                 COMMAND ${PPSTEST} run --pps-run $<TARGET_FILE:pps_run> --work ${CMAKE_BINARY_DIR}/ppb ${t})
        set_tests_properties(vm.${name} PROPERTIES SKIP_RETURN_CODE 77)
    endforeach()
    add_test(NAME vm.coverage COMMAND ${PPSTEST} coverage ${CMAKE_CURRENT_SOURCE_DIR}/vm)

    # コンパイラ（DESIGN.md §8 P3）：ゴールデン（.pico → 逆アセンブル）、型エラー、e2e（コンパイルして pps_run で実行）
    file(GLOB PPS_GOLDEN_TESTS CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/compiler/*.pico)
    foreach(t IN LISTS PPS_GOLDEN_TESTS)
        get_filename_component(name ${t} NAME_WE)
        add_test(NAME compiler.golden.${name} COMMAND ${PPSCTEST} golden ${t})
    endforeach()
    file(GLOB PPS_ERROR_TESTS CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/compiler/errors/*.pico)
    foreach(t IN LISTS PPS_ERROR_TESTS)
        get_filename_component(name ${t} NAME_WE)
        add_test(NAME compiler.error.${name} COMMAND ${PPSCTEST} error ${t})
    endforeach()
    file(GLOB PPS_E2E_TESTS CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/e2e/*.pico)
    foreach(t IN LISTS PPS_E2E_TESTS)
        get_filename_component(name ${t} NAME_WE)
        add_test(NAME e2e.${name}
                 COMMAND ${PPSCTEST} e2e --pps-run $<TARGET_FILE:pps_run> --work ${CMAKE_BINARY_DIR}/e2e ${t})
        set_tests_properties(e2e.${name} PROPERTIES SKIP_RETURN_CODE 77)
    endforeach()
endif()

# ファジング（DESIGN.md §1 の安全性の確認）。VM を PPS_STEP_LIMIT 付きで別にビルドする。
# PPS_TRUSTED_BYTECODE では検証を省くので、壊れたモジュールで落ちるのは仕様どおり。対象外にする。
if(NOT PPS_TRUSTED_BYTECODE)
set(PPS_VM_SOURCES
    ${PROJECT_SOURCE_DIR}/vm/src/interp.c
    ${PROJECT_SOURCE_DIR}/vm/src/loader.c
    ${PROJECT_SOURCE_DIR}/vm/src/verify.c
    ${PROJECT_SOURCE_DIR}/vm/src/mem.c)
get_target_property(PPS_VM_DEFS ppsvm COMPILE_DEFINITIONS)
if(NOT PPS_VM_DEFS)
    set(PPS_VM_DEFS "")
endif()

function(pps_fuzz_target name)
    add_executable(${name} ${ARGN} ${PPS_VM_SOURCES})
    target_include_directories(${name} PRIVATE ${PROJECT_SOURCE_DIR}/vm/include ${PROJECT_SOURCE_DIR}/vm/src)
    target_compile_definitions(${name} PRIVATE PPS_STEP_LIMIT=100000 ${PPS_VM_DEFS})
endfunction()

# コーパス（tests/fuzz/corpus）の再生。どのコンパイラでも回帰テストとして回す。
pps_fuzz_target(fuzz_replay fuzz/fuzz_load.c fuzz/replay.c)
set_target_properties(fuzz_replay PROPERTIES C_EXTENSIONS ON) # opendir / stat
add_test(NAME fuzz.replay COMMAND fuzz_replay ${CMAKE_CURRENT_SOURCE_DIR}/fuzz/corpus)

# libFuzzer 本体（clang のみ）：cmake -DPPS_FUZZ=ON -DCMAKE_C_COMPILER=clang
if(PPS_FUZZ)
    if(NOT CMAKE_C_COMPILER_ID MATCHES "Clang")
        message(FATAL_ERROR "PPS_FUZZ には clang が必要です")
    endif()
    pps_fuzz_target(fuzz_load fuzz/fuzz_load.c)
    target_compile_options(fuzz_load PRIVATE -fsanitize=fuzzer,address,undefined -fno-sanitize-recover=all)
    target_link_options(fuzz_load PRIVATE -fsanitize=fuzzer,address,undefined)
endif()
endif()
