/*
 * pps_main.c — NuttX の NSH コマンド pps（docs/DESIGN.md §8 P4、使い方は README.md）
 *
 *   pps                      埋め込んだ e2e テストを走らせる（pps selftest と同じ）
 *   pps selftest [NAME]      同上。NAME を付けるとそのテストだけ
 *   pps info                 VM の構成と RAM の使用量を表示する
 *   pps FILE.ppb [EXPORT]    ファイルからモジュールを読んで EXPORT（省略時 main）を呼ぶ
 *   pps recv - [EXPORT]      標準入力からモジュールを受け取り（pps_recv.h、PC の pps upload）、そのまま呼ぶ
 *   pps recv PATH            標準入力から受け取ってファイル PATH に書く（後で pps PATH で実行）
 *   pps bench [REPEAT]       Lua 5.4 との比較（bench/、CONFIG_PPS_BENCH_LUA のときだけ）
 *
 * VM に渡すバッファはすべて静的に確保する（大きさは Kconfig の CONFIG_PPS_*。pps recv - はファイルと同じ CONFIG_PPS_MODULE_MAX のバッファに受ける）。ネイティブ関数の表は
 * natives.pico から ppsbind で生成したもの（pps_natives.c。Kconfig の PPS_MATH_LIBM では std/math_libm.pico も入れた
 * pps_natives_math.c）で、name_hash の昇順なので natives_sorted = 1。
 * このファイルはホスト側なので printf を使う（VM 本体の制約 DESIGN.md §7 は vm/src にだけ適用）。
 */
#include <nuttx/config.h>

#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <sys/stat.h>
#include <inttypes.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#ifdef CONFIG_ARCH_PERF_EVENTS
#  include <nuttx/clock.h> /* perf_gettime・perf_getfreq */
#endif

#ifdef CONFIG_PPS_MOUNT_TMPFS
#  include <sys/mount.h>
#endif
#ifdef CONFIG_PPS_BENCH_LUA
#  include <stdlib.h>
#  include "bench.h"
#endif
#include "pps_host.h"
#ifdef CONFIG_PPS_SIGN
#  include "pps_sign.h"
#  include "pps_signed.h"
#endif
#ifdef CONFIG_PPS_EVENT
#  include "pps_event.h"
#  include "pps_events_nuttx.h"
#endif
#include "pps_natives.h"
#include "pps_recv.h"
#include "pps_tests.h"
#include "pps_vm.h"

#define STACK_CELLS CONFIG_PPS_STACK_CELLS
#define MAX_FRAMES  CONFIG_PPS_MAX_FRAMES
#define RAM_SIZE    CONFIG_PPS_RAM_SIZE
#define MAX_SLOTS   CONFIG_PPS_MAX_SLOTS
#define VERIFY_BUF  CONFIG_PPS_VERIFY_BUF_SIZE
#define MODULE_MAX  CONFIG_PPS_MODULE_MAX

static uint32_t      g_stack[STACK_CELLS];
static uint8_t       g_frames[MAX_FRAMES * PPS_FRAME_SIZE];
static uint32_t      g_ram[(RAM_SIZE + 3) / 4]; /* 4 バイト境界 */
static pps_native_fn g_slots[MAX_SLOTS];
static uint8_t       g_verify[VERIFY_BUF];
static uint32_t      g_module[(MODULE_MAX + 3) / 4]; /* ファイルから読むモジュール（4 バイト境界） */
static pps_vm        g_vm;
static volatile sig_atomic_t g_sigint; /* Ctrl-C（SIGINT）で止める要求を出した（DESIGN.md §10.10） */

/* コンソールの Ctrl-C（Kconfig の TTY_SIGINT。build.sh が有効にする）。スクリプトを止める要求を出す。2 回目はすぐ終える */
static void on_sigint(int sig)
{
    (void)sig;
    if (g_sigint != 0) {
        _exit(130);
    }
    g_sigint = 1;
    pps_request_stop(&g_vm);
}

/* セルフテスト中はネイティブの出力をここに集め、期待値と比べる */
static char     g_out[1024];
static size_t   g_out_len;
static int      g_capture;
static int      g_out_overflow;
static const char *g_in;     /* セルフテスト中の入力（テストの // stdin:）。read_byte はここから読む */

static void out(const char *s, size_t n)
{
    if (!g_capture) {
        fwrite(s, 1, n, stdout);
        return;
    }
    if (n > sizeof(g_out) - 1 - g_out_len) {
        g_out_overflow = 1;
        n = sizeof(g_out) - 1 - g_out_len;
    }
    memcpy(g_out + g_out_len, s, n);
    g_out_len += n;
    g_out[g_out_len] = '\0';
}

/* ---- ネイティブ関数（natives.pico） ---- */

void host_write_str(const char *s, uint32_t len)
{
    out(s, len);
}

static uint64_t now_us(void)
{
    /* CLOCK_MONOTONIC は起動からの時間 */
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) {
        return 0u;
    }
    return (uint64_t)ts.tv_sec * 1000000u + (uint64_t)ts.tv_nsec / 1000u;
}

uint32_t host_millis(void)
{
    return (uint32_t)(now_us() / 1000u); /* u32 でラップする */
}

uint32_t host_micros(void)
{
    return (uint32_t)now_us();
}

void host_delay_ms(uint32_t ms)
{
    /* usleep は 1 秒未満に限る実装があるので nanosleep。待つあいだ NuttX のほかのタスクが動く */
    struct timespec req, rem;
    req.tv_sec = (time_t)(ms / 1000u);
    req.tv_nsec = (long)(ms % 1000u) * 1000000L;
    while (nanosleep(&req, &rem) != 0 && errno == EINTR && !pps_stop_requested(&g_vm)) {
        req = rem; /* 止める要求（Ctrl-C）が出ていたら待つのをやめる */
    }
}

int32_t host_read_byte(void)
{
    struct pollfd p;
    unsigned char c;
    if (g_capture) {
        /* セルフテスト：テストの入力を 1 バイトずつ返す（終わったら -1） */
        if (g_in == NULL || *g_in == '\0') {
            return -1;
        }
        return (int32_t)(unsigned char)*g_in++;
    }
    p.fd = 0;
    p.events = POLLIN;
    p.revents = 0;
    if (poll(&p, 1, 0) == 1 && (p.revents & POLLIN) != 0 && read(0, &c, 1) == 1) {
        return (int32_t)c;
    }
    return -1;
}

int32_t host_test_add(int32_t a, int32_t b)
{
    /* 符号付きのオーバーフローを避けて、ラップする加算にする */
    return (int32_t)((uint32_t)a + (uint32_t)b);
}

/* ---- VM の実行 ---- */

static const char *status_name(pps_status s)
{
    switch (s) {
    case PPS_OK:       return "OK";
    case PPS_E_TRAP:   return "TRAP";
    case PPS_E_DIV0:   return "DIV0";
    case PPS_E_MEM:    return "MEM";
    case PPS_E_BOUNDS: return "BOUNDS";
    case PPS_E_OOM:    return "OOM";
    case PPS_E_STACK:  return "STACK";
    case PPS_E_BADMOD: return "BADMOD";
    case PPS_E_STOPPED: return "STOPPED";
    }
    return "?";
}

/*
 * 時間を測る。CONFIG_ARCH_PERF_EVENTS があればハードウェアのカウンタ（Cortex-M では DWT のサイクル
 * カウンタ）を使う。clock_gettime はシステムティック（既定 10 ms）単位なので、テスト1件の時間は測れない。
 * カウンタは 32 ビットで回り込むので、差を 32 ビットで取る（RP2350 の 150 MHz で約 28 秒まで測れる）。
 */
#ifdef CONFIG_ARCH_PERF_EVENTS
typedef uint32_t stamp_t;

static stamp_t now_stamp(void)
{
    return (uint32_t)perf_gettime();
}

static uint32_t elapsed_us(stamp_t t0, stamp_t t1)
{
    return (uint32_t)((uint64_t)(uint32_t)(t1 - t0) * 1000000u / perf_getfreq());
}
#else
typedef uint64_t stamp_t;

static stamp_t now_stamp(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000u + (uint64_t)ts.tv_nsec / 1000u;
}

static uint32_t elapsed_us(stamp_t t0, stamp_t t1)
{
    return (uint32_t)(t1 - t0);
}
#endif

struct run_result {
    pps_status load;     /* PPS_OK 以外ならロードの失敗 */
    pps_status call;     /* エクスポートの呼び出しの結果 */
    int        no_entry; /* エクスポートが見つからない */
    int        in_handler; /* call の失敗がハンドラの中のもの（イベントのループがハンドラの外で止まったときだけ 0） */
    uint32_t   load_us;
    uint32_t   call_us;
};

/* トラップしたときの呼び出し元の pc（spec/debug.md §2）。PC で ppsdis --pc に渡すとソースの位置になる */
static void print_callers(void)
{
    uint16_t depth = pps_trap_depth(&g_vm);
    uint16_t lv;
    for (lv = 1; lv < depth; lv++) {
        printf("  called from pc=%" PRIu32 "\n", pps_trap_caller_pc(&g_vm, lv));
    }
}

static struct run_result run(const uint8_t *module, uint32_t size, const char *entry)
{
    struct run_result r;
    pps_config cfg;
    int32_t func;
    uint32_t ret = 0;
    stamp_t t0, t1, t2;

    memset(&r, 0, sizeof(r));
    r.in_handler = 1;
    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = g_stack;           cfg.stack_cells = STACK_CELLS;
    cfg.frames = g_frames;         cfg.max_frames = MAX_FRAMES;
    cfg.ram = (uint8_t *)g_ram;               cfg.ram_size = RAM_SIZE;
    cfg.natives = pps_nuttx_natives;
    cfg.n_natives = pps_nuttx_natives_count;
    cfg.natives_sorted = 1;
    cfg.native_slots = g_slots;    cfg.max_slots = MAX_SLOTS;
    cfg.verify_buf = g_verify;     cfg.verify_buf_size = VERIFY_BUF;

    t0 = now_stamp();
    r.load = pps_vm_init(&g_vm, &cfg);
    if (r.load == PPS_OK) {
        r.load = pps_load(&g_vm, module, size);
    }
    t1 = now_stamp();
    r.load_us = elapsed_us(t0, t1);
    if (r.load != PPS_OK) {
        return r;
    }
    func = pps_find_export(&g_vm, entry);
    if (func < 0) {
        r.no_entry = 1;
        return r;
    }
    g_sigint = 0;
#ifdef CONFIG_PPS_EVENT
    pps_nuttx_events_init();
#endif
    signal(SIGINT, on_sigint);
    r.call = pps_call(&g_vm, (uint16_t)func, NULL, 0, &ret, 1);
#ifdef CONFIG_PPS_EVENT
    if (r.call == PPS_OK && pps_event_active() != 0u) {
        /* main が戻った後は、登録したハンドラをイベントのループが呼ぶ（DESIGN.md §10.11） */
        r.call = pps_event_loop(&g_vm, &r.in_handler);
    }
    pps_nuttx_events_done();
#endif
    signal(SIGINT, SIG_DFL);
    t2 = now_stamp();
    r.call_us = elapsed_us(t1, t2);
    return r;
}

static int selftest(const char *only)
{
    unsigned i, pass = 0, fail = 0, skip = 0;

    printf("pico-pico-script selftest: %u tests%s\n", pps_n_tests,
#ifdef PPS_ENABLE_F32
           " (f32)"
#else
           ""
#endif
    );
    for (i = 0; i < pps_n_tests; i++) {
        const struct pps_test *t = &pps_tests[i];
        struct run_result r;
        const char *why = NULL;

        if (only != NULL && strcmp(only, t->name) != 0) {
            continue;
        }
#ifdef PPS_ENABLE_F32
        if (t->no_f32) {
#else
        if (t->needs_f32) {
#endif
            printf("SKIP %s\n", t->name);
            skip++;
            continue;
        }
#ifndef CONFIG_PPS_MATH_LIBM
        if (t->needs_libm) {
            printf("SKIP %s\n", t->name);
            skip++;
            continue;
        }
#endif
        g_out_len = 0;
        g_out[0] = '\0';
        g_out_overflow = 0;
        g_in = t->input;
        g_capture = 1;
        r = run(t->module, t->size, t->entry);
        g_capture = 0;

        if (r.load != PPS_OK) {
            why = "load failed";
        } else if (r.no_entry) {
            why = "export not found";
        } else if (t->trap == NULL && r.call != PPS_OK) {
            why = "unexpected trap";
        } else if (t->trap != NULL && strcmp(t->trap, status_name(r.call)) != 0) {
            why = "expected a trap";
        } else if (g_out_overflow || strcmp(g_out, t->expect) != 0) {
            why = "output differs";
        }
        if (why == NULL) {
            printf("PASS %-12s load %6" PRIu32 " us  run %8" PRIu32 " us\n", t->name, r.load_us, r.call_us);
            pass++;
        } else {
            printf("FAIL %-12s %s (load %s, call %s, expected trap %s)\n", t->name, why, status_name(r.load),
                   status_name(r.call), t->trap != NULL ? t->trap : "none");
            printf("---- expected ----\n%s---- got ----\n%s----\n", t->expect, g_out);
            fail++;
        }
    }
    printf("%u passed, %u failed, %u skipped\n", pass, fail, skip);
    return fail == 0 && pass > 0 ? 0 : 1;
}

static void info(void)
{
    printf("pps_vm: %u bytes\n", (unsigned)sizeof(pps_vm));
    printf("value stack %u cells (%u B), frames %u (%u B), ram %u B, native slots %u (%u B), verify buffer %u B\n",
           (unsigned)STACK_CELLS, (unsigned)sizeof(g_stack), (unsigned)MAX_FRAMES, (unsigned)sizeof(g_frames),
           (unsigned)RAM_SIZE, (unsigned)MAX_SLOTS, (unsigned)sizeof(g_slots), (unsigned)VERIFY_BUF);
    printf("natives: %u (sorted)%s%s%s\n", (unsigned)pps_nuttx_natives_count,
#ifdef PPS_ENABLE_F32
           ", f32",
#else
           "",
#endif
#ifdef CONFIG_PPS_MATH_LIBM
           ", libm",
#else
           "",
#endif
#ifdef PPS_TRUSTED_BYTECODE
           ", trusted"
#else
           ""
#endif
    );
}

/* /tmp がなければ tmpfs をマウントする（Kconfig の PPS_MOUNT_TMPFS。RP2350 のボードの初期化はマウントしない） */
static void ensure_tmp(void)
{
#ifdef CONFIG_PPS_MOUNT_TMPFS
    struct stat st;
    if (stat("/tmp", &st) != 0 && mount(NULL, "/tmp", "tmpfs", 0, NULL) != 0) {
        printf("cannot mount tmpfs at /tmp\n");
    }
#endif
}

#ifdef CONFIG_PPS_SIGN
/* 署名つきの入れ物 .ppbs（DESIGN.md §10.12）：公開鍵（Kconfig の PPS_SIGN_PUBKEY）で確かめ、本体を g_module の先頭に移す。
 * 通れば 0（*size は本体の長さ）。署名のない .ppb は、PPS_SIGN_REQUIRED でなければそのまま通す。拒否は 1 */
static int check_signature(uint32_t *size)
{
    static const char pubkey_hex[] = CONFIG_PPS_SIGN_PUBKEY;
    uint8_t pub[PPS_SIGN_PUBKEY_SIZE];
    const uint8_t *body = NULL;
    size_t body_len = 0;
    int sg;

    if (!pps_sign_parse_hex(pubkey_hex, pub)) {
        printf("CONFIG_PPS_SIGN_PUBKEY must be 64 hex digits\n");
        return 1;
    }
    sg = pps_signed_open((const uint8_t *)g_module, *size, pub, &body, &body_len);
    if (sg == PPS_SIGNED_OK) {
        memmove(g_module, body, body_len);
        *size = (uint32_t)body_len;
        return 0;
    }
    if (sg == PPS_SIGNED_NOT_SIGNED) {
#  ifdef CONFIG_PPS_SIGN_REQUIRED
        printf("rejected: the module is not signed\n");
        return 1;
#  else
        return 0;
#  endif
    }
    printf("rejected: %s\n", sg == PPS_SIGNED_BAD_FORMAT ? "bad signed container" : "bad signature");
    return 1;
}
#endif

/* モジュールを読んで entry を呼び、結果を表示する（トラップなら pc と呼び出し元。PC の pps upload がソースの位置にする） */
static int run_module(uint32_t size, const char *entry)
{
    struct run_result r;
#ifdef CONFIG_PPS_SIGN
    if (check_signature(&size) != 0) {
        return 1;
    }
#endif
    r = run((const uint8_t *)g_module, size, entry);
    fflush(stdout);
    if (r.load != PPS_OK) {
        printf("load failed: %s (pc=%" PRIu32 ")\n", status_name(r.load), pps_trap_pc(&g_vm));
        print_callers(); /* __init でのトラップなら呼び出し元がある */
        return 1;
    }
    if (r.no_entry) {
        printf("export not found: %s\n", entry);
        return 1;
    }
    if (r.call != PPS_OK) {
        if (r.in_handler || r.call != PPS_E_STOPPED) {
            printf("trap: %s at pc=%" PRIu32 "\n", status_name(r.call), pps_trap_pc(&g_vm));
            print_callers();
        } else {
            printf("trap: STOPPED (event loop)\n"); /* ハンドラの外で止めた：位置はない */
        }
        return (r.call == PPS_E_STOPPED && g_sigint != 0) ? 130 : 1; /* Ctrl-C で止めたときは 130 */
    }
    return 0;
}

static int run_file(const char *path, const char *entry)
{
    ssize_t n;
    size_t size = 0;
    int fd;

    ensure_tmp();
    fd = open(path, O_RDONLY);
    if (fd < 0) {
        printf("%s: cannot open\n", path);
        return 2;
    }
    while (size < sizeof(g_module) &&
           (n = read(fd, (uint8_t *)g_module + size, sizeof(g_module) - size)) > 0) {
        size += (size_t)n;
    }
    if (size == sizeof(g_module)) {
        uint8_t extra;
        if (read(fd, &extra, 1) > 0) {
            close(fd);
            printf("%s: larger than CONFIG_PPS_MODULE_MAX (%u)\n", path, (unsigned)MODULE_MAX);
            return 2;
        }
    }
    close(fd);
    return run_module((uint32_t)size, entry);
}

/* pps recv - [EXPORT] ／ pps recv PATH */
static int recv_cmd(int argc, char *argv[])
{
    uint32_t size;
    if (argc < 3 || (strcmp(argv[2], "-") != 0 && argc > 3) || argc > 4) {
        printf("usage: pps recv - [EXPORT] | pps recv PATH\n");
        return 2;
    }
    if (strcmp(argv[2], "-") != 0) {
        ensure_tmp();
        return pps_recv(stdin, stdout, argv[2], NULL, 0, &size);
    }
    if (pps_recv(stdin, stdout, NULL, (uint8_t *)g_module, (uint32_t)sizeof(g_module), &size) != 0) {
        return 1;
    }
    return run_module(size, argc == 4 ? argv[3] : "main");
}

#ifdef CONFIG_PPS_BENCH_LUA
/* bench.h の時計：32 ビットで回るカウンタと 1 秒あたりのカウント数 */
static uint32_t bench_now(void)
{
    return (uint32_t)now_stamp();
}

static int bench(unsigned repeat)
{
    struct bench_clock clk;
    unsigned i, bits;
    const char *lua = bench_lua_release(&bits);
    int all_ok = 1;

#  ifdef CONFIG_ARCH_PERF_EVENTS
    clk.freq = (uint32_t)perf_getfreq();
#  else
    clk.freq = 1000000u;
#  endif
    clk.now = bench_now;
    printf("pico-pico-script vs %s (lua_Integer %u bit), sizeof(pps_vm) = %u B, repeat %u\n", lua, bits,
           (unsigned)bench_sizeof_pps_vm(), repeat);
    printf("%-8s %6s %-4s %6s %8s %9s %7s %7s %8s\n", "workload", "n", "vm", "code B", "load us", "run us", "ram B",
           "ramld B", "result");
    for (i = 0; i < bench_n_workloads; i++) {
        struct bench_result r;
        int ok = bench_run(&bench_workloads[i], &clk, 1, repeat, &r);
        const struct bench_side *sides[2] = { &r.pps, &r.lua };
        static const char *const names[2] = { "pps", "lua" };
        unsigned k;
        for (k = 0; k < 2u; k++) {
            const struct bench_side *s = sides[k];
            if (!s->ok) {
                printf("%-8s %6" PRId32 " %-4s FAILED\n", r.w->name, r.n, names[k]);
                continue;
            }
            printf("%-8s %6" PRId32 " %-4s %6" PRIu32 " %8" PRIu32 " %9" PRIu32 " %7" PRIu32 " %7" PRIu32 " %8" PRId32
                   "\n",
                   r.w->name, r.n, names[k], s->code, s->load_us, s->run_us, s->ram, s->ram_load, s->result);
        }
        if (!ok) {
            printf("%-8s MISMATCH or FAILED\n", r.w->name);
            all_ok = 0;
        }
        fflush(stdout);
    }
    printf("%s\n", all_ok ? "bench ok" : "bench failed");
    return all_ok ? 0 : 1;
}
#endif

int main(int argc, char *argv[])
{
    if (argc < 2 || strcmp(argv[1], "selftest") == 0) {
        return selftest(argc >= 3 ? argv[2] : NULL);
    }
    if (strcmp(argv[1], "info") == 0) {
        info();
        return 0;
    }
#ifdef CONFIG_PPS_BENCH_LUA
    if (strcmp(argv[1], "bench") == 0) {
        return bench(argc >= 3 ? (unsigned)strtoul(argv[2], NULL, 10) : 3u);
    }
#endif
    if (strcmp(argv[1], "recv") == 0) {
        return recv_cmd(argc, argv);
    }
    if (argc > 3 || argv[1][0] == '-') {
        printf("usage: pps [selftest [NAME] | info | FILE.ppb [EXPORT] | recv - [EXPORT] | recv PATH"
#ifdef CONFIG_PPS_BENCH_LUA
               " | bench [REPEAT]"
#endif
               "]\n");
        return 2;
    }
    return run_file(argv[1], argc == 3 ? argv[2] : "main");
}
