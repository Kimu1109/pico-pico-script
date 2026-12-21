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
add_executable(pps_run port/posix/pps_run.c port/posix/natives.c port/posix/ppd.c
               port/sign/pps_sign.c port/sign/pps_signed.c)
target_include_directories(pps_run PRIVATE port/sign)
target_link_libraries(pps_run PRIVATE ppsvm)
# ボードの入出力（std/gpio.pico・i2c・spi・uart・adc・pwm、DESIGN.md §4.8）を試験用の偽の機器につなぐ
target_sources(pps_run PRIVATE port/posix/hal_fake.c port/hal/pps_hal_bind.c)
target_include_directories(pps_run PRIVATE port/hal)
target_compile_definitions(pps_run PRIVATE PPS_RUN_HAL)
# 割り込み・イベント（std/event.pico、DESIGN.md §10.11）。タイマーと偽の GPIO の変化で試す
target_sources(pps_run PRIVATE port/posix/events.c port/event/pps_event.c port/event/pps_event_bind.c)
target_include_directories(pps_run PRIVATE port/event port/posix)
target_compile_definitions(pps_run PRIVATE PPS_RUN_EVENT)
# f32 のビルドでは、C の libm を呼ぶ数学のネイティブ（std/math_libm.pico、DESIGN.md §4.8）も入れる
if(PPS_ENABLE_F32)
    target_sources(pps_run PRIVATE port/math/pps_math_libm.c)
    target_include_directories(pps_run PRIVATE port/math)
    target_compile_definitions(pps_run PRIVATE PPS_RUN_MATH_LIBM)
    find_library(PPS_LIBM m)
    if(PPS_LIBM)
        target_link_libraries(pps_run PRIVATE ${PPS_LIBM})
    endif()
endif()
