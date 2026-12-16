# C の単体テスト（API・opcode 表の健全性）
add_executable(test_api unit/test_api.c)
target_link_libraries(test_api PRIVATE tsvm)
add_test(NAME unit.api COMMAND test_api)

# ts_run が起動し、使い方の誤りを終了コード 2 で報告すること
add_test(NAME posix.usage COMMAND ts_run)
set_tests_properties(posix.usage PROPERTIES WILL_FAIL ON)

# VM テスト：tests/vm/*.tsa を tsasm でアセンブルし、ts_run で実行して期待結果と比べる。
# ランナー（tstest）は Rust で書いてあるので cargo が必要。
if(TS_BUILD_TOOLS)
    find_program(CARGO cargo)
    if(NOT CARGO)
        message(FATAL_ERROR "cargo が見つかりません。Rust を入れるか -DTS_BUILD_TOOLS=OFF を指定してください")
    endif()
    set(TS_CARGO_DIR ${CMAKE_BINARY_DIR}/cargo)
    add_custom_target(tstools ALL
        COMMAND ${CARGO} build --quiet -p tstools --target-dir ${TS_CARGO_DIR}
        WORKING_DIRECTORY ${PROJECT_SOURCE_DIR}
        COMMENT "Building Rust tools (tsasm, tsdis, tstest)"
        USES_TERMINAL)
    set(TSTEST ${TS_CARGO_DIR}/debug/tstest)

    file(GLOB TS_VM_TESTS CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/vm/*.tsa)
    foreach(t IN LISTS TS_VM_TESTS)
        get_filename_component(name ${t} NAME_WE)
        add_test(NAME vm.${name}
                 COMMAND ${TSTEST} run --ts-run $<TARGET_FILE:ts_run> --work ${CMAKE_BINARY_DIR}/tsb ${t})
        set_tests_properties(vm.${name} PROPERTIES SKIP_RETURN_CODE 77)
    endforeach()
    add_test(NAME vm.coverage COMMAND ${TSTEST} coverage ${CMAKE_CURRENT_SOURCE_DIR}/vm)
endif()

# ファジング（DESIGN.md §1 の安全性の確認）。VM を TS_STEP_LIMIT 付きで別にビルドする。
# TS_TRUSTED_BYTECODE では検証を省くので、壊れたモジュールで落ちるのは仕様どおり。対象外にする。
if(NOT TS_TRUSTED_BYTECODE)
set(TS_VM_SOURCES
    ${PROJECT_SOURCE_DIR}/vm/src/interp.c
    ${PROJECT_SOURCE_DIR}/vm/src/loader.c
    ${PROJECT_SOURCE_DIR}/vm/src/verify.c
    ${PROJECT_SOURCE_DIR}/vm/src/mem.c)
get_target_property(TS_VM_DEFS tsvm COMPILE_DEFINITIONS)
if(NOT TS_VM_DEFS)
    set(TS_VM_DEFS "")
endif()

function(ts_fuzz_target name)
    add_executable(${name} ${ARGN} ${TS_VM_SOURCES})
    target_include_directories(${name} PRIVATE ${PROJECT_SOURCE_DIR}/vm/include ${PROJECT_SOURCE_DIR}/vm/src)
    target_compile_definitions(${name} PRIVATE TS_STEP_LIMIT=100000 ${TS_VM_DEFS})
endfunction()

# コーパス（tests/fuzz/corpus）の再生。どのコンパイラでも回帰テストとして回す。
ts_fuzz_target(fuzz_replay fuzz/fuzz_load.c fuzz/replay.c)
set_target_properties(fuzz_replay PROPERTIES C_EXTENSIONS ON) # opendir / stat
add_test(NAME fuzz.replay COMMAND fuzz_replay ${CMAKE_CURRENT_SOURCE_DIR}/fuzz/corpus)

# libFuzzer 本体（clang のみ）：cmake -DTS_FUZZ=ON -DCMAKE_C_COMPILER=clang
if(TS_FUZZ)
    if(NOT CMAKE_C_COMPILER_ID MATCHES "Clang")
        message(FATAL_ERROR "TS_FUZZ には clang が必要です")
    endif()
    ts_fuzz_target(fuzz_load fuzz/fuzz_load.c)
    target_compile_options(fuzz_load PRIVATE -fsanitize=fuzzer,address,undefined -fno-sanitize-recover=all)
    target_link_options(fuzz_load PRIVATE -fsanitize=fuzzer,address,undefined)
endif()
endif()
