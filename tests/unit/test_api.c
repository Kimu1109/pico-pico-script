/*
 * test_api.c — P0 の健全性テスト
 *   - opcode 表（X-macro）の個数・番号の重複・範囲
 *   - ts_fnv1a の既知の値
 *   - ts_vm_init の設定検査、ロード前の API の振る舞い
 */
#include <stdio.h>
#include <string.h>

#include "ts_vm.h"

static int failures;

#define CHECK(cond)                                                         \
    do {                                                                    \
        if (!(cond)) {                                                      \
            fprintf(stderr, "%s:%d: CHECK failed: %s\n", __FILE__, __LINE__, \
                    #cond);                                                 \
            failures++;                                                     \
        }                                                                   \
    } while (0)

#define COUNT(name, code, opd, pops, pushes) +1
#define CODE(name, code, opd, pops, pushes) code,

static void test_opcodes(void)
{
    static const int core[] = { TS_OPCODES_CORE(CODE) };
    static const int f32[] = { TS_OPCODES_F32(CODE) };
    unsigned char seen[256];
    size_t i;

    /* spec/bytecode.md §1：コア 76 個、f32 10 個 */
    CHECK((0 TS_OPCODES_CORE(COUNT)) == 76);
    CHECK((0 TS_OPCODES_F32(COUNT)) == 10);

    memset(seen, 0, sizeof(seen));
    for (i = 0; i < sizeof(core) / sizeof(core[0]); i++) {
        CHECK(core[i] >= 0x00 && core[i] <= 0x5F);
        CHECK(!seen[core[i]]);
        seen[core[i]] = 1;
    }
    for (i = 0; i < sizeof(f32) / sizeof(f32[0]); i++) {
        CHECK(f32[i] >= 0x60 && f32[i] <= 0x6F);
        CHECK(!seen[f32[i]]);
        seen[f32[i]] = 1;
    }
    CHECK(!seen[0x70]); /* SUSPEND は予約 */

    CHECK(ts_operand_len(TS_OPD_NONE) == 0);
    CHECK(ts_operand_len(TS_OPD_I32) == 4);
    CHECK(ts_operand_len(TS_OPD_U8_I8) == 2);
    CHECK(ts_operand_len(TS_OPD_REL8) == 1);
}

static void test_fnv1a(void)
{
    CHECK(ts_fnv1a("") == 0x811C9DC5u);
    CHECK(ts_fnv1a("a") == 0xE40C292Cu);
    CHECK(ts_fnv1a("foobar") == 0xBF9CF968u);
}

static void test_init(void)
{
    static uint32_t stack[16];
    static uint8_t frames[4 * TS_FRAME_SIZE];
    static uint8_t verify_buf[64];
    ts_vm vm;
    ts_config cfg;

    memset(&cfg, 0, sizeof(cfg));
    CHECK(ts_vm_init(&vm, &cfg) == TS_E_BADMOD); /* スタックがない */

    cfg.stack = stack;           cfg.stack_cells = 16;
    cfg.frames = frames;         cfg.max_frames = 4;
    cfg.verify_buf = verify_buf; cfg.verify_buf_size = sizeof(verify_buf);
    CHECK(ts_vm_init(&vm, &cfg) == TS_OK);

    cfg.ram_size = 16; /* ram が NULL なのにサイズがある */
    CHECK(ts_vm_init(&vm, &cfg) == TS_E_BADMOD);
    cfg.ram_size = 0;
    CHECK(ts_vm_init(&vm, &cfg) == TS_OK);

    /* ロード前 */
    CHECK(ts_find_export(&vm, "main") == -1);
    CHECK(ts_call(&vm, 0, NULL, 0, NULL) == TS_E_BADMOD);
    CHECK(ts_rom_str(&vm, TS_REF_ROM, NULL) == NULL);
    CHECK(ts_trap_pc(&vm) == 0);
    CHECK(ts_trap_arg(&vm) == 0);
}

int main(void)
{
    test_opcodes();
    test_fnv1a();
    test_init();
    if (failures != 0) {
        fprintf(stderr, "%d check(s) failed\n", failures);
        return 1;
    }
    printf("ok\n");
    return 0;
}
