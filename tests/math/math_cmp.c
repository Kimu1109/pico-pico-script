/*
 * math_cmp.c — 数学のライブラリ（std/math.pico と、std/math_f32.pico か std/math_libm.pico）の関数を C の libm と比べる
 *              （ctest の math.libm と math.libm_native）
 *
 *   math_cmp <math_test.ppb> [--report] [--bench]
 *
 * tests/math/math_test.pico をコンパイルしたモジュールをロードし、エクスポートした t_* を pps_call で呼ぶ。
 * セルは f32 のビット列そのままなので、結果を誤差なしに受け取れる。std/math_libm.pico と一緒にコンパイルしたモジュールは、
 * ネイティブの表 pps_math_libm_natives（vm/port/math/、ポートの libm を呼ぶ）で動かす（ポートの libm の精度を確かめる）。
 *
 * - f32 の関数：入力を、決まった特別な値（±0・±無限大・NaN・境目）、範囲の中の一様な値、範囲の中のランダムなビット列で作り、
 *   double の libm（sin など）の値との差を ulp（正しい値を f32 に丸めた位置の 1 ビット）で数える。
 *   丸め・fmod・ldexp は誤差 0（-0.0 の符号も）、ほかは関数ごとの上限（下の表の max_ulp）を超えたら失敗。
 *   NaN・無限大・0 の符号などの特別な場合は、C の float 版（sinf など）と同じ分類であることを確かめる。
 * - 整数の関数：C で書いた同じ計算と比べる。乱数は xorshift32 の列と範囲を確かめる。
 * - --report：関数ごとの最大誤差（とその入力）を表にする。--bench：1 回の呼び出しの時間（VM と C の float 版）。
 */
#include <float.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "pps_math_libm.h"
#include "pps_vm.h"

#define STACK_CELLS 256u
#define MAX_FRAMES  32u
#define RAM_SIZE    4096u
#define VERIFY_BUF  8192u
#define MODULE_MAX  65536u

static uint32_t g_stack[STACK_CELLS];
static uint8_t  g_frames[MAX_FRAMES * PPS_FRAME_SIZE];
static uint32_t g_ram[RAM_SIZE / 4u];
static uint8_t  g_verify[VERIFY_BUF];
static pps_native_fn g_slots[32];
static uint32_t g_module[MODULE_MAX / 4u];
static pps_vm   g_vm;
static int      failures;

static uint32_t f2u(float f) { uint32_t u; memcpy(&u, &f, 4); return u; }
static float    u2f(uint32_t u) { float f; memcpy(&f, &u, 4); return f; }

static uint16_t find(const char *name)
{
    int32_t f = pps_find_export(&g_vm, name);
    if (f < 0) {
        fprintf(stderr, "export not found: %s\n", name);
        exit(1);
    }
    return (uint16_t)f;
}

static uint32_t call(uint16_t f, const uint32_t *args, uint8_t n)
{
    uint32_t r = 0;
    pps_status st = pps_call(&g_vm, f, args, n, &r, 1);
    if (st != PPS_OK) {
        fprintf(stderr, "trap %d at pc=%u\n", (int)st, (unsigned)pps_trap_pc(&g_vm));
        exit(1);
    }
    return r;
}

/* xorshift64（入力を作る。テストごとに同じ列） */
static uint64_t g_seed = 88172645463325252ull;
static uint32_t rnd(void)
{
    g_seed ^= g_seed << 13;
    g_seed ^= g_seed >> 7;
    g_seed ^= g_seed << 17;
    return (uint32_t)(g_seed >> 16);
}

/* double → float（範囲の外を float にキャストするのは C では未定義なので、先に無限大か FLT_MAX にする） */
static float to_f32(double d)
{
    if (fabs(d) > (double)FLT_MAX) {
        double mid = ldexp(2.0 - ldexp(1.0, -24), 127); /* FLT_MAX と 2^128 の中点 */
        float r = fabs(d) >= mid ? INFINITY : FLT_MAX;
        return d < 0.0 ? -r : r;
    }
    return (float)d;
}

/* 正しい値 ref（double）に対する f32 の結果 got の誤差（ulp）。特別な値は分類が合わなければ 1e9 */
static double ulp_err(float got, double ref)
{
    float rf = to_f32(ref);
    double ulp;
    int e;
    if (isnan(ref) || isnan(got)) {
        return (isnan(ref) && isnan(got)) ? 0.0 : 1e9;
    }
    if (isinf(rf)) {
        if (isinf(got) && signbit(got) == signbit(rf)) {
            return 0.0;
        }
        return (fabsf(got) == FLT_MAX && signbit(got) == signbit(rf)) ? 1.0 : 1e9;
    }
    if (isinf(got)) {
        return (fabsf(rf) == FLT_MAX && signbit(got) == signbit(rf)) ? 1.0 : 1e9;
    }
    if (rf == 0.0f || fabsf(rf) < FLT_MIN) {
        ulp = ldexp(1.0, -149);
    } else {
        frexp(fabs((double)rf), &e);
        ulp = ldexp(1.0, e - 24);
    }
    return fabs((double)got - ref) / ulp;
}

/* 誤差なしの関数（max_ulp が 0）は、正しい値を f32 に丸めたものとビットまで同じか（NaN どうしは同じ）。
   ほかは ulp_err */
static double exact_err(double max_ulp, float got, double ref)
{
    float rf = to_f32(ref);
    if (max_ulp != 0.0) {
        return ulp_err(got, ref);
    }
    if (isnan(got) || isnan(rf)) {
        return (isnan(got) && isnan(rf)) ? 0.0 : 1e9;
    }
    return f2u(got) == f2u(rf) ? 0.0 : 1e9;
}

typedef double (*fn1)(double);
typedef double (*fn2)(double, double);
typedef float (*ff1)(float);
typedef float (*ff2)(float, float);

static double c_round(double x) { return round(x); }

struct test1 {
    const char *name;
    fn1 ref;
    ff1 cf;          /* C の float 版（特別な場合の分類と --bench） */
    float lo, hi;    /* 調べる範囲 */
    double max_ulp;  /* 許す誤差（0 は誤差なし、-0.0 の符号も） */
};

struct test2 {
    const char *name;
    fn2 ref;
    ff2 cf;
    float lo1, hi1, lo2, hi2;
    double max_ulp;
};

static const struct test1 T1[] = {
    { "sqrt",  sqrt,  sqrtf,  0.0f, FLT_MAX, 0.0 },
    { "cbrt",  cbrt,  cbrtf,  -FLT_MAX, FLT_MAX, 1.0 },
    { "floor", floor, floorf, -1e9f, 1e9f, 0.0 },
    { "ceil",  ceil,  ceilf,  -1e9f, 1e9f, 0.0 },
    { "round", c_round, roundf, -1e9f, 1e9f, 0.0 },
    { "trunc", trunc, truncf, -1e9f, 1e9f, 0.0 },
    { "exp",   exp,   expf,   -104.0f, 89.0f, 1.0 },
    { "expm1", expm1, expm1f, -20.0f, 89.0f, 2.0 },
    { "exp2",  exp2,  exp2f,  -150.0f, 128.0f, 1.5 },
    { "log",   log,   logf,   0.0f, FLT_MAX, 1.0 },
    { "log1p", log1p, log1pf, -1.0f, FLT_MAX, 2.0 },
    { "log2",  log2,  log2f,  0.0f, FLT_MAX, 2.0 },
    { "log10", log10, log10f, 0.0f, FLT_MAX, 2.0 },
    { "sin",   sin,   sinf,   -6000.0f, 6000.0f, 2.0 },
    { "cos",   cos,   cosf,   -6000.0f, 6000.0f, 2.0 },
    { "tan",   tan,   tanf,   -6000.0f, 6000.0f, 4.0 },
    /* 大きな x（Payne-Hanek の方法で π/2 の倍数を引く） */
    { "sin",   sin,   sinf,   -FLT_MAX, FLT_MAX, 2.0 },
    { "cos",   cos,   cosf,   -FLT_MAX, FLT_MAX, 2.0 },
    { "tan",   tan,   tanf,   -FLT_MAX, FLT_MAX, 4.0 },
    { "asin",  asin,  asinf,  -1.0f, 1.0f, 2.0 },
    { "acos",  acos,  acosf,  -1.0f, 1.0f, 2.0 },
    { "atan",  atan,  atanf,  -FLT_MAX, FLT_MAX, 1.0 },
    { "sinh",  sinh,  sinhf,  -90.0f, 90.0f, 3.0 },
    { "cosh",  cosh,  coshf,  -90.0f, 90.0f, 3.0 },
    { "tanh",  tanh,  tanhf,  -10.0f, 10.0f, 3.0 },
};

static const struct test2 T2[] = {
    { "fmod",  fmod,  fmodf,  -FLT_MAX, FLT_MAX, -FLT_MAX, FLT_MAX, 0.0 },
    { "atan2", atan2, atan2f, -FLT_MAX, FLT_MAX, -FLT_MAX, FLT_MAX, 2.0 },
    { "pow",   pow,   powf,   0.0f, 1e4f, -40.0f, 40.0f, 3.0 },
    { "hypot", hypot, hypotf, -FLT_MAX, FLT_MAX, -FLT_MAX, FLT_MAX, 2.0 },
};

/* 範囲 [lo, hi] の入力：i < n/2 は一様、残りはランダムなビット列（範囲に入るまで引き直す） */
static float sample(float lo, float hi, int i, int n)
{
    if (i < n / 2) {
        return to_f32((double)lo + ((double)hi - (double)lo) * ((double)rnd() / 4294967296.0));
    }
    for (;;) {
        float f = u2f(rnd());
        if (f >= lo && f <= hi) {
            return f;
        }
    }
}

static const float SPECIAL[] = {
    0.0f, -0.0f, INFINITY, -INFINITY, NAN, 1.0f, -1.0f, 0.5f, -0.5f, 1.5f, -1.5f, 2.0f, -2.0f, 3.0f, 10.0f,
    1e-45f, -1e-45f, 1.17549435e-38f, FLT_MAX, -FLT_MAX, 8388608.0f, 8388607.5f, -8388607.5f, 0.49999997f,
    -0.49999997f, 2.5f, -2.5f, 88.7228394f, 88.7228317f, -103.972084f, -87.3365479f, 1.57079637f, 3.14159274f,
    0.785398185f, 1e-10f, -1e-10f, 1e10f, 100.0f, 0.999999940f, 1.00000012f, -0.999999940f, 16777216.0f,
};
#define N_SPECIAL (sizeof(SPECIAL) / sizeof(SPECIAL[0]))

/* 特別な場合：C の float 版と分類（NaN・±無限大・±0）が同じか */
static int same_class(float a, float b)
{
    if (isnan(a) || isnan(b)) {
        return isnan(a) && isnan(b);
    }
    if (isinf(a) || isinf(b) || a == 0.0f || b == 0.0f) {
        return f2u(a) == f2u(b) || (!isinf(a) && !isinf(b) && a != 0.0f && b != 0.0f);
    }
    return 1;
}

static void check1(const struct test1 *t, int n, int report)
{
    char nm[32];
    uint16_t f;
    double worst = 0.0;
    float worst_x = 0.0f;
    int i;
    snprintf(nm, sizeof(nm), "t_%s", t->name);
    f = find(nm);
    for (i = 0; i < (int)N_SPECIAL + n; i++) {
        float x = i < (int)N_SPECIAL ? SPECIAL[i] : sample(t->lo, t->hi, i - (int)N_SPECIAL, n);
        uint32_t a = f2u(x);
        float got = u2f(call(f, &a, 1));
        double err = exact_err(t->max_ulp, got, t->ref((double)x));
        if (i < (int)N_SPECIAL && !same_class(got, t->cf(x))) {
            fprintf(stderr, "%s(%a): got %a, C gives %a\n", t->name, (double)x, (double)got, (double)t->cf(x));
            failures++;
        }
        if (err > worst) {
            worst = err;
            worst_x = x;
        }
    }
    if (worst > t->max_ulp) {
        fprintf(stderr, "%s: max error %.3g ulp at x=%a (limit %.3g)\n", t->name, worst, (double)worst_x, t->max_ulp);
        failures++;
    }
    if (report) {
        printf("| `%s` | %.2f | %a |\n", t->name, worst, (double)worst_x);
    }
}

static void check2(const struct test2 *t, int n, int report)
{
    char nm[32];
    uint16_t f;
    double worst = 0.0;
    float wx = 0.0f, wy = 0.0f;
    int i, j;
    snprintf(nm, sizeof(nm), "t_%s", t->name);
    f = find(nm);
    for (i = 0; i < (int)(N_SPECIAL * N_SPECIAL) + n; i++) {
        float x, y;
        uint32_t a[2];
        float got;
        double err;
        if (i < (int)(N_SPECIAL * N_SPECIAL)) {
            x = SPECIAL[i / N_SPECIAL];
            y = SPECIAL[i % N_SPECIAL];
        } else {
            j = i - (int)(N_SPECIAL * N_SPECIAL);
            x = sample(t->lo1, t->hi1, j, n);
            y = sample(t->lo2, t->hi2, j, n);
        }
        a[0] = f2u(x);
        a[1] = f2u(y);
        got = u2f(call(f, a, 2));
        err = exact_err(t->max_ulp, got, t->ref((double)x, (double)y));
        if (i < (int)(N_SPECIAL * N_SPECIAL) && !same_class(got, t->cf(x, y))) {
            fprintf(stderr, "%s(%a, %a): got %a, C gives %a\n", t->name, (double)x, (double)y, (double)got,
                    (double)t->cf(x, y));
            failures++;
        }
        if (err > worst) {
            worst = err;
            wx = x;
            wy = y;
        }
    }
    if (worst > t->max_ulp) {
        fprintf(stderr, "%s: max error %.3g ulp at (%a, %a) (limit %.3g)\n", t->name, worst, (double)wx, (double)wy,
                t->max_ulp);
        failures++;
    }
    if (report) {
        printf("| `%s` | %.2f | (%a, %a) |\n", t->name, worst, (double)wx, (double)wy);
    }
}

static void check_ldexp(void)
{
    uint16_t f = find("t_ldexp");
    int i, k;
    for (i = 0; i < (int)N_SPECIAL; i++) {
        for (k = -400; k <= 400; k += 7) {
            uint32_t a[2] = { f2u(SPECIAL[i]), (uint32_t)k };
            float got = u2f(call(f, a, 2));
            float want = ldexpf(SPECIAL[i], k);
            if (!(f2u(got) == f2u(want) || (isnan(got) && isnan(want)))) {
                fprintf(stderr, "ldexp(%a, %d): got %a, want %a\n", (double)SPECIAL[i], k, (double)got, (double)want);
                failures++;
            }
        }
    }
}

static uint32_t c_isqrt(uint32_t x)
{
    uint32_t r = (uint32_t)sqrt((double)x);
    while ((uint64_t)r * r > x) r--;
    while ((uint64_t)(r + 1) * (r + 1) <= x) r++;
    return r;
}

static uint32_t c_gcd(uint32_t a, uint32_t b)
{
    while (b != 0) { uint32_t t = a % b; a = b; b = t; }
    return a;
}

static void check_int(void)
{
    uint16_t fs = find("t_isqrt"), fp = find("t_ipow"), fg = find("t_gcd"), fc = find("t_clamp"), fsg = find("t_sign");
    uint16_t fsr = find("t_srand"), fr = find("t_rand"), frr = find("t_rand_range"), frf = find("t_randf");
    uint32_t a[3];
    uint32_t x;
    int i;
    for (i = 0; i < 20000; i++) {
        x = i < 1000 ? (uint32_t)i : (i < 1100 ? 0xFFFFFFFFu - (uint32_t)(i - 1000) : rnd());
        a[0] = x;
        if (call(fs, a, 1) != c_isqrt(x)) { fprintf(stderr, "isqrt(%u)\n", x); failures++; }
        a[0] = rnd() % 41u - 20u; a[1] = rnd() % 40u;
        {
            uint32_t r = 1, b = a[0], e = a[1];
            while (e--) r *= b;
            if (call(fp, a, 2) != r) { fprintf(stderr, "ipow(%d, %u)\n", (int)a[0], a[1]); failures++; }
        }
        a[0] = rnd() >> (rnd() % 32u); a[1] = rnd() >> (rnd() % 32u);
        if (call(fg, a, 2) != c_gcd(a[0], a[1])) { fprintf(stderr, "gcd(%u, %u)\n", a[0], a[1]); failures++; }
        a[0] = rnd(); a[1] = rnd() % 200u - 100u; a[2] = rnd() % 200u - 100u;
        {
            int32_t v = (int32_t)a[0], lo = (int32_t)a[1], hi = (int32_t)a[2];
            int32_t want = v < lo ? lo : v;
            want = want > hi ? hi : want;
            if ((int32_t)call(fc, a, 3) != want) { fprintf(stderr, "clamp\n"); failures++; }
            a[0] = (uint32_t)v;
            if ((int32_t)call(fsg, a, 1) != (v > 0) - (v < 0)) { fprintf(stderr, "sign\n"); failures++; }
        }
    }
    /* 乱数：xorshift32（13, 17, 5）の列、範囲、0 以上 1 未満 */
    a[0] = 12345u;
    call(fsr, a, 1);
    x = 12345u;
    for (i = 0; i < 1000; i++) {
        x ^= x << 13; x ^= x >> 17; x ^= x << 5;
        if (call(fr, NULL, 0) != x) { fprintf(stderr, "rand sequence\n"); failures++; break; }
    }
    for (i = 0; i < 10000; i++) {
        int32_t r;
        float f;
        a[0] = (uint32_t)-5; a[1] = 7u;
        r = (int32_t)call(frr, a, 2);
        if (r < -5 || r >= 7) { fprintf(stderr, "rand_range %d\n", r); failures++; break; }
        f = u2f(call(frf, NULL, 0));
        if (!(f >= 0.0f && f < 1.0f)) { fprintf(stderr, "randf %a\n", (double)f); failures++; break; }
    }
    a[0] = 0u; /* srand(0) でも 0 の列にならない */
    call(fsr, a, 1);
    if (call(fr, NULL, 0) == 0u) { fprintf(stderr, "srand(0)\n"); failures++; }
}

static double now_ns(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec * 1e9 + (double)ts.tv_nsec;
}

static volatile float g_sink;

static void bench(void)
{
    size_t i;
    int k;
    const int n = 200000;
    printf("| 関数 | VM | C の float 版 |\n| --- | ---: | ---: |\n");
    for (i = 0; i < sizeof(T1) / sizeof(T1[0]); i++) {
        char nm[32];
        uint16_t f;
        double t0, t1, t2;
        float lo = T1[i].lo < -100.0f ? -100.0f : T1[i].lo, hi = T1[i].hi > 100.0f ? 100.0f : T1[i].hi;
        snprintf(nm, sizeof(nm), "t_%s", T1[i].name);
        f = find(nm);
        t0 = now_ns();
        for (k = 0; k < n; k++) {
            uint32_t a = f2u(lo + (hi - lo) * (float)k / (float)n);
            call(f, &a, 1);
        }
        t1 = now_ns();
        for (k = 0; k < n; k++) {
            g_sink = T1[i].cf(lo + (hi - lo) * (float)k / (float)n);
        }
        t2 = now_ns();
        printf("| `%s` | %.0f ns | %.0f ns |\n", T1[i].name, (t1 - t0) / n, (t2 - t1) / n);
    }
    for (i = 0; i < sizeof(T2) / sizeof(T2[0]); i++) {
        char nm[32];
        uint16_t f;
        double t0, t1, t2;
        snprintf(nm, sizeof(nm), "t_%s", T2[i].name);
        f = find(nm);
        t0 = now_ns();
        for (k = 0; k < n; k++) {
            uint32_t a[2] = { f2u(0.5f + 10.0f * (float)k / (float)n), f2u(1.25f + (float)(k % 7)) };
            call(f, a, 2);
        }
        t1 = now_ns();
        for (k = 0; k < n; k++) {
            g_sink = T2[i].cf(0.5f + 10.0f * (float)k / (float)n, 1.25f + (float)(k % 7));
        }
        t2 = now_ns();
        printf("| `%s` | %.0f ns | %.0f ns |\n", T2[i].name, (t1 - t0) / n, (t2 - t1) / n);
    }
}

int main(int argc, char **argv)
{
    pps_config cfg;
    FILE *fp;
    size_t size;
    size_t i;
    int report = 0, do_bench = 0;
    int a;

    if (argc < 2) {
        fprintf(stderr, "usage: %s <math_test.ppb> [--report] [--bench]\n", argv[0]);
        return 2;
    }
    for (a = 2; a < argc; a++) {
        report |= strcmp(argv[a], "--report") == 0;
        do_bench |= strcmp(argv[a], "--bench") == 0;
    }
    fp = fopen(argv[1], "rb");
    if (fp == NULL) {
        perror(argv[1]);
        return 2;
    }
    size = fread(g_module, 1, sizeof(g_module), fp);
    fclose(fp);

    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = g_stack;        cfg.stack_cells = STACK_CELLS;
    cfg.frames = g_frames;      cfg.max_frames = MAX_FRAMES;
    cfg.ram = (uint8_t *)g_ram; cfg.ram_size = RAM_SIZE;
    cfg.verify_buf = g_verify;  cfg.verify_buf_size = VERIFY_BUF;
    cfg.natives = pps_math_libm_natives; cfg.n_natives = pps_math_libm_natives_count;
    cfg.natives_sorted = 1;
    cfg.native_slots = g_slots; cfg.max_slots = 32;
    if (pps_vm_init(&g_vm, &cfg) != PPS_OK || pps_load(&g_vm, (const uint8_t *)g_module, (uint32_t)size) != PPS_OK) {
        fprintf(stderr, "cannot load %s\n", argv[1]);
        return 1;
    }

    if (report) {
        printf("| 関数 | 最大の誤差（ulp） | そのときの入力 |\n| --- | ---: | --- |\n");
    }
    for (i = 0; i < sizeof(T1) / sizeof(T1[0]); i++) {
        check1(&T1[i], 200000, report);
    }
    for (i = 0; i < sizeof(T2) / sizeof(T2[0]); i++) {
        check2(&T2[i], 200000, report);
    }
    check_ldexp();
    check_int();
    if (do_bench) {
        bench();
    }
    if (failures != 0) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    printf("math: all checks passed\n");
    return 0;
}
