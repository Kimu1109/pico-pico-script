# C の単体テスト（API・opcode 表の健全性）
add_executable(test_api unit/test_api.c)
target_link_libraries(test_api PRIVATE tsvm)
add_test(NAME unit.api COMMAND test_api)

# ts_run が起動し、使い方の誤りを終了コード 2 で報告すること
add_test(NAME posix.usage COMMAND ts_run)
set_tests_properties(posix.usage PROPERTIES WILL_FAIL ON)
