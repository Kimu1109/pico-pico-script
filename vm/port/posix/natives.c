/*
 * natives.c — 標準のネイティブ関数 write_str / millis / delay_ms / micros（DESIGN.md §4.8、std/std.pico）、入力の read_byte
 *              （std/io.pico。標準入力を待たずに読む）、f32 の write_f32・fmt_f32
 *              （std/std_f32.pico）と、テスト用の print_i32 / print_u32 / print_str（VM テストの tests/vm の .ppsa が
 *              使う。1 行ずつ出す）・check / test_add（戻り値のあるネイティブ呼び出しのテスト用）
 *
 * ポート側なので stdio を使ってよい（VM 本体では禁止）。
 *
 * PPS_RUN_BIND を定義したビルドでは、テスト用に C（ppsbind）・C++（pps_bind.hpp）・Rust（pps-native）で
 * バインドした表（tests/bind/）も結合する。各表が name_hash 順に並んでいることを確かめてから
 * 1つの表にまとめて並べ替え、natives_sorted = 1 で使う（DESIGN.md §6.1）。
 * ボードの入出力（std/gpio.pico など、vm/port/hal/）は、試験用の偽の機器（hal_fake.c）につないで結合する（PPS_RUN_HAL）。
 * f32 のビルド（PPS_RUN_MATH_LIBM）では、C の libm を呼ぶ数学のネイティブ（std/math_libm.pico、vm/port/math/）も結合する。
 */
#define _POSIX_C_SOURCE 200112L /* clock_gettime・nanosleep・poll */

#include <errno.h>
#include <inttypes.h>
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "natives.h"
#include "pps_bind.h"
#ifdef PPS_RUN_HAL
#include "pps_hal_bind.h"
#endif
#ifdef PPS_RUN_EVENT
#include "pps_event_bind.h"
#endif
#ifdef PPS_RUN_MATH_LIBM
#include "pps_math_libm.h"
#endif

static pps_status n_print_i32(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    /* 2 の補数の u32 → i32 を、実装定義の変換に頼らず行う */
    if (args[0] & 0x80000000u) {
        printf("-%" PRIu32 "\n", (uint32_t)(~args[0] + 1u));
    } else {
        printf("%" PRIu32 "\n", args[0]);
    }
    return PPS_OK;
}

static pps_status n_print_u32(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    printf("%" PRIu32 "\n", args[0]);
    return PPS_OK;
}

static pps_status n_print_str(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    uint32_t len = args[1];
    const char *s = pps_arg_str(vm, args[0], len); /* NUL 終端はない（DESIGN.md §4.8） */
    (void)ret;
    if (s == NULL) {
        return PPS_E_MEM;
    }
    fwrite(s, 1, len, stdout);
    fputc('\n', stdout);
    return PPS_OK;
}

static pps_status n_write_str(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    uint32_t len = args[1];
    const char *s = pps_arg_str(vm, args[0], len); /* NUL 終端はない（DESIGN.md §4.8） */
    (void)ret;
    if (s == NULL) {
        return PPS_E_MEM;
    }
    fwrite(s, 1, len, stdout);
    return PPS_OK;
}

#ifdef PPS_ENABLE_F32
/* 書式は %g（有効数字 6 桁）。NaN・無限大は nan・inf・-inf */
static pps_status n_write_f32(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    float f;
    (void)vm;
    (void)ret;
    memcpy(&f, &args[0], sizeof f);
    if (f != f) {
        fputs("nan", stdout);
    } else {
        printf("%g", (double)f);
    }
    return PPS_OK;
}

/* fmt_f32(buf: &mut [u8], p: i32, v: f32) -> i32（std/std_f32.pico、DESIGN.md §4.10）：write_f32 と同じ書式で
 * buf の位置 p から書き、書いた後の位置を返す。入りきらない分は捨てる */
static pps_status n_fmt_f32(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    uint32_t len = args[1], p = args[2], n, k;
    uint8_t *buf;
    char tmp[32];
    float f;
    int w;
    memcpy(&f, &args[3], sizeof f);
    if (p >= len) { /* 負の位置（大きな u32）も含めて、何も書かない */
        *ret = p;
        return PPS_OK;
    }
    buf = pps_mem_rw(vm, args[0], len);
    if (buf == NULL) {
        return PPS_E_MEM;
    }
    if (f != f) {
        w = snprintf(tmp, sizeof tmp, "nan");
    } else {
        w = snprintf(tmp, sizeof tmp, "%g", (double)f);
    }
    n = w < 0 ? 0u : (uint32_t)w;
    if (n > len - p) {
        n = len - p;
    }
    for (k = 0; k < n; k++) {
        buf[p + k] = (uint8_t)tmp[k];
    }
    *ret = p + n;
    return PPS_OK;
}
#endif

/* 単調時計のマイクロ秒（u64） */
static uint64_t now_us(void)
{
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) {
        return 0u;
    }
    return (uint64_t)ts.tv_sec * 1000000u + (uint64_t)ts.tv_nsec / 1000u;
}

static uint64_t start_us; /* pps_posix_natives の呼び出し時（起動時）の now_us */

static pps_status n_millis(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)args;
    *ret = (uint32_t)((now_us() - start_us) / 1000u); /* u32 でラップする */
    return PPS_OK;
}

static pps_status n_micros(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)args;
    *ret = (uint32_t)(now_us() - start_us);
    return PPS_OK;
}

static pps_status n_delay_ms(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    struct timespec req, rem;
    (void)ret;
    req.tv_sec = (time_t)(args[0] / 1000u);
    req.tv_nsec = (long)(args[0] % 1000u) * 1000000L;
    while (nanosleep(&req, &rem) != 0 && errno == EINTR && !pps_stop_requested(vm)) {
        req = rem; /* 止める要求（SIGINT など）が出ていたら待つのをやめる（DESIGN.md §10.10） */
    }
    return PPS_OK;
}

/* 標準入力から 1 バイト。届いていなければ（終わりに達していても）待たずに -1 */
static pps_status n_read_byte(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    struct pollfd p;
    unsigned char c;
    (void)vm;
    (void)args;
    *ret = (uint32_t)-1;
    p.fd = 0;
    p.events = POLLIN;
    p.revents = 0;
    if (poll(&p, 1, 0) == 1 && (p.revents & (POLLIN | POLLHUP)) != 0 && read(0, &c, 1) == 1) {
        *ret = c;
    }
    return PPS_OK;
}

static pps_status n_check(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    if (args[0] == 0u) {
        fflush(stdout);
        fprintf(stderr, "check failed\n");
        return PPS_E_TRAP;
    }
    return PPS_OK;
}

/* 止める要求のテスト用：呼んだあとの最初の後ろへの分岐か CALL で PPS_E_STOPPED になる */
static pps_status n_test_request_stop(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)args;
    (void)ret;
    pps_request_stop(vm);
    return PPS_OK;
}

static pps_status n_test_add(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = args[0] + args[1];
    return PPS_OK;
}

/* 手書きの表。name_hash と sig は起動時に計算する（types[0] は戻り値、残りは引数の型コード）。 */
static const struct {
    const char *name;
    uint8_t n_args, n_ret, n_types; /* n_types：types の個数（str は 2 セルで型コードは 1 つ） */
    uint8_t types[4];
    pps_native_fn fn;
} base[] = {
    { "write_str", 2, 0, 2, { PPS_T_VOID, PPS_T_SLICE + PPS_T_U8 }, n_write_str },
#ifdef PPS_ENABLE_F32
    { "write_f32", 1, 0, 2, { PPS_T_VOID, PPS_T_F32 },           n_write_f32 },
    { "fmt_f32",   4, 1, 4, { PPS_T_I32, PPS_T_SLICE_MUT + PPS_T_U8, PPS_T_I32, PPS_T_F32 }, n_fmt_f32 },
#endif
    { "print_i32", 1, 0, 2, { PPS_T_VOID, PPS_T_I32 },           n_print_i32 },
    { "print_u32", 1, 0, 2, { PPS_T_VOID, PPS_T_U32 },           n_print_u32 },
    { "print_str", 2, 0, 2, { PPS_T_VOID, PPS_T_SLICE + PPS_T_U8 }, n_print_str },
    { "millis",    0, 1, 1, { PPS_T_U32 },                       n_millis    },
    { "micros",    0, 1, 1, { PPS_T_U32 },                       n_micros    },
    { "delay_ms",  1, 0, 2, { PPS_T_VOID, PPS_T_U32 },           n_delay_ms  },
    { "read_byte", 0, 1, 1, { PPS_T_I32 },                       n_read_byte },
    { "check",     1, 0, 2, { PPS_T_VOID, PPS_T_BOOL },          n_check     },
    { "test_add",  2, 1, 3, { PPS_T_I32, PPS_T_I32, PPS_T_I32 }, n_test_add  },
    { "test_request_stop", 0, 0, 1, { PPS_T_VOID },              n_test_request_stop },
};

#define N_BASE (sizeof(base) / sizeof(base[0]))

#ifdef PPS_RUN_BIND
extern const pps_native_def pps_test_c_natives[];
extern const uint16_t pps_test_c_natives_count;
extern const pps_native_def *const pps_test_cxx_natives; /* C++ の表は pps::sorted の戻り値（.data()） */
extern const uint16_t pps_test_cxx_natives_count;
extern const pps_native_def pps_test_rust_natives[];
extern const uint16_t pps_test_rust_natives_count;
#define MAX_NATIVES 200
#else
#define MAX_NATIVES (N_BASE + 64)
#endif

static pps_native_def merged[MAX_NATIVES];
static uint16_t n_merged;

#if defined(PPS_RUN_BIND) || defined(PPS_RUN_MATH_LIBM) || defined(PPS_RUN_HAL)
static int add_table(const char *what, const pps_native_def *t, uint16_t n)
{
    uint16_t i;
    for (i = 0; i < n; i++) {
        if (i > 0 && t[i - 1].name_hash >= t[i].name_hash) {
            fprintf(stderr, "%s: native table is not sorted by name_hash\n", what);
            return 0;
        }
        if (n_merged >= MAX_NATIVES) {
            fprintf(stderr, "too many natives\n");
            return 0;
        }
        merged[n_merged++] = t[i];
    }
    return 1;
}
#endif

const pps_native_def *pps_posix_natives(uint16_t *n)
{
    size_t i, j;
    n_merged = 0;
    start_us = now_us();
    for (i = 0; i < N_BASE; i++) {
        pps_native_def d;
        d.name = base[i].name;
        d.name_hash = pps_fnv1a(base[i].name);
        d.n_args = base[i].n_args;
        d.n_ret = base[i].n_ret;
        d.sig = pps_sig(base[i].types, base[i].n_types);
        d.fn = base[i].fn;
        merged[n_merged++] = d;
    }
#ifdef PPS_RUN_HAL
    if (!add_table("hal (std/gpio.pico ...)", pps_hal_natives, pps_hal_natives_count)) {
        return NULL;
    }
#endif
#ifdef PPS_RUN_EVENT
    if (!add_table("event (std/event.pico)", pps_event_natives, pps_event_natives_count)) {
        return NULL;
    }
#endif
#ifdef PPS_RUN_MATH_LIBM
    if (!add_table("math (std/math_libm.pico)", pps_math_libm_natives, pps_math_libm_natives_count)) {
        return NULL;
    }
#endif
#ifdef PPS_RUN_BIND
    if (!add_table("C (ppsbind)", pps_test_c_natives, pps_test_c_natives_count) ||
        !add_table("C++ (pps_bind.hpp)", pps_test_cxx_natives, pps_test_cxx_natives_count) ||
        !add_table("Rust (pps-native)", pps_test_rust_natives, pps_test_rust_natives_count)) {
        return NULL;
    }
#endif
    /* 挿入ソート（name_hash の昇順）。重複は pps_vm_init が拒否する */
    for (i = 1; i < n_merged; i++) {
        pps_native_def d = merged[i];
        for (j = i; j > 0 && merged[j - 1].name_hash > d.name_hash; j--) {
            merged[j] = merged[j - 1];
        }
        merged[j] = d;
    }
    *n = n_merged;
    return merged;
}
