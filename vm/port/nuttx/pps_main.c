/*
 * pps_main.c — NuttX の NSH コマンド pps（docs/DESIGN.md §8 P4、使い方は README.md）
 *
 *   pps                      埋め込んだ e2e テストを走らせる（pps selftest と同じ）
 *   pps selftest [NAME]      同上。NAME を付けるとそのテストだけ
 *   pps info                 VM の構成と RAM の使用量を表示する
 *   pps FILE.ppb [EXPORT]    ファイルからモジュールを読んで EXPORT（省略時 main）を呼ぶ
 *   pps multi FILE[:EXPORT] ...  複数のモジュールを、本ごとのスレッドで同時に動かす（DESIGN.md §10.15）
 *   pps recv - [EXPORT]      標準入力からモジュールを受け取り（pps_recv.h、PC の pps upload）、そのまま呼ぶ
 *   pps recv PATH            標準入力から受け取ってファイル PATH に書く（後で pps PATH で実行）
 *   pps bench [REPEAT]       Lua 5.4 との比較（bench/、CONFIG_PPS_BENCH_LUA のときだけ）
 *
 * VM に渡すバッファはすべて静的に確保する（大きさは Kconfig の CONFIG_PPS_*。CONFIG_PPS_INSTANCES 本分あり、pps multi 以外は 0 番だけを使う。
 * 検証用のバッファは 1 つで、ロードは必ず順に行う。pps recv - はファイルと同じ CONFIG_PPS_MODULE_MAX のバッファに受ける）。
 * flat ビルドでは別々に起こした pps もこの静的な領域を共有するので、実行中の 2 つ目は断る（claim）。ネイティブ関数の表は
 * natives.pico から ppsbind で生成したもの（pps_natives.c。Kconfig の PPS_MATH_LIBM では std/math_libm.pico も入れた
 * pps_natives_math.c）で、name_hash の昇順なので natives_sorted = 1。
 * このファイルはホスト側なので printf を使う（VM 本体の制約 DESIGN.md §7 は vm/src にだけ適用）。
 */
#include <nuttx/config.h>

#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <sched.h>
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
#ifdef CONFIG_PPS_INSTANCES
#  define INSTANCES CONFIG_PPS_INSTANCES
#else
#  define INSTANCES 4
#endif
#define LINE_MAX_BYTES 128

/* 1 本のスクリプトが使うもの。pps multi 以外は g_inst[0] だけを使う */
struct pps_inst {
    pps_vm        vm;
    uint32_t      stack[STACK_CELLS];
    uint8_t       frames[MAX_FRAMES * PPS_FRAME_SIZE];
    uint32_t      ram[(RAM_SIZE + 3) / 4]; /* 4 バイト境界 */
    pps_native_fn slots[MAX_SLOTS];
    uint32_t      module[(MODULE_MAX + 3) / 4]; /* ファイルから読むモジュール（4 バイト境界） */
    /* ここから pps multi だけ */
    pthread_t     thread;
    const char   *path;
    const char   *entry;
    int32_t       func;
    int           exit_code;
    size_t        line_len;
    char          line[LINE_MAX_BYTES]; /* 行がそろうまでの出力（ほかの本と行の途中で混ざらないように） */
};

static struct pps_inst g_inst[INSTANCES];
static uint8_t         g_verify[VERIFY_BUF];
static volatile sig_atomic_t g_sigint; /* Ctrl-C（SIGINT）で止める要求を出した（DESIGN.md §10.10） */
static volatile sig_atomic_t g_n_running = 1; /* Ctrl-C で止める本数 */
static int             g_multi;        /* pps multi の実行中 */
static pthread_mutex_t g_out_lock = PTHREAD_MUTEX_INITIALIZER; /* pps multi の出力（行と、結果の表示） */
static pthread_mutex_t g_start_lock = PTHREAD_MUTEX_INITIALIZER; /* 全部のスレッドを作り終えるまで待たせる */

/* コンソールの Ctrl-C（Kconfig の TTY_SIGINT。build.sh が有効にする）。スクリプトを止める要求を出す。2 回目はすぐ終える */
static void on_sigint(int sig)
{
    int i;
    (void)sig;
    if (g_sigint != 0) {
        _exit(130);
    }
    g_sigint = 1;
    for (i = 0; i < g_n_running && i < INSTANCES; i++) {
        pps_request_stop(&g_inst[i].vm);
    }
}

/* このスレッドが動かしている本（pps multi 以外は 0）。ネイティブ関数の host_* は vm を受け取らないので、スレッドで引く */
static struct pps_inst *current(void)
{
    if (g_multi) {
        pthread_t self = pthread_self();
        int i;
        for (i = 0; i < g_n_running; i++) {
            if (pthread_equal(g_inst[i].thread, self)) {
                return &g_inst[i];
            }
        }
    }
    return &g_inst[0];
}

/* セルフテスト中はネイティブの出力をここに集め、期待値と比べる */
static char     g_out[1024];
static size_t   g_out_len;
static int      g_capture;
static int      g_out_overflow;
static const char *g_in;     /* セルフテスト中の入力（テストの // stdin:）。read_byte はここから読む */

/* pps multi：ためた行を書き出す。newline なら行の終わりを足す（終了のときに、ほかの本の出力が続かないように） */
static void flush_line(struct pps_inst *in, int newline)
{
    if (in->line_len == 0u) {
        return;
    }
    pthread_mutex_lock(&g_out_lock);
    fwrite(in->line, 1, in->line_len, stdout);
    if (newline && in->line[in->line_len - 1u] != '\n') {
        fputc('\n', stdout);
    }
    fflush(stdout);
    pthread_mutex_unlock(&g_out_lock);
    in->line_len = 0u;
}

static void out(const char *s, size_t n)
{
    if (g_multi) {
        struct pps_inst *in = current();
        size_t i;
        for (i = 0; i < n; i++) {
            in->line[in->line_len++] = s[i];
            if (s[i] == '\n' || in->line_len == sizeof(in->line)) {
                flush_line(in, 0);
            }
        }
        return;
    }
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
    if (g_multi) {
        /* SIGINT はどのスレッドに届くか決まらないので、短く区切って止める要求を見る */
        const pps_vm *vm = &current()->vm;
        uint64_t end = now_us() + (uint64_t)ms * 1000u;
        uint64_t now;
        while (g_sigint == 0 && !pps_stop_requested(vm) && (now = now_us()) < end) {
            uint64_t left = end - now;
            req.tv_sec = 0;
            req.tv_nsec = (long)(left < 50000u ? left : 50000u) * 1000L;
            (void)nanosleep(&req, NULL);
        }
        return;
    }
    req.tv_sec = (time_t)(ms / 1000u);
    req.tv_nsec = (long)(ms % 1000u) * 1000000L;
    while (nanosleep(&req, &rem) != 0 && errno == EINTR && !pps_stop_requested(&g_inst[0].vm)) {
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
    if (g_multi) {
        struct pps_inst *in = current();
        if (in != &g_inst[0]) {
            return -1; /* コンソールを読めるのは 1 番目の本だけ */
        }
        flush_line(in, 0); /* 入力を促す文字列を出しておく */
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

/* トラップしたときの呼び出し元の pc（spec/debug.md §2）。PC で ppsdis --pc に渡すとソースの位置になる。
 * prefix は pps multi のときの "FILE: "（ほかは ""） */
static void print_callers(const pps_vm *vm, const char *path, const char *sep)
{
    uint16_t depth = pps_trap_depth(vm);
    uint16_t lv;
    for (lv = 1; lv < depth; lv++) {
        printf("%s%s  called from pc=%" PRIu32 "\n", path, sep, pps_trap_caller_pc(vm, lv));
    }
}

/* pps_vm_init と pps_load。g_verify を使うので、同時には呼ばない */
static pps_status load(struct pps_inst *in, const uint8_t *module, uint32_t size)
{
    pps_config cfg;
    pps_status st;

    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = in->stack;         cfg.stack_cells = STACK_CELLS;
    cfg.frames = in->frames;       cfg.max_frames = MAX_FRAMES;
    cfg.ram = (uint8_t *)in->ram;  cfg.ram_size = RAM_SIZE;
    cfg.natives = pps_nuttx_natives;
    cfg.n_natives = pps_nuttx_natives_count;
    cfg.natives_sorted = 1;
    cfg.native_slots = in->slots;  cfg.max_slots = MAX_SLOTS;
    cfg.verify_buf = g_verify;     cfg.verify_buf_size = VERIFY_BUF;

    st = pps_vm_init(&in->vm, &cfg);
    if (st == PPS_OK) {
        st = pps_load(&in->vm, module, size);
    }
    return st;
}

/* エクスポートを呼び、events なら main が戻った後に登録したハンドラをイベントのループで呼ぶ（DESIGN.md §10.11） */
static void call_entry(struct pps_inst *in, int32_t func, int events, struct run_result *r)
{
    uint32_t ret = 0;
    r->call = pps_call(&in->vm, (uint16_t)func, NULL, 0, &ret, 1);
#ifdef CONFIG_PPS_EVENT
    if (events && r->call == PPS_OK && pps_event_active() != 0u) {
        r->call = pps_event_loop(&in->vm, &r->in_handler);
    }
#else
    (void)events;
#endif
}

static struct run_result run(const uint8_t *module, uint32_t size, const char *entry)
{
    struct run_result r;
    struct pps_inst *in = &g_inst[0];
    int32_t func;
    stamp_t t0, t1, t2;

    memset(&r, 0, sizeof(r));
    r.in_handler = 1;

    t0 = now_stamp();
    r.load = load(in, module, size);
    t1 = now_stamp();
    r.load_us = elapsed_us(t0, t1);
    if (r.load != PPS_OK) {
        return r;
    }
    func = pps_find_export(&in->vm, entry);
    if (func < 0) {
        r.no_entry = 1;
        return r;
    }
    g_sigint = 0;
    g_n_running = 1;
#ifdef CONFIG_PPS_EVENT
    pps_nuttx_events_init();
#endif
    signal(SIGINT, on_sigint);
    call_entry(in, func, 1, &r);
#ifdef CONFIG_PPS_EVENT
    pps_nuttx_events_done();
#endif
    signal(SIGINT, SIG_DFL);
    t2 = now_stamp();
    r.call_us = elapsed_us(t1, t2);
    return r;
}

/* トラップの表示と終了コード（0、トラップは 1、Ctrl-C で止めたら 130） */
static int report_call(const pps_vm *vm, const struct run_result *r, const char *path, const char *sep)
{
    if (r->call == PPS_OK) {
        return 0;
    }
    if (r->in_handler || r->call != PPS_E_STOPPED) {
        printf("%s%strap: %s at pc=%" PRIu32 "\n", path, sep, status_name(r->call), pps_trap_pc(vm));
        print_callers(vm, path, sep);
    } else {
        printf("%s%strap: STOPPED (event loop)\n", path, sep); /* ハンドラの外で止めた：位置はない */
    }
    return (r->call == PPS_E_STOPPED && g_sigint != 0) ? 130 : 1;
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
           (unsigned)STACK_CELLS, (unsigned)sizeof(g_inst[0].stack), (unsigned)MAX_FRAMES, (unsigned)sizeof(g_inst[0].frames),
           (unsigned)RAM_SIZE, (unsigned)MAX_SLOTS, (unsigned)sizeof(g_inst[0].slots), (unsigned)VERIFY_BUF);
    printf("instances: %d (%u B each, pps multi)\n", INSTANCES, (unsigned)sizeof(g_inst[0]));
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
/* 署名つきの入れ物 .ppbs（DESIGN.md §10.12）：公開鍵（Kconfig の PPS_SIGN_PUBKEY）で確かめ、本体を module の先頭に移す。
 * 通れば 0（*size は本体の長さ）。署名のない .ppb は、PPS_SIGN_REQUIRED でなければそのまま通す。拒否は 1 */
static int check_signature(uint32_t *module, uint32_t *size)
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
    sg = pps_signed_open((const uint8_t *)module, *size, pub, &body, &body_len);
    if (sg == PPS_SIGNED_OK) {
        memmove(module, body, body_len);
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
    struct pps_inst *in = &g_inst[0];
    struct run_result r;
#ifdef CONFIG_PPS_SIGN
    if (check_signature(in->module, &size) != 0) {
        return 1;
    }
#endif
    r = run((const uint8_t *)in->module, size, entry);
    fflush(stdout);
    if (r.load != PPS_OK) {
        printf("load failed: %s (pc=%" PRIu32 ")\n", status_name(r.load), pps_trap_pc(&in->vm));
        print_callers(&in->vm, "", ""); /* __init でのトラップなら呼び出し元がある */
        return 1;
    }
    if (r.no_entry) {
        printf("export not found: %s\n", entry);
        return 1;
    }
    return report_call(&in->vm, &r, "", "");
}

/* ファイルを in->module に読む。0 で成功（*size は長さ）、失敗は表示して 2 */
static int read_module(struct pps_inst *in, const char *path, uint32_t *size)
{
    ssize_t n;
    size_t len = 0;
    int fd;

    fd = open(path, O_RDONLY);
    if (fd < 0) {
        printf("%s: cannot open\n", path);
        return 2;
    }
    while (len < sizeof(in->module) &&
           (n = read(fd, (uint8_t *)in->module + len, sizeof(in->module) - len)) > 0) {
        len += (size_t)n;
    }
    if (len == sizeof(in->module)) {
        uint8_t extra;
        if (read(fd, &extra, 1) > 0) {
            close(fd);
            printf("%s: larger than CONFIG_PPS_MODULE_MAX (%u)\n", path, (unsigned)MODULE_MAX);
            return 2;
        }
    }
    close(fd);
    *size = (uint32_t)len;
    return 0;
}

static int run_file(const char *path, const char *entry)
{
    uint32_t size = 0;
    int err;

    ensure_tmp();
    err = read_module(&g_inst[0], path, &size);
    return err != 0 ? err : run_module(size, entry);
}

/* ---- pps multi（DESIGN.md §10.15） ---- */

#ifdef CONFIG_PPS_EVENT
/* 割り込み・イベントを使えるのは 1 番目の本だけ */
static int events_allowed(void)
{
    return current() == &g_inst[0];
}
#endif

static void *multi_thread(void *arg)
{
    struct pps_inst *in = arg;
    struct run_result r;

    /* 全部の g_inst[].thread が書かれてから走り始める（current() が引くため） */
    pthread_mutex_lock(&g_start_lock);
    pthread_mutex_unlock(&g_start_lock);
    memset(&r, 0, sizeof(r));
    r.in_handler = 1;
    call_entry(in, in->func, in == &g_inst[0], &r);
    flush_line(in, 1);
    pthread_mutex_lock(&g_out_lock);
    in->exit_code = report_call(&in->vm, &r, in->path, ": ");
    fflush(stdout);
    pthread_mutex_unlock(&g_out_lock);
    return NULL;
}

/* FILE[:EXPORT] を順にロードする。1 つでも失敗したら、どれも走らせない */
static int multi_load(struct pps_inst *in, char *arg)
{
    char *colon = strrchr(arg, ':');
    uint32_t size = 0;
    pps_status st;
    int err;

    in->entry = "main";
    if (colon != NULL && strchr(colon, '/') == NULL) {
        *colon = '\0';
        in->entry = colon + 1;
    }
    in->path = arg;
    in->line_len = 0u;
    in->exit_code = 0;
    err = read_module(in, in->path, &size);
    if (err != 0) {
        return err;
    }
#ifdef CONFIG_PPS_SIGN
    if (check_signature(in->module, &size) != 0) {
        printf("%s: not run\n", in->path);
        return 1;
    }
#endif
    st = load(in, (const uint8_t *)in->module, size);
    if (st != PPS_OK) {
        printf("%s: load failed: %s (pc=%" PRIu32 ")\n", in->path, status_name(st), pps_trap_pc(&in->vm));
        print_callers(&in->vm, in->path, ": ");
        return 1;
    }
    in->func = pps_find_export(&in->vm, in->entry);
    if (in->func < 0) {
        printf("%s: export not found: %s\n", in->path, in->entry);
        return 1;
    }
    return 0;
}

/* スレッドは pps と同じ優先度で、時間切れ（CONFIG_RR_INTERVAL）でも切り替える */
static int multi_create(struct pps_inst *in)
{
    pthread_attr_t attr;
    int err;

    pthread_attr_init(&attr);
#ifdef CONFIG_PPS_STACKSIZE
    pthread_attr_setstacksize(&attr, CONFIG_PPS_STACKSIZE);
#endif
#if defined(CONFIG_RR_INTERVAL) && CONFIG_RR_INTERVAL > 0
    {
        struct sched_param param;
        int policy;
        if (pthread_getschedparam(pthread_self(), &policy, &param) == 0) {
            pthread_attr_setschedpolicy(&attr, SCHED_RR);
            pthread_attr_setschedparam(&attr, &param);
            pthread_attr_setinheritsched(&attr, PTHREAD_EXPLICIT_SCHED);
        }
    }
#endif
    err = pthread_create(&in->thread, &attr, multi_thread, in);
    pthread_attr_destroy(&attr);
    return err;
}

static int multi(int n, char *args[])
{
    int i, started, result = 0;

    if (n < 1 || n > INSTANCES) {
        printf("usage: pps multi FILE[:EXPORT] ... (1 to %d files)\n", INSTANCES);
        return 2;
    }
    ensure_tmp();
    for (i = 0; i < n; i++) {
        int err = multi_load(&g_inst[i], args[i]);
        if (err != 0) {
            return err;
        }
    }
    fflush(stdout);
    for (i = 0; i < n; i++) {
        memset(&g_inst[i].thread, 0, sizeof(g_inst[i].thread));
    }
    g_sigint = 0;
    g_n_running = n;
    g_multi = 1;
#ifdef CONFIG_PPS_EVENT
    pps_nuttx_events_init();
    pps_event_set_filter(events_allowed);
#endif
    signal(SIGINT, on_sigint);
    pthread_mutex_lock(&g_start_lock);
    for (started = 0; started < n; started++) {
        if (multi_create(&g_inst[started]) != 0) {
            int k;
            pthread_mutex_lock(&g_out_lock);
            printf("%s: cannot start a thread\n", g_inst[started].path);
            pthread_mutex_unlock(&g_out_lock);
            for (k = 0; k < started; k++) {
                pps_request_stop(&g_inst[k].vm);
            }
            result = 1;
            break;
        }
    }
    pthread_mutex_unlock(&g_start_lock);
    for (i = 0; i < started; i++) {
        pthread_join(g_inst[i].thread, NULL);
        if (g_inst[i].exit_code != 0 && result == 0) {
            result = g_inst[i].exit_code;
        }
    }
#ifdef CONFIG_PPS_EVENT
    pps_nuttx_events_done();
#endif
    signal(SIGINT, SIG_DFL);
    g_multi = 0;
    g_n_running = 1;
    return g_sigint != 0 ? 130 : result;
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
    if (pps_recv(stdin, stdout, NULL, (uint8_t *)g_inst[0].module, (uint32_t)sizeof(g_inst[0].module), &size) != 0) {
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

/* 実行中の pps。flat ビルドでは静的な領域が全部の pps で 1 組なので、2 つ目は断る（終わった持ち主は kill(pid, 0) で分かる） */
static pid_t           g_owner;
static pthread_mutex_t g_owner_lock = PTHREAD_MUTEX_INITIALIZER;

static int claim(void)
{
    int ok;
    pthread_mutex_lock(&g_owner_lock);
    ok = g_owner == 0 || g_owner == getpid() || kill(g_owner, 0) != 0;
    if (ok) {
        g_owner = getpid();
    }
    pthread_mutex_unlock(&g_owner_lock);
    return ok;
}

static int command(int argc, char *argv[]);

int main(int argc, char *argv[])
{
    int code;
    if (argc >= 2 && strcmp(argv[1], "info") == 0) {
        info(); /* 静的な領域に触らないので、実行中でもよい */
        return 0;
    }
    if (!claim()) {
        printf("pps: already running\n");
        return 2;
    }
    code = command(argc, argv);
    g_owner = 0;
    return code;
}

static int command(int argc, char *argv[])
{
    if (argc < 2 || strcmp(argv[1], "selftest") == 0) {
        return selftest(argc >= 3 ? argv[2] : NULL);
    }
    if (strcmp(argv[1], "multi") == 0) {
        return multi(argc - 2, argv + 2);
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
        printf("usage: pps [selftest [NAME] | info | FILE.ppb [EXPORT] | multi FILE[:EXPORT] ... | recv - [EXPORT] | recv PATH"
#ifdef CONFIG_PPS_BENCH_LUA
               " | bench [REPEAT]"
#endif
               "]\n");
        return 2;
    }
    return run_file(argv[1], argc == 3 ? argv[2] : "main");
}
