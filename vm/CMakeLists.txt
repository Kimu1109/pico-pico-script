# VM 本体（デバイス側）。C99、依存なし。
add_library(tsvm STATIC
    src/interp.c
    src/loader.c
    src/verify.c
    src/mem.c
)
target_include_directories(tsvm PUBLIC include PRIVATE src)

if(TS_ENABLE_F32)
    target_compile_definitions(tsvm PUBLIC TS_ENABLE_F32)
endif()
if(TS_TRUSTED_BYTECODE)
    target_compile_definitions(tsvm PUBLIC TS_TRUSTED_BYTECODE)
endif()
if(TS_USE_COMPUTED_GOTO)
    target_compile_definitions(tsvm PRIVATE TS_USE_COMPUTED_GOTO)
endif()

# PC 上のテスト用ホスト
add_executable(ts_run port/posix/ts_run.c port/posix/natives.c)
target_link_libraries(ts_run PRIVATE tsvm)
