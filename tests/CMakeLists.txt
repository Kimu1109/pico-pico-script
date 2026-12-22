# C の単体テスト（API・opcode 表の健全性）
add_executable(test_api unit/test_api.c)
target_link_libraries(test_api PRIVATE ppsvm)
add_test(NAME unit.api COMMAND test_api)

# 署名の検証（vm/port/sign、DESIGN.md §10.12）：RFC 8032 のテストベクタ（Rust 側は compiler/src/ed25519.rs が同じ表を使う）
add_executable(test_sign sign/sign_test.c ${PROJECT_SOURCE_DIR}/vm/port/sign/pps_sign.c)
target_include_directories(test_sign PRIVATE ${PROJECT_SOURCE_DIR}/vm/port/sign)
add_test(NAME sign.vectors COMMAND test_sign ${CMAKE_CURRENT_SOURCE_DIR}/sign/vectors.txt)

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
    set(PPS_CARGO_PACKAGES -p ppstools -p ppsc)
    set(PPS_BIND_RUST_LIB ${PPS_CARGO_DIR}/debug/libpps_bind_test.a)
    if(PPS_BIND_TESTS)
        list(APPEND PPS_CARGO_PACKAGES -p pps-bind-test)
    endif()
    add_custom_target(ppstools ALL
        COMMAND ${CARGO} build --quiet ${PPS_CARGO_PACKAGES} --target-dir ${PPS_CARGO_DIR}
        BYPRODUCTS ${PPS_BIND_RUST_LIB} ${PPS_CARGO_DIR}/debug/ppsbind
        WORKING_DIRECTORY ${PROJECT_SOURCE_DIR}
        COMMENT "Building Rust tools (ppsasm, ppsdis, ppstest, ppsc, ppsctest, ppsbind)"
        USES_TERMINAL)
    set(PPSTEST ${PPS_CARGO_DIR}/debug/ppstest)
    set(PPSCTEST ${PPS_CARGO_DIR}/debug/ppsctest)
    set(PPSBIND ${PPS_CARGO_DIR}/debug/ppsbind)

    # バインド（DESIGN.md §6.1）：C（ppsbind が生成）・C++（pps_bind.hpp）・Rust（pps-native）でバインドした
    # tests/bind/ の関数を pps_run に結合する（PPS_RUN_BIND）。e2e の `// requires: bind` のテストが呼ぶ。
    if(PPS_BIND_TESTS)
        set(PPS_BIND_GEN ${CMAKE_BINARY_DIR}/bind)
        add_custom_command(
            OUTPUT ${PPS_BIND_GEN}/c_bind.c ${PPS_BIND_GEN}/c_bind.h
            COMMAND ${CMAKE_COMMAND} -E make_directory ${PPS_BIND_GEN}
            COMMAND ${PPSBIND} ${CMAKE_CURRENT_SOURCE_DIR}/bind/c.pico -o ${PPS_BIND_GEN}/c_bind.c
                    --header ${PPS_BIND_GEN}/c_bind.h --table pps_test_c_natives
            DEPENDS ppstools ${PPSBIND} ${CMAKE_CURRENT_SOURCE_DIR}/bind/c.pico
            COMMENT "ppsbind tests/bind/c.pico")
        add_library(pps_bind_tests STATIC
            ${PPS_BIND_GEN}/c_bind.c
            ${CMAKE_CURRENT_SOURCE_DIR}/bind/c_impl.c
            ${CMAKE_CURRENT_SOURCE_DIR}/bind/cxx_natives.cpp)
        set_source_files_properties(${CMAKE_CURRENT_SOURCE_DIR}/bind/cxx_natives.cpp
            PROPERTIES COMPILE_OPTIONS "-fno-exceptions;-fno-rtti")
        target_include_directories(pps_bind_tests PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/bind ${PPS_BIND_GEN})
        # Rust の staticlib は std を含むので、そのシステムライブラリも要る（cargo rustc -- --print native-static-libs）
        find_package(Threads REQUIRED)
        target_link_libraries(pps_bind_tests PUBLIC ppsvm ${PPS_BIND_RUST_LIB} ppsvm Threads::Threads ${CMAKE_DL_LIBS} m)
        add_dependencies(pps_bind_tests ppstools)
        target_link_libraries(pps_run PRIVATE pps_bind_tests)
        target_compile_definitions(pps_run PRIVATE PPS_RUN_BIND)
        set_target_properties(pps_run PROPERTIES LINKER_LANGUAGE CXX)
        add_dependencies(pps_run ppstools)
    endif()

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
    # 複数のエラー（DESIGN.md §5）
    file(GLOB PPS_MULTI_ERROR_TESTS CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/compiler/multi/*.pico)
    foreach(t IN LISTS PPS_MULTI_ERROR_TESTS)
        get_filename_component(name ${t} NAME_WE)
        add_test(NAME compiler.errors.${name} COMMAND ${PPSCTEST} errors ${t})
    endforeach()
    file(GLOB PPS_E2E_TESTS CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/e2e/*.pico)
    foreach(t IN LISTS PPS_E2E_TESTS)
        get_filename_component(name ${t} NAME_WE)
        add_test(NAME e2e.${name}
                 COMMAND ${PPSCTEST} e2e --pps-run $<TARGET_FILE:pps_run> --work ${CMAKE_BINARY_DIR}/e2e ${t})
        set_tests_properties(e2e.${name} PROPERTIES SKIP_RETURN_CODE 77)
    endforeach()
    # サンプル（examples/、docs/tutorial.md）：e2e と同じ形で、PC の pps_run（偽の機器）での出力を確かめる
    file(GLOB PPS_EXAMPLES CONFIGURE_DEPENDS ${PROJECT_SOURCE_DIR}/examples/*.pico)
    foreach(t IN LISTS PPS_EXAMPLES)
        get_filename_component(name ${t} NAME_WE)
        add_test(NAME examples.${name}
                 COMMAND ${PPSCTEST} e2e --pps-run $<TARGET_FILE:pps_run> --work ${CMAKE_BINARY_DIR}/examples ${t})
        set_tests_properties(examples.${name} PROPERTIES SKIP_RETURN_CODE 77)
    endforeach()

    # 移植のテンプレート（vm/port/template、docs/porting.md）：ppsbind で表を作ってビルドし、std を使うスクリプトを動かす
    set(PPS_TPL ${PROJECT_SOURCE_DIR}/vm/port/template)
    set(PPS_TPL_GEN ${CMAKE_BINARY_DIR}/template)
    add_custom_command(
        OUTPUT ${PPS_TPL_GEN}/natives_bind.c ${PPS_TPL_GEN}/natives_bind.h
        COMMAND ${CMAKE_COMMAND} -E make_directory ${PPS_TPL_GEN}
        COMMAND ${PPSBIND} ${PPS_TPL}/natives.pico -o ${PPS_TPL_GEN}/natives_bind.c
                --header ${PPS_TPL_GEN}/natives_bind.h --table port_natives
        DEPENDS ppstools ${PPSBIND} ${PPS_TPL}/natives.pico
        COMMENT "ppsbind vm/port/template/natives.pico")
    add_executable(pps_template ${PPS_TPL}/main.c ${PPS_TPL_GEN}/natives_bind.c)
    target_include_directories(pps_template PRIVATE ${PPS_TPL} ${PPS_TPL_GEN})
    target_link_libraries(pps_template PRIVATE ppsvm)
    add_test(NAME port.template
             COMMAND sh -c "mkdir -p '${PPS_TPL_GEN}' && \
                 '${PPS_CARGO_DIR}/debug/ppsc' '${CMAKE_CURRENT_SOURCE_DIR}/e2e/std.pico' '${PROJECT_SOURCE_DIR}/std/std.pico' -o '${PPS_TPL_GEN}/std.ppb' && \
                 '$<TARGET_FILE:pps_template>' '${PPS_TPL_GEN}/std.ppb' | tr '\\n' ' ' | grep -qx -- '-5 4000000000 hello 0 7 10 4294967295 -2147483648 2147483647 ab-1 true ' && \
                 '${PPS_CARGO_DIR}/debug/ppsc' '${CMAKE_CURRENT_SOURCE_DIR}/e2e/trap_backtrace.pico' '${CMAKE_CURRENT_SOURCE_DIR}/e2e/inc/backtrace_lib.pico' '${PROJECT_SOURCE_DIR}/std/std.pico' -o '${PPS_TPL_GEN}/bt.ppb' && \
                 ! '$<TARGET_FILE:pps_template>' '${PPS_TPL_GEN}/bt.ppb' > '${PPS_TPL_GEN}/bt.txt' && \
                 grep -q '^trap: BOUNDS at pc=' '${PPS_TPL_GEN}/bt.txt' && test $(grep -c '^  called from pc=' '${PPS_TPL_GEN}/bt.txt') -eq 3")

    # デバッグ情報（spec/debug.md、DESIGN.md §8 P9）：ppsc -g・ppsdis --pc/--ppd・pps_run --ppd
    add_test(NAME debug.cli
             COMMAND sh ${CMAKE_CURRENT_SOURCE_DIR}/debug/cli.sh ${PPS_CARGO_DIR}/debug/ppsc ${PPS_CARGO_DIR}/debug/ppsdis
                     $<TARGET_FILE:pps_run> ${CMAKE_BINARY_DIR}/debug ${CMAKE_CURRENT_SOURCE_DIR}/e2e)

    # 数学のライブラリ（std/math.pico）：C の libm と誤差を比べる（tests/math/math_cmp.c）。
    # math.libm は pico で書いた std/math_f32.pico、math.libm_native は C の libm を呼ぶ std/math_libm.pico
    if(PPS_ENABLE_F32)
        add_executable(math_cmp math/math_cmp.c ${PROJECT_SOURCE_DIR}/vm/port/math/pps_math_libm.c)
        target_include_directories(math_cmp PRIVATE ${PROJECT_SOURCE_DIR}/vm/port/math)
        target_compile_definitions(math_cmp PRIVATE _POSIX_C_SOURCE=199309L)
        target_link_libraries(math_cmp PRIVATE ppsvm m)
        add_dependencies(math_cmp ppstools)
        foreach(impl f32 libm)
            if(impl STREQUAL "f32")
                set(name math.libm)
            else()
                set(name math.libm_native)
            endif()
            add_test(NAME ${name}
                     COMMAND sh -c "mkdir -p '${CMAKE_BINARY_DIR}/math' && \
                         '${PPS_CARGO_DIR}/debug/ppsc' '${CMAKE_CURRENT_SOURCE_DIR}/math/math_test.pico' '${PROJECT_SOURCE_DIR}/std/math.pico' \
                         '${PROJECT_SOURCE_DIR}/std/math_${impl}.pico' -o '${CMAKE_BINARY_DIR}/math/math_test_${impl}.ppb' && \
                         '$<TARGET_FILE:math_cmp>' '${CMAKE_BINARY_DIR}/math/math_test_${impl}.ppb'")
        endforeach()
        # vm/port/math/pps_math_libm.c は std/math_libm.pico から ppsbind で作ったもの（作り直しを忘れていないか）
        add_test(NAME math.libm_bind_up_to_date
                 COMMAND sh -c "mkdir -p '${CMAKE_BINARY_DIR}/math' && '${PPSBIND}' '${PROJECT_SOURCE_DIR}/std/math_libm.pico' -o '${CMAKE_BINARY_DIR}/math/pps_math_libm.c' \
                     --header '${CMAKE_BINARY_DIR}/math/pps_math_libm.h' --table pps_math_libm_natives && \
                     cmp '${CMAKE_BINARY_DIR}/math/pps_math_libm.c' '${PROJECT_SOURCE_DIR}/vm/port/math/pps_math_libm.c' && \
                     cmp '${CMAKE_BINARY_DIR}/math/pps_math_libm.h' '${PROJECT_SOURCE_DIR}/vm/port/math/pps_math_libm.h'")
    endif()

    # まとめたコマンド pps（DESIGN.md §5.1、P10）
    add_test(NAME tools.pps_cli
             COMMAND sh ${CMAKE_CURRENT_SOURCE_DIR}/tools/pps_cli.sh ${PPS_CARGO_DIR}/debug/pps ${PPS_CARGO_DIR}/debug/ppsc
                     $<TARGET_FILE:pps_run> ${CMAKE_BINARY_DIR}/pps_cli ${PROJECT_SOURCE_DIR})
endif()

# NuttX ポート（vm/port/nuttx、DESIGN.md §8 P4）のホスト側のコードを PC でビルドし、埋め込んだ e2e テストを
# 走らせる（nuttx/config.h は tests/nuttx の代わりを使う）。実機・NuttX の sim でのビルドは vm/port/nuttx/build.sh
find_package(Threads REQUIRED) # pps multi（DESIGN.md §10.15）
add_executable(pps_nuttx_host
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_main.c
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_natives.c
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_tests.c
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_recv.c)
target_include_directories(pps_nuttx_host PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/nuttx ${PROJECT_SOURCE_DIR}/vm/port/nuttx)
target_link_libraries(pps_nuttx_host PRIVATE ppsvm Threads::Threads)
set_target_properties(pps_nuttx_host PROPERTIES C_EXTENSIONS ON) # clock_gettime / open
add_test(NAME nuttx.host_selftest COMMAND pps_nuttx_host selftest)
# 署名の検証（Kconfig の PPS_SIGN）を入れた形。公開鍵はテスト用の固定の鍵（秘密鍵の seed は 01 を 32 個。tests/tools/sign_nuttx.sh）。
# _req は署名のない .ppb を拒む（PPS_SIGN_REQUIRED）
set(PPS_TEST_SIGN_PUBKEY "8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c")
foreach(variant "" "_req")
    add_executable(pps_nuttx_host_sign${variant}
        ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_main.c
        ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_natives.c
        ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_tests.c
        ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_recv.c
        ${PROJECT_SOURCE_DIR}/vm/port/sign/pps_sign.c
        ${PROJECT_SOURCE_DIR}/vm/port/sign/pps_signed.c)
    target_include_directories(pps_nuttx_host_sign${variant} PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/nuttx ${PROJECT_SOURCE_DIR}/vm/port/nuttx
                               ${PROJECT_SOURCE_DIR}/vm/port/sign)
    target_compile_definitions(pps_nuttx_host_sign${variant} PRIVATE CONFIG_PPS_SIGN=1 "CONFIG_PPS_SIGN_PUBKEY=\"${PPS_TEST_SIGN_PUBKEY}\"")
    if(variant STREQUAL "_req")
        target_compile_definitions(pps_nuttx_host_sign${variant} PRIVATE CONFIG_PPS_SIGN_REQUIRED=1)
    endif()
    target_link_libraries(pps_nuttx_host_sign${variant} PRIVATE ppsvm Threads::Threads)
    set_target_properties(pps_nuttx_host_sign${variant} PROPERTIES C_EXTENSIONS ON)
endforeach()
# ボードの入出力（Kconfig の PPS_HAL）を入れた形：表は pps_natives_hal.c。PC では周辺機器のドライバがないので、
# pps_hal_nuttx.c は周辺機器ごとの設定なし（どれも -1 を返す）でビルドする
add_executable(pps_nuttx_host_hal
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_main.c
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_natives_hal.c
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_hal_nuttx.c
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_tests.c
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_recv.c)
target_include_directories(pps_nuttx_host_hal PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/nuttx ${PROJECT_SOURCE_DIR}/vm/port/nuttx
                           ${PROJECT_SOURCE_DIR}/vm/port/hal)
target_compile_definitions(pps_nuttx_host_hal PRIVATE CONFIG_PPS_HAL=1)
target_link_libraries(pps_nuttx_host_hal PRIVATE ppsvm Threads::Threads)
set_target_properties(pps_nuttx_host_hal PROPERTIES C_EXTENSIONS ON)
add_test(NAME nuttx.host_selftest_hal COMMAND pps_nuttx_host_hal selftest)
# 割り込み・イベント（Kconfig の PPS_EVENT）を入れた形：表は pps_natives_hal_event.c。PC では GPIO のドライバがないので、
# タイマーだけ（on_gpio は -1）。イベントのループがタイマーのハンドラを呼ぶことを tests/tools/event_nuttx.sh で確かめる
add_executable(pps_nuttx_host_event
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_main.c
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_natives_hal_event.c
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_hal_nuttx.c
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_events_nuttx.c
    ${PROJECT_SOURCE_DIR}/vm/port/event/pps_event.c
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_tests.c
    ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_recv.c)
target_include_directories(pps_nuttx_host_event PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/nuttx ${PROJECT_SOURCE_DIR}/vm/port/nuttx
                           ${PROJECT_SOURCE_DIR}/vm/port/hal ${PROJECT_SOURCE_DIR}/vm/port/event)
target_compile_definitions(pps_nuttx_host_event PRIVATE CONFIG_PPS_HAL=1 CONFIG_PPS_EVENT=1)
target_link_libraries(pps_nuttx_host_event PRIVATE ppsvm Threads::Threads)
set_target_properties(pps_nuttx_host_event PROPERTIES C_EXTENSIONS ON)
add_test(NAME nuttx.host_selftest_event COMMAND pps_nuttx_host_event selftest)
if(PPS_ENABLE_F32)
    # 数学のネイティブ（Kconfig の PPS_MATH_LIBM）を入れた形：表は pps_natives_math.c
    add_executable(pps_nuttx_host_libm
        ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_main.c
        ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_natives_math.c
        ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_tests.c
        ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_recv.c)
    target_include_directories(pps_nuttx_host_libm PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/nuttx ${PROJECT_SOURCE_DIR}/vm/port/nuttx)
    target_compile_definitions(pps_nuttx_host_libm PRIVATE CONFIG_PPS_MATH_LIBM=1)
    target_link_libraries(pps_nuttx_host_libm PRIVATE ppsvm m Threads::Threads)
    set_target_properties(pps_nuttx_host_libm PROPERTIES C_EXTENSIONS ON)
    add_test(NAME nuttx.host_selftest_libm COMMAND pps_nuttx_host_libm selftest)
endif()
if(PPS_BUILD_TOOLS)
    # pps upload ⇔ pps recv（DESIGN.md §8 P14）。偽の NSH（tests/tools/fake_nsh.sh）が pps_nuttx_host を動かす
    add_test(NAME tools.pps_upload
             COMMAND sh ${CMAKE_CURRENT_SOURCE_DIR}/tools/pps_upload.sh ${PPS_CARGO_DIR}/debug/pps
                     $<TARGET_FILE:pps_nuttx_host> ${CMAKE_BINARY_DIR}/pps_upload ${PROJECT_SOURCE_DIR})
    # pps_run の Ctrl-C（SIGINT）：止まらないスクリプトを止めて、位置を表示して終了コード 130（DESIGN.md §10.10）
    add_test(NAME tools.pps_run_sigint
             COMMAND sh ${CMAKE_CURRENT_SOURCE_DIR}/tools/pps_run_sigint.sh ${PPS_CARGO_DIR}/debug/pps
                     $<TARGET_FILE:pps_run> ${CMAKE_BINARY_DIR}/pps_run_sigint ${PROJECT_SOURCE_DIR})
    # pps multi：本ごとのスレッドで同時に動かす（DESIGN.md §10.15）
    add_test(NAME tools.multi_nuttx
             COMMAND sh ${CMAKE_CURRENT_SOURCE_DIR}/tools/multi_nuttx.sh ${PPS_CARGO_DIR}/debug/pps
                     $<TARGET_FILE:pps_nuttx_host> $<TARGET_FILE:pps_nuttx_host_event> ${CMAKE_BINARY_DIR}/multi_nuttx
                     ${PROJECT_SOURCE_DIR})
    # NuttX のポートの署名の検証：署名つき・改ざん・署名なし（REQUIRED の有無）
    add_test(NAME tools.sign_nuttx
             COMMAND sh ${CMAKE_CURRENT_SOURCE_DIR}/tools/sign_nuttx.sh ${PPS_CARGO_DIR}/debug/pps
                     $<TARGET_FILE:pps_nuttx_host_sign> $<TARGET_FILE:pps_nuttx_host_sign_req> ${CMAKE_BINARY_DIR}/sign_nuttx
                     ${PROJECT_SOURCE_DIR})
    # 署名つきの入れ物：pps keygen・pps sign と pps_run --pubkey（DESIGN.md §10.12）
    add_test(NAME tools.sign
             COMMAND sh ${CMAKE_CURRENT_SOURCE_DIR}/tools/sign.sh ${PPS_CARGO_DIR}/debug/pps
                     $<TARGET_FILE:pps_run> ${CMAKE_BINARY_DIR}/sign_tools ${PROJECT_SOURCE_DIR})
    # イベントのループの Ctrl-C：main が戻った後にタイマーを待つスクリプトを止める（DESIGN.md §10.11）
    add_test(NAME tools.event_sigint
             COMMAND sh ${CMAKE_CURRENT_SOURCE_DIR}/tools/event_sigint.sh ${PPS_CARGO_DIR}/debug/pps
                     $<TARGET_FILE:pps_run> ${CMAKE_BINARY_DIR}/event_sigint ${PROJECT_SOURCE_DIR})
endif()

if(PPS_BUILD_TOOLS)
    # 生成して置いてあるファイル（pps_tests.c・pps_natives.[ch]）が、もとの .pico と合っていること
    file(GLOB PPS_E2E_ALL CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/e2e/*.pico)
    add_test(NAME nuttx.tests_up_to_date
             COMMAND ${PPSCTEST} embed --check -o ${PROJECT_SOURCE_DIR}/vm/port/nuttx/pps_tests.c ${PPS_E2E_ALL})
    set(PPS_NX ${PROJECT_SOURCE_DIR}/vm/port/nuttx)
    set(PPS_NX_GEN ${CMAKE_BINARY_DIR}/nuttx-gen)
    set(PPS_STD ${PROJECT_SOURCE_DIR}/std)
    set(PPS_HAL_DECLS "'${PPS_STD}/gpio.pico' '${PPS_STD}/i2c.pico' '${PPS_STD}/spi.pico' '${PPS_STD}/uart.pico' '${PPS_STD}/adc.pico' '${PPS_STD}/pwm.pico'")
    add_test(NAME nuttx.natives_up_to_date
             COMMAND sh -c "mkdir -p '${PPS_NX_GEN}' && \
                 '${PPSBIND}' '${PPS_NX}/natives.pico' -o '${PPS_NX_GEN}/pps_natives.c' --header '${PPS_NX_GEN}/pps_natives.h' --table pps_nuttx_natives && \
                 cmp '${PPS_NX_GEN}/pps_natives.c' '${PPS_NX}/pps_natives.c' && cmp '${PPS_NX_GEN}/pps_natives.h' '${PPS_NX}/pps_natives.h' && \
                 '${PPSBIND}' '${PPS_NX}/natives.pico' '${PROJECT_SOURCE_DIR}/std/math_libm.pico' -o '${PPS_NX_GEN}/pps_natives_math.c' \
                     --header '${PPS_NX_GEN}/pps_natives_math.h' --table pps_nuttx_natives && \
                 cmp '${PPS_NX_GEN}/pps_natives_math.c' '${PPS_NX}/pps_natives_math.c' && cmp '${PPS_NX_GEN}/pps_natives_math.h' '${PPS_NX}/pps_natives_math.h' && \
                 '${PPSBIND}' '${PPS_NX}/natives.pico' ${PPS_HAL_DECLS} -o '${PPS_NX_GEN}/pps_natives_hal.c' \
                     --header '${PPS_NX_GEN}/pps_natives_hal.h' --table pps_nuttx_natives && \
                 cmp '${PPS_NX_GEN}/pps_natives_hal.c' '${PPS_NX}/pps_natives_hal.c' && cmp '${PPS_NX_GEN}/pps_natives_hal.h' '${PPS_NX}/pps_natives_hal.h' && \
                 '${PPSBIND}' '${PPS_NX}/natives.pico' '${PROJECT_SOURCE_DIR}/std/math_libm.pico' ${PPS_HAL_DECLS} -o '${PPS_NX_GEN}/pps_natives_hal_math.c' \
                     --header '${PPS_NX_GEN}/pps_natives_hal_math.h' --table pps_nuttx_natives && \
                 cmp '${PPS_NX_GEN}/pps_natives_hal_math.c' '${PPS_NX}/pps_natives_hal_math.c' && cmp '${PPS_NX_GEN}/pps_natives_hal_math.h' '${PPS_NX}/pps_natives_hal_math.h'")
    add_test(NAME nuttx.natives_event_up_to_date
             COMMAND sh -c "mkdir -p '${PPS_NX_GEN}' && \
                 '${PPSBIND}' '${PPS_NX}/natives.pico' ${PPS_HAL_DECLS} '${PPS_STD}/event.pico' -o '${PPS_NX_GEN}/pps_natives_hal_event.c' \
                     --header '${PPS_NX_GEN}/pps_natives_hal_event.h' --table pps_nuttx_natives && \
                 cmp '${PPS_NX_GEN}/pps_natives_hal_event.c' '${PPS_NX}/pps_natives_hal_event.c' && cmp '${PPS_NX_GEN}/pps_natives_hal_event.h' '${PPS_NX}/pps_natives_hal_event.h' && \
                 '${PPSBIND}' '${PPS_NX}/natives.pico' '${PPS_STD}/math_libm.pico' ${PPS_HAL_DECLS} '${PPS_STD}/event.pico' -o '${PPS_NX_GEN}/pps_natives_hal_event_math.c' \
                     --header '${PPS_NX_GEN}/pps_natives_hal_event_math.h' --table pps_nuttx_natives && \
                 cmp '${PPS_NX_GEN}/pps_natives_hal_event_math.c' '${PPS_NX}/pps_natives_hal_event_math.c' && cmp '${PPS_NX_GEN}/pps_natives_hal_event_math.h' '${PPS_NX}/pps_natives_hal_event_math.h'")
    add_test(NAME nuttx.host_event
             COMMAND sh ${CMAKE_CURRENT_SOURCE_DIR}/tools/event_nuttx.sh ${PPS_CARGO_DIR}/debug/pps
                     $<TARGET_FILE:pps_nuttx_host_event> ${CMAKE_BINARY_DIR}/event_nuttx ${PROJECT_SOURCE_DIR})
    # 実機でボードの入出力を確かめるスクリプト（vm/port/nuttx/README.md）がコンパイルできること
    add_test(NAME hal.hw_script_compiles
             COMMAND ${PPS_CARGO_DIR}/debug/pps build ${CMAKE_CURRENT_SOURCE_DIR}/hw/hal_rp2350.pico -o ${CMAKE_BINARY_DIR}/hal_rp2350.ppb)
    # 割り込み・イベントのグルー vm/port/event/pps_event_bind.c が、std/event.pico と合っていること
    add_test(NAME event.bind_up_to_date
             COMMAND sh -c "mkdir -p '${CMAKE_BINARY_DIR}/event' && '${PPSBIND}' '${PPS_STD}/event.pico' -o '${CMAKE_BINARY_DIR}/event/pps_event_bind.c' \
                     --header '${CMAKE_BINARY_DIR}/event/pps_event_bind.h' --table pps_event_natives && \
                 cmp '${CMAKE_BINARY_DIR}/event/pps_event_bind.c' '${PROJECT_SOURCE_DIR}/vm/port/event/pps_event_bind.c' && \
                 cmp '${CMAKE_BINARY_DIR}/event/pps_event_bind.h' '${PROJECT_SOURCE_DIR}/vm/port/event/pps_event_bind.h'")
    # ボードの入出力の共通のグルー vm/port/hal/pps_hal_bind.c（posix の pps_run が使う）が、std/ の宣言と合っていること
    add_test(NAME hal.bind_up_to_date
             COMMAND sh -c "mkdir -p '${CMAKE_BINARY_DIR}/hal' && '${PPSBIND}' ${PPS_HAL_DECLS} -o '${CMAKE_BINARY_DIR}/hal/pps_hal_bind.c' \
                     --header '${CMAKE_BINARY_DIR}/hal/pps_hal_bind.h' --table pps_hal_natives && \
                 cmp '${CMAKE_BINARY_DIR}/hal/pps_hal_bind.c' '${PROJECT_SOURCE_DIR}/vm/port/hal/pps_hal_bind.c' && \
                 cmp '${CMAKE_BINARY_DIR}/hal/pps_hal_bind.h' '${PROJECT_SOURCE_DIR}/vm/port/hal/pps_hal_bind.h'")
    # Lua との比較（bench/）に埋め込んだ処理（bench_data.c）が、bench/workloads/ と合っていること
    file(GLOB PPS_BENCH_ALL CONFIGURE_DEPENDS ${PROJECT_SOURCE_DIR}/bench/workloads/*.pico)
    add_test(NAME bench.data_up_to_date
             COMMAND ${PPSCTEST} bench-embed --check -o ${PROJECT_SOURCE_DIR}/bench/bench_data.c ${PPS_BENCH_ALL})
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

# 署名の検証（vm/port/sign）。VM は使わない
add_executable(fuzz_signed_replay fuzz/fuzz_signed.c fuzz/replay.c ${PROJECT_SOURCE_DIR}/vm/port/sign/pps_sign.c
               ${PROJECT_SOURCE_DIR}/vm/port/sign/pps_signed.c)
target_include_directories(fuzz_signed_replay PRIVATE ${PROJECT_SOURCE_DIR}/vm/port/sign)
set_target_properties(fuzz_signed_replay PROPERTIES C_EXTENSIONS ON)
add_test(NAME fuzz.replay_signed COMMAND fuzz_signed_replay ${CMAKE_CURRENT_SOURCE_DIR}/fuzz/corpus_signed)

# libFuzzer 本体（clang のみ）：cmake -DPPS_FUZZ=ON -DCMAKE_C_COMPILER=clang
if(PPS_FUZZ)
    if(NOT CMAKE_C_COMPILER_ID MATCHES "Clang")
        message(FATAL_ERROR "PPS_FUZZ には clang が必要です")
    endif()
    pps_fuzz_target(fuzz_load fuzz/fuzz_load.c)
    target_compile_options(fuzz_load PRIVATE -fsanitize=fuzzer,address,undefined -fno-sanitize-recover=all)
    target_link_options(fuzz_load PRIVATE -fsanitize=fuzzer,address,undefined)
    add_executable(fuzz_signed fuzz/fuzz_signed.c ${PROJECT_SOURCE_DIR}/vm/port/sign/pps_sign.c ${PROJECT_SOURCE_DIR}/vm/port/sign/pps_signed.c)
    target_include_directories(fuzz_signed PRIVATE ${PROJECT_SOURCE_DIR}/vm/port/sign)
    target_compile_options(fuzz_signed PRIVATE -fsanitize=fuzzer,address,undefined -fno-sanitize-recover=all)
    target_link_options(fuzz_signed PRIVATE -fsanitize=fuzzer,address,undefined)
endif()
endif()
