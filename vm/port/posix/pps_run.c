/*
 * pps_run — PC 上で .ppb を実行するテスト用ホスト
 *
 *   pps_run [options] <module.ppb> [export]     export を省略すると "main" を呼ぶ
 *     --ram N          RAM 領域を N バイトにする（既定 64KB、最大 1MB）
 *     --verify-buf N   検証用の作業領域を N バイトにする（既定 64KB、最大も 64KB）
 *     --set NAME=V     ロードの後（__init の後）、呼ぶ前に export var NAME の先頭 4 バイトに V（i32・u32）を書く
 *     --get NAME       呼んだ後に export var NAME のバイトを 16 進で表示する（"NAME: 01 02 ..."）
 *     --task NAME      main の後で、export task NAME を起動してラウンドロビンで動かす（8 個まで。DESIGN.md §10.13 の 6）。
 *                      main がなければ、タスクだけを動かす。すべて終わるか --rounds N 周で止まる
 *     --rounds N       --task の周回の上限（既定 100000。足りなくなっても正常終了）
 *     --pubkey FILE    署名つきの入れ物 .ppbs（DESIGN.md §10.12）だけを受け、この公開鍵（16 進 64 文字か生の 32 バイト）で署名を確かめる
 *     --ppd FILE       デバッグ情報（spec/debug.md）。省略時は module.ppb の隣の module.ppd があれば読む
 *   トラップしたときは、トラップの位置と呼び出し元（バックトレース）を .ppd でソースの位置にして表示する。
 *   pps_run --features                VM のビルド構成を表示する（例："f32 vm"）
 *
 * 終了コード：0 = 正常終了、1 = ロード失敗またはトラップ、2 = 使い方の誤り・入出力エラー、
 *   130 = Ctrl-C（SIGINT）で止めた（「trap: STOPPED」と止まった位置を表示する。DESIGN.md §10.10）
 */
#include <inttypes.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "natives.h"
#ifdef PPS_RUN_EVENT
#include "events.h"
#endif
#include "ppd.h"
#include "pps_sign.h"
#include "pps_signed.h"
#include "pps_vm.h"

#define STACK_CELLS  1024u
#define MAX_FRAMES   64u
#define RAM_SIZE     (64u * 1024u)
#define RAM_MAX      (1024u * 1024u)
#define MAX_SLOTS    256u
#define VERIFY_BUF   (64u * 1024u)

static uint32_t     stack[STACK_CELLS];
static uint8_t      frames[MAX_FRAMES * PPS_FRAME_SIZE];
static uint32_t     ram[RAM_MAX / 4u]; /* 4 バイト境界（Rust のバインドの整列したスライス） */
static pps_native_fn slots[MAX_SLOTS];
static uint8_t      verify_buf[VERIFY_BUF];
static pps_vm        vm;
static volatile sig_atomic_t g_sigint;

/* Ctrl-C（SIGINT）：スクリプトを止める要求を出す（DESIGN.md §10.10）。2 回目はすぐ終える */
static void on_sigint(int sig)
{
    (void)sig;
    if (g_sigint != 0) {
        _Exit(130);
    }
    g_sigint = 1;
    pps_request_stop(&vm);
}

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

/* トラップの位置と呼び出し元（spec/debug.md §2）。d が NULL なら pc だけ */
static void print_backtrace(const ppd *d)
{
    char where[512];
    uint16_t depth = pps_trap_depth(&vm);
    uint16_t lv;
    if (d != NULL && depth > 0u) {
        ppd_describe(d, pps_trap_pc(&vm), where, sizeof(where));
        fprintf(stderr, "  at %s\n", where);
    }
    for (lv = 1; lv < depth; lv++) {
        ppd_describe(d, pps_trap_caller_pc(&vm, lv), where, sizeof(where));
        fprintf(stderr, "  called from %s\n", where);
    }
}

/* .ppd を読む。explicit でなければ（module の隣を探したなら）、ファイルがないときは黙って NULL */
static ppd *open_ppd(const char *path, int explicit_path, const uint8_t *mod, uint32_t size)
{
    const char *why;
    ppd *d;
    FILE *f;
    if (!explicit_path) {
        f = fopen(path, "r");
        if (f == NULL) {
            return NULL;
        }
        fclose(f);
    }
    d = ppd_load(path, mod, size, &why);
    if (d == NULL) {
        fprintf(stderr, "warning: %s: %s\n", path, why);
    }
    return d;
}

/* ファイル全体を読む。モジュールは 4 バイト境界に置く（malloc の戻り値は十分に整列している）。 */
static uint8_t *read_file(const char *path, uint32_t *size)
{
    FILE *f = fopen(path, "rb");
    uint8_t *buf;
    long len;

    if (f == NULL) {
        return NULL;
    }
    if (fseek(f, 0, SEEK_END) != 0 || (len = ftell(f)) < 0 || fseek(f, 0, SEEK_SET) != 0 ||
        (unsigned long)len > 0xFFFFFFFFul) {
        fclose(f);
        return NULL;
    }
    buf = malloc(len > 0 ? (size_t)len : 1u);
    if (buf == NULL || fread(buf, 1, (size_t)len, f) != (size_t)len) {
        free(buf);
        fclose(f);
        return NULL;
    }
    fclose(f);
    *size = (uint32_t)len;
    return buf;
}

/* --pubkey FILE：16 進 64 文字（前後の空白・改行は無視）か、生の 32 バイト。成功で 1 */
static int read_pubkey(const char *path, uint8_t out[32])
{
    uint32_t n = 0;
    uint8_t *raw = read_file(path, &n);
    char hex[65];
    int ok = 0;

    if (raw == NULL) {
        return 0;
    }
    if (n == 32u) {
        memcpy(out, raw, 32);
        ok = 1;
    } else {
        uint32_t a = 0, b = n;
        while (a < b && (raw[a] == ' ' || raw[a] == '\n' || raw[a] == '\r' || raw[a] == '\t')) {
            a++;
        }
        while (b > a && (raw[b - 1u] == ' ' || raw[b - 1u] == '\n' || raw[b - 1u] == '\r' || raw[b - 1u] == '\t')) {
            b--;
        }
        if (b - a == 64u) {
            memcpy(hex, raw + a, 64);
            hex[64] = '\0';
            ok = pps_sign_parse_hex(hex, out);
        }
    }
    free(raw);
    return ok;
}

/* 10進の非負整数を読む。max を超えたら失敗。 */
static int parse_size(const char *s, uint32_t max, uint32_t *out)
{
    unsigned long v;
    char *end;
    if (s == NULL || *s < '0' || *s > '9') {
        return 0;
    }
    v = strtoul(s, &end, 10);
    if (*end != '\0' || v > max) {
        return 0;
    }
    *out = (uint32_t)v;
    return 1;
}

#define MAX_GVARS 8u
#define MAX_TASKS 8u
#define TASK_CELLS 64u

/* --task：export task をラウンドロビンで動かす。すべて終わるか rounds 周で戻る */
static pps_status run_tasks(pps_vm *vm, const char *const *names, unsigned n, uint32_t rounds)
{
    static pps_task tasks[MAX_TASKS];
    static uint32_t locals[MAX_TASKS][TASK_CELLS];
    unsigned k;
    uint32_t r;

    for (k = 0; k < n; k++) {
        int32_t f = pps_find_export(vm, names[k]);
        pps_status st = f < 0 ? PPS_E_BADMOD : pps_task_init(vm, &tasks[k], (uint16_t)f, locals[k], TASK_CELLS);
        if (st != PPS_OK) {
            fprintf(stderr, "task not found: %s\n", names[k]);
            return st;
        }
    }
    for (r = 0; r < rounds; r++) {
        unsigned alive = 0;
        for (k = 0; k < n; k++) {
            pps_status st;
            if (tasks[k].state == PPS_TASK_DONE) {
                continue;
            }
            st = pps_task_run(vm, &tasks[k]);
            if (st != PPS_OK) {
                return st;
            }
            alive += tasks[k].state != PPS_TASK_DONE;
        }
        if (alive == 0u) {
            break;
        }
    }
    return PPS_OK;
}

/* --set NAME=V：export var（§6.2 の pps_find_global）の先頭 4 バイトにリトルエンディアンで書く */
static int set_global(pps_vm *v, const char *arg)
{
    char name[64];
    const char *eq = strchr(arg, '=');
    long long x;
    char *end;
    uint32_t gsize = 0;
    int32_t off;
    uint8_t *p;
    uint32_t u;

    if (eq == NULL || eq == arg || (size_t)(eq - arg) >= sizeof(name)) {
        return 0;
    }
    memcpy(name, arg, (size_t)(eq - arg));
    name[eq - arg] = '\0';
    x = strtoll(eq + 1, &end, 0);
    if (eq[1] == '\0' || *end != '\0' || x < -2147483648LL || x > 4294967295LL) {
        return 0;
    }
    off = pps_find_global(v, name, &gsize);
    p = (gsize >= 4u) ? pps_global_ptr(v, off, 4u) : NULL;
    if (p == NULL) {
        fprintf(stderr, "export var not found or smaller than 4 bytes: %s\n", name);
        return 0;
    }
    u = (uint32_t)x; /* 負数は 2^32 を足した値（定義された変換） */
    p[0] = (uint8_t)(u & 0xFFu);
    p[1] = (uint8_t)((u >> 8) & 0xFFu);
    p[2] = (uint8_t)((u >> 16) & 0xFFu);
    p[3] = (uint8_t)(u >> 24);
    return 1;
}

/* --get NAME：呼び出しの後に export var のバイトを 16 進で表示する（"NAME: 01 02 ..."） */
static int get_global(pps_vm *v, const char *name)
{
    uint32_t gsize = 0, k;
    int32_t off = pps_find_global(v, name, &gsize);
    const uint8_t *p = pps_global_ptr(v, off, gsize);
    if (off < 0 || p == NULL) {
        fprintf(stderr, "export var not found: %s\n", name);
        return 0;
    }
    printf("%s:", name);
    for (k = 0; k < gsize; k++) {
        printf(" %02x", (unsigned)p[k]);
    }
    putchar('\n');
    return 1;
}

int main(int argc, char **argv)
{
    const char *sets[MAX_GVARS];
    const char *gets[MAX_GVARS];
    const char *task_names[MAX_TASKS];
    unsigned n_sets = 0, n_gets = 0, n_tasks = 0, k;
    uint32_t rounds = 100000u;
    pps_config cfg;
    pps_status st;
    uint8_t *mod;
    uint32_t size = 0;
    const char *entry = "main";
    int32_t func;
    uint32_t ret = 0;
    int in_handler = 1; /* イベントのループが ハンドラの外で止まったときだけ 0 */
    uint32_t ram_size = RAM_SIZE;
    uint32_t verify_size = VERIFY_BUF;
    int i = 1;
    const char *ppd_path = NULL;
    char ppd_auto[1024];
    ppd *dbg = NULL;
    const char *pubkey_path = NULL;
    uint8_t pubkey[32];

    if (argc == 2 && strcmp(argv[1], "--features") == 0) {
#ifdef PPS_ENABLE_F32
        fputs("f32 ", stdout);
#endif
#ifdef PPS_TRUSTED_BYTECODE
        fputs("trusted ", stdout);
#endif
#ifdef PPS_RUN_BIND
        fputs("bind ", stdout);
#endif
#ifdef PPS_RUN_HAL
        fputs("hal ", stdout);
#endif
#ifdef PPS_RUN_EVENT
        fputs("event ", stdout);
#endif
#ifdef PPS_RUN_MATH_LIBM
        fputs("libm ", stdout);
#endif
        fputs("vm\n", stdout);
        return 0;
    }
    for (; i + 1 < argc && argv[i][0] == '-' && argv[i][1] == '-'; i += 2) {
        int ok;
        if (strcmp(argv[i], "--ram") == 0) {
            ok = parse_size(argv[i + 1], RAM_MAX, &ram_size);
        } else if (strcmp(argv[i], "--verify-buf") == 0) {
            ok = parse_size(argv[i + 1], VERIFY_BUF, &verify_size);
        } else if (strcmp(argv[i], "--set") == 0 && n_sets < MAX_GVARS) {
            sets[n_sets++] = argv[i + 1];
            ok = 1;
        } else if (strcmp(argv[i], "--pubkey") == 0) {
            pubkey_path = argv[i + 1];
            ok = 1;
        } else if (strcmp(argv[i], "--ppd") == 0) {
            ppd_path = argv[i + 1];
            ok = 1;
        } else if (strcmp(argv[i], "--task") == 0 && n_tasks < MAX_TASKS) {
            task_names[n_tasks++] = argv[i + 1];
            ok = 1;
        } else if (strcmp(argv[i], "--rounds") == 0) {
            ok = parse_size(argv[i + 1], 1000000000u, &rounds);
        } else if (strcmp(argv[i], "--get") == 0 && n_gets < MAX_GVARS) {
            gets[n_gets++] = argv[i + 1];
            ok = 1;
        } else {
            ok = 0;
        }
        if (!ok) {
            fprintf(stderr, "bad option: %s %s\n", argv[i], argv[i + 1]);
            return 2;
        }
    }
    if (argc - i < 1 || argc - i > 2) {
        fprintf(stderr, "usage: %s [--ram N] [--verify-buf N] [--set NAME=V]... [--get NAME]... [--ppd FILE] [--pubkey FILE] <module.ppb|module.ppbs> [export]\n", argv[0]);
        return 2;
    }
    if (argc - i == 2) {
        entry = argv[i + 1];
    }

    mod = read_file(argv[i], &size);
    if (mod == NULL) {
        fprintf(stderr, "%s: cannot read file\n", argv[i]);
        return 2;
    }
    /* 署名つきの入れ物：--pubkey があれば署名を確かめて本体を取り出す（署名のないものは受けない）。
     * なければ入れ物は受けない（鍵なしで署名を無視して走らせない） */
    if (pubkey_path != NULL) {
        const uint8_t *body = NULL;
        size_t body_len = 0;
        int sg;
        if (!read_pubkey(pubkey_path, pubkey)) {
            fprintf(stderr, "%s: bad public key (64 hex digits or 32 raw bytes)\n", pubkey_path);
            free(mod);
            return 2;
        }
        sg = pps_signed_open(mod, size, pubkey, &body, &body_len);
        if (sg != PPS_SIGNED_OK) {
            fprintf(stderr, "%s: %s\n", argv[i],
                    sg == PPS_SIGNED_NOT_SIGNED ? "not signed (--pubkey needs a .ppbs)"
                    : sg == PPS_SIGNED_BAD_FORMAT ? "bad signed container" : "bad signature");
            free(mod);
            return 1;
        }
        memmove(mod, body, body_len);
        size = (uint32_t)body_len;
    } else if (pps_signed_is_container(mod, size)) {
        fprintf(stderr, "%s: signed container; give --pubkey FILE to verify it\n", argv[i]);
        free(mod);
        return 2;
    }
    if (ppd_path != NULL) {
        dbg = open_ppd(ppd_path, 1, mod, size);
    } else {
        size_t n = strlen(argv[i]);
        if (n > 4u && n < sizeof(ppd_auto) && strcmp(argv[i] + n - 4u, ".ppb") == 0) {
            memcpy(ppd_auto, argv[i], n + 1u);
            ppd_auto[n - 1u] = 'd';
            dbg = open_ppd(ppd_auto, 0, mod, size);
        }
    }

    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = stack;               cfg.stack_cells = STACK_CELLS;
    cfg.frames = frames;             cfg.max_frames = MAX_FRAMES;
    cfg.ram = (uint8_t *)ram;                 cfg.ram_size = ram_size;
    cfg.natives = pps_posix_natives(&cfg.n_natives);
    cfg.natives_sorted = 1;
    if (cfg.natives == NULL) {
        ppd_free(dbg);
        free(mod);
        return 2;
    }
    cfg.native_slots = slots;        cfg.max_slots = MAX_SLOTS;
    cfg.verify_buf = verify_buf;     cfg.verify_buf_size = verify_size;

    st = pps_vm_init(&vm, &cfg);
#ifdef PPS_RUN_EVENT
    pps_posix_events_init(&vm);
#endif
    if (st == PPS_OK) {
        st = pps_load(&vm, mod, size);
    }
    if (st != PPS_OK) {
        fflush(stdout);
        fprintf(stderr, "load failed: %s (pc=%" PRIu32 ")\n", status_name(st), pps_trap_pc(&vm));
        print_backtrace(dbg); /* __init でのトラップなら深さが 1 以上 */
        ppd_free(dbg);
        free(mod);
        return 1;
    }

    for (k = 0; k < n_sets; k++) {
        if (!set_global(&vm, sets[k])) {
            fprintf(stderr, "bad --set: %s\n", sets[k]);
            ppd_free(dbg);
            free(mod);
            return 2;
        }
    }
    func = pps_find_export(&vm, entry);
    if (func < 0 && n_tasks == 0u) {
        fprintf(stderr, "export not found: %s\n", entry);
        ppd_free(dbg);
        free(mod);
        return 1;
    }
    signal(SIGINT, on_sigint);
    st = func < 0 ? PPS_OK : pps_call(&vm, (uint16_t)func, NULL, 0, &ret, 1);
    if (st == PPS_OK && n_tasks > 0u) {
        st = run_tasks(&vm, task_names, n_tasks, rounds);
    }
#ifdef PPS_RUN_EVENT
    if (st == PPS_OK && pps_event_active() != 0u) {
        /* main が戻った後は、登録したハンドラをイベントのループが呼ぶ（DESIGN.md §10.11） */
        st = pps_event_loop(&vm, &in_handler);
    }
#endif
    signal(SIGINT, SIG_DFL);
    fflush(stdout);
    if (st != PPS_OK) {
        if (in_handler || st != PPS_E_STOPPED) {
            fprintf(stderr, "trap: %s at pc=%" PRIu32, status_name(st), pps_trap_pc(&vm));
            if (st == PPS_E_TRAP) {
                fprintf(stderr, " arg=%u", (unsigned)pps_trap_arg(&vm));
            }
            fputc('\n', stderr);
            print_backtrace(dbg);
        } else {
            fputs("trap: STOPPED (event loop)\n", stderr); /* ハンドラの外で止めた：位置はない */
        }
        ppd_free(dbg);
        free(mod);
        return (st == PPS_E_STOPPED && g_sigint != 0) ? 130 : 1; /* Ctrl-C で止めたときは 130 */
    }
    for (k = 0; k < n_gets; k++) {
        if (!get_global(&vm, gets[k])) {
            ppd_free(dbg);
            free(mod);
            return 1;
        }
    }
    ppd_free(dbg);
    free(mod);
    return 0;
}
