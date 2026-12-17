# VM 本体（デバイス側）。C99、依存なし。
add_library(ppsvm STATIC
    src/interp.c
    src/loader.c
    src/verify.c
    src/mem.c
)
target_include_directories(ppsvm PUBLIC include PRIVATE src)

if(PPS_ENABLE_F32)
    target_compile_definitions(ppsvm PUBLIC PPS_ENABLE_F32)
endif()
if(PPS_TRUSTED_BYTECODE)
    target_compile_definitions(ppsvm PUBLIC PPS_TRUSTED_BYTECODE)
endif()
if(PPS_USE_COMPUTED_GOTO)
    target_compile_definitions(ppsvm PRIVATE PPS_USE_COMPUTED_GOTO)
endif()

# PC 上のテスト用ホスト
add_executable(pps_run port/posix/pps_run.c port/posix/natives.c port/posix/ppd.c)
target_link_libraries(pps_run PRIVATE ppsvm)
