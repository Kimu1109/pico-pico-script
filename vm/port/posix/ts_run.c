/*
 * ts_run — PC 上で .tsb を実行するテスト用ホスト
 *
 *   ts_run <module.tsb> [export]     export を省略すると "main" を呼ぶ
 *   ts_run --features                VM のビルド構成を表示する（例："f32 vm"）
 *
 * 終了コード：0 = 正常終了、1 = ロード失敗またはトラップ、2 = 使い方の誤り・入出力エラー
 */
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "natives.h"
#include "ts_vm.h"

#define STACK_CELLS  1024u
#define MAX_FRAMES   64u
#define RAM_SIZE     (64u * 1024u)
#define MAX_SLOTS    256u
#define VERIFY_BUF   (64u * 1024u)

static uint32_t     stack[STACK_CELLS];
static uint8_t      frames[MAX_FRAMES * TS_FRAME_SIZE];
static uint8_t      ram[RAM_SIZE];
static ts_native_fn slots[MAX_SLOTS];
static uint8_t      verify_buf[VERIFY_BUF];
static ts_vm        vm;

static const char *status_name(ts_status s)
{
    switch (s) {
    case TS_OK:       return "OK";
    case TS_E_TRAP:   return "TRAP";
    case TS_E_DIV0:   return "DIV0";
    case TS_E_MEM:    return "MEM";
    case TS_E_BOUNDS: return "BOUNDS";
    case TS_E_OOM:    return "OOM";
    case TS_E_STACK:  return "STACK";
    case TS_E_BADMOD: return "BADMOD";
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

int main(int argc, char **argv)
{
    ts_config cfg;
    ts_status st;
    uint8_t *mod;
    uint32_t size = 0;
    const char *entry = "main";
    int32_t func;
    uint32_t ret = 0;

    if (argc == 2 && strcmp(argv[1], "--features") == 0) {
#ifdef TS_ENABLE_F32
        fputs("f32 ", stdout);
#endif
#ifdef TS_TRUSTED_BYTECODE
        fputs("trusted ", stdout);
#endif
        fputs("vm\n", stdout);
        return 0;
    }
    if (argc < 2 || argc > 3) {
        fprintf(stderr, "usage: %s <module.tsb> [export]\n", argv[0]);
        return 2;
    }
    if (argc == 3) {
        entry = argv[2];
    }

    mod = read_file(argv[1], &size);
    if (mod == NULL) {
        fprintf(stderr, "%s: cannot read file\n", argv[1]);
        return 2;
    }

    cfg.stack = stack;               cfg.stack_cells = STACK_CELLS;
    cfg.frames = frames;             cfg.max_frames = MAX_FRAMES;
    cfg.ram = ram;                   cfg.ram_size = RAM_SIZE;
    cfg.natives = ts_posix_natives(&cfg.n_natives);
    cfg.native_slots = slots;        cfg.max_slots = MAX_SLOTS;
    cfg.verify_buf = verify_buf;     cfg.verify_buf_size = VERIFY_BUF;

    st = ts_vm_init(&vm, &cfg);
    if (st == TS_OK) {
        st = ts_load(&vm, mod, size);
    }
    if (st != TS_OK) {
        fflush(stdout);
        fprintf(stderr, "load failed: %s (pc=%" PRIu32 ")\n", status_name(st), ts_trap_pc(&vm));
        free(mod);
        return 1;
    }

    func = ts_find_export(&vm, entry);
    if (func < 0) {
        fprintf(stderr, "export not found: %s\n", entry);
        free(mod);
        return 1;
    }
    st = ts_call(&vm, (uint16_t)func, NULL, 0, &ret);
    fflush(stdout);
    if (st != TS_OK) {
        fprintf(stderr, "trap: %s at pc=%" PRIu32, status_name(st), ts_trap_pc(&vm));
        if (st == TS_E_TRAP) {
            fprintf(stderr, " arg=%u", (unsigned)ts_trap_arg(&vm));
        }
        fputc('\n', stderr);
        free(mod);
        return 1;
    }
    free(mod);
    return 0;
}
