/* 埋め込んだ e2e テスト（pps_tests.c は ppsctest embed が tests/e2e/ から生成する） */
#ifndef PPS_TESTS_H
#define PPS_TESTS_H

#include <stddef.h>
#include <stdint.h>

struct pps_test {
    const char    *name;
    const uint8_t *module;    /* Flash 上のモジュール（4 バイト境界） */
    uint32_t       size;
    const char    *entry;     /* 呼ぶエクスポート */
    const char    *expect;    /* 期待する出力（ネイティブの print_* の出力をつなげたもの） */
    const char    *input;     /* read_byte が返す入力（テストの // stdin:）。NULL なら入力なし */
    const char    *trap;      /* 期待するトラップ名（"BOUNDS" など）。NULL なら正常終了 */
    uint8_t        needs_f32; /* f32 命令を使う（PPS_ENABLE_F32 でなければ飛ばす） */
    uint8_t        no_f32;    /* PPS_ENABLE_F32 のときは飛ばす */
    uint8_t        needs_libm; /* 数学のネイティブ（std/math_libm.pico）を使う（CONFIG_PPS_MATH_LIBM でなければ飛ばす） */
};

extern const struct pps_test pps_tests[];
extern const unsigned pps_n_tests;

#endif
