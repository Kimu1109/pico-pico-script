/*
 * pps_run — PC 上で .ppb を実行するテスト用ホスト
 *
 *   pps_run [options] <module.ppb> [export]     export を省略すると "main" を呼ぶ
 *     --ram N          RAM 領域を N バイトにする（既定 64KB、最大も 64KB）
 *     --verify-buf N   検証用の作業領域を N バイトにする（既定 64KB、最大も 64KB）
 *   pps_run --features                VM のビルド構成を表示する（例："f32 vm"）
 *
 * 終了コード：0 = 正常終了、1 = ロード失敗またはトラップ、2 = 使い方の誤り・入出力エラー
 */
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "natives.h"
#include "pps_vm.h"

#define STACK_CELLS  1024u
#define MAX_FRAMES   64u
#define RAM_SIZE     (64u * 1024u)
#define MAX_SLOTS    256u
#define VERIFY_BUF   (64u * 1024u)

static uint32_t     stack[STACK_CELLS];
static uint8_t      frames[MAX_FRAMES * PPS_FRAME_SIZE];
static uint8_t      ram[RAM_SIZE];
static pps_native_fn slots[MAX_SLOTS];
static uint8_t      verify_buf[VERIFY_BUF];
static pps_vm        vm;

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
    }
    return "?";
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

int main(int argc, char **argv)
{
    pps_config cfg;
    pps_status st;
    uint8_t *mod;
    uint32_t size = 0;
    const char *entry = "main";
    int32_t func;
    uint32_t ret = 0;
    uint32_t ram_size = RAM_SIZE;
    uint32_t verify_size = VERIFY_BUF;
    int i = 1;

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
        fputs("vm\n", stdout);
        return 0;
    }
    for (; i + 1 < argc && argv[i][0] == '-' && argv[i][1] == '-'; i += 2) {
        int ok;
        if (strcmp(argv[i], "--ram") == 0) {
            ok = parse_size(argv[i + 1], RAM_SIZE, &ram_size);
        } else if (strcmp(argv[i], "--verify-buf") == 0) {
            ok = parse_size(argv[i + 1], VERIFY_BUF, &verify_size);
        } else {
            ok = 0;
        }
        if (!ok) {
            fprintf(stderr, "bad option: %s %s\n", argv[i], argv[i + 1]);
            return 2;
        }
    }
    if (argc - i < 1 || argc - i > 2) {
        fprintf(stderr, "usage: %s [--ram N] [--verify-buf N] <module.ppb> [export]\n", argv[0]);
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

    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = stack;               cfg.stack_cells = STACK_CELLS;
    cfg.frames = frames;             cfg.max_frames = MAX_FRAMES;
    cfg.ram = ram;                   cfg.ram_size = ram_size;
    cfg.natives = pps_posix_natives(&cfg.n_natives);
    cfg.natives_sorted = 1;
    if (cfg.natives == NULL) {
        free(mod);
        return 2;
    }
    cfg.native_slots = slots;        cfg.max_slots = MAX_SLOTS;
    cfg.verify_buf = verify_buf;     cfg.verify_buf_size = verify_size;

    st = pps_vm_init(&vm, &cfg);
    if (st == PPS_OK) {
        st = pps_load(&vm, mod, size);
    }
    if (st != PPS_OK) {
        fflush(stdout);
        fprintf(stderr, "load failed: %s (pc=%" PRIu32 ")\n", status_name(st), pps_trap_pc(&vm));
        free(mod);
        return 1;
    }

    func = pps_find_export(&vm, entry);
    if (func < 0) {
        fprintf(stderr, "export not found: %s\n", entry);
        free(mod);
        return 1;
    }
    st = pps_call(&vm, (uint16_t)func, NULL, 0, &ret);
    fflush(stdout);
    if (st != PPS_OK) {
        fprintf(stderr, "trap: %s at pc=%" PRIu32, status_name(st), pps_trap_pc(&vm));
        if (st == PPS_E_TRAP) {
            fprintf(stderr, " arg=%u", (unsigned)pps_trap_arg(&vm));
        }
        fputc('\n', stderr);
        free(mod);
        return 1;
    }
    free(mod);
    return 0;
}
