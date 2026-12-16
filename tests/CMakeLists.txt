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
