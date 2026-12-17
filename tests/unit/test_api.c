/*
 * test_api.c — P0 の健全性テスト
 *   - opcode 表（X-macro）の個数・番号の重複・範囲
 *   - pps_fnv1a の既知の値
 *   - pps_vm_init の設定検査、ロード前の API の振る舞い
 *   - ネイティブの登録表：natives_sorted の検査、二分探索、sig の照合（DESIGN.md §6.1）
 */
#include <stdio.h>
#include <string.h>

#include "pps_bind.h"
#include "pps_vm.h"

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
    static const int core[] = { PPS_OPCODES_CORE(CODE) };
    static const int f32[] = { PPS_OPCODES_F32(CODE) };
    unsigned char seen[256];
    size_t i;

    /* spec/bytecode.md §1：コア 87 個、f32 10 個 */
    CHECK((0 PPS_OPCODES_CORE(COUNT)) == 87);
    CHECK((0 PPS_OPCODES_F32(COUNT)) == 10);

    memset(seen, 0, sizeof(seen));
    for (i = 0; i < sizeof(core) / sizeof(core[0]); i++) {
        /* 0x6_ は f32、0x7_ は予約（コルーチン）。0x80 以降はスーパー命令 */
        CHECK((core[i] >= 0x00 && core[i] <= 0x5F) || (core[i] >= 0x80 && core[i] <= 0xFF));
        CHECK(!seen[core[i]]);
        seen[core[i]] = 1;
    }
    for (i = 0; i < sizeof(f32) / sizeof(f32[0]); i++) {
        CHECK(f32[i] >= 0x60 && f32[i] <= 0x6F);
        CHECK(!seen[f32[i]]);
        seen[f32[i]] = 1;
    }
    CHECK(!seen[0x70]); /* SUSPEND は予約 */

    CHECK(pps_operand_len(PPS_OPD_NONE) == 0);
    CHECK(pps_operand_len(PPS_OPD_I32) == 4);
    CHECK(pps_operand_len(PPS_OPD_U8_I8) == 2);
    CHECK(pps_operand_len(PPS_OPD_U8_U8) == 2);
    CHECK(pps_operand_len(PPS_OPD_REL8) == 1);
}

static void test_fnv1a(void)
{
    CHECK(pps_fnv1a("") == 0x811C9DC5u);
    CHECK(pps_fnv1a("a") == 0xE40C292Cu);
    CHECK(pps_fnv1a("foobar") == 0xBF9CF968u);
}

static void test_init(void)
{
    static uint32_t stack[16];
    static uint8_t frames[4 * PPS_FRAME_SIZE];
    static uint8_t verify_buf[64];
    pps_vm vm;
    pps_config cfg;

    memset(&cfg, 0, sizeof(cfg));
    CHECK(pps_vm_init(&vm, &cfg) == PPS_E_BADMOD); /* スタックがない */

    cfg.stack = stack;           cfg.stack_cells = 16;
    cfg.frames = frames;         cfg.max_frames = 4;
    cfg.verify_buf = verify_buf; cfg.verify_buf_size = sizeof(verify_buf);
    CHECK(pps_vm_init(&vm, &cfg) == PPS_OK);

    cfg.ram_size = 16; /* ram が NULL なのにサイズがある */
    CHECK(pps_vm_init(&vm, &cfg) == PPS_E_BADMOD);
    cfg.ram_size = 0;
    CHECK(pps_vm_init(&vm, &cfg) == PPS_OK);

    /* ロード前 */
    CHECK(pps_find_export(&vm, "main") == -1);
    CHECK(pps_call(&vm, 0, NULL, 0, NULL) == PPS_E_BADMOD);
    CHECK(pps_rom_str(&vm, PPS_REF_ROM, NULL) == NULL);
    CHECK(pps_trap_pc(&vm) == 0);
    CHECK(pps_trap_arg(&vm) == 0);
}

static pps_status n_dummy(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)args;
    (void)ret;
    return PPS_OK;
}

static void put32(uint8_t *p, uint32_t v)
{
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
    p[2] = (uint8_t)(v >> 16);
    p[3] = (uint8_t)(v >> 24);
}

/* ネイティブ1つ（引数1・戻り値0）を使い、RET だけの __init を持つモジュール */
static void make_module(uint8_t *m, uint32_t hash, uint16_t sig)
{
    memset(m, 0, 41);
    memcpy(m, "PPB0", 4);
    m[8] = 1;      /* n_funcs */
    m[10] = 1;     /* n_natives */
    m[20] = 1;     /* code_size */
    put32(m + 24, hash);
    m[28] = 1;     /* n_args */
    m[29] = 0;     /* n_ret */
    m[30] = (uint8_t)sig;
    m[31] = (uint8_t)(sig >> 8);
    /* 関数表 m[32..39] は 0（code_off 0、引数・ローカル・max_stack・戻り値 0） */
    m[40] = PPS_OP_RET;
}

static void test_sig(void)
{
    /* tools/src/module.rs の sig と同じ値（Rust と C の実装の一致） */
    static const uint8_t a[] = { PPS_T_VOID, PPS_T_I32 };
    static const uint8_t b[] = { PPS_T_I32, PPS_T_I32, PPS_T_I32 };
    static const uint8_t c[] = { PPS_T_VOID, PPS_T_BOOL };
    CHECK(pps_sig(a, 2) == 0x852Du);
    CHECK(pps_sig(b, 3) == 0xC283u);
    CHECK(pps_sig(c, 2) == 0x864Cu);
    /* 変換ヘルパー */
    CHECK(pps_arg_i32(0xFFFFFFFFu) == -1);
    CHECK(pps_arg_i32(0x80000000u) == INT32_MIN);
    CHECK(pps_arg_i32(0x7FFFFFFFu) == INT32_MAX);
    CHECK(pps_arg_i8(0xFFFFFF80u) == -128);
    CHECK(pps_ret_i16(-2) == 0xFFFFFFFEu);
    CHECK(pps_arg_f32(pps_ret_f32(1.5f)) == 1.5f);
}

static void test_natives(void)
{
    static uint32_t stack[16];
    static uint8_t frames[4 * PPS_FRAME_SIZE];
    static uint8_t verify_buf[64];
    static pps_native_fn slots[4];
    pps_native_def defs[3];
    uint8_t mod[41];
    pps_vm vm;
    pps_config cfg;
    int i;

    memset(defs, 0, sizeof(defs));
    for (i = 0; i < 3; i++) {
        defs[i].name_hash = 100u * (uint32_t)(i + 1); /* 100, 200, 300 */
        defs[i].n_args = 1;
        defs[i].sig = (uint16_t)(0x1000 + i);
        defs[i].fn = n_dummy;
    }
    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = stack;           cfg.stack_cells = 16;
    cfg.frames = frames;         cfg.max_frames = 4;
    cfg.verify_buf = verify_buf; cfg.verify_buf_size = sizeof(verify_buf);
    cfg.native_slots = slots;    cfg.max_slots = 4;
    cfg.natives = defs;          cfg.n_natives = 3;

    /* 並び順の検査 */
    cfg.natives_sorted = 1;
    CHECK(pps_vm_init(&vm, &cfg) == PPS_OK);
    cfg.natives_sorted = 2;
    CHECK(pps_vm_init(&vm, &cfg) == PPS_E_BADMOD);
    defs[2].name_hash = 150u; /* 100, 200, 150：昇順でない */
    cfg.natives_sorted = 1;
    CHECK(pps_vm_init(&vm, &cfg) == PPS_E_BADMOD);
    defs[2].name_hash = 200u; /* 重複 */
    CHECK(pps_vm_init(&vm, &cfg) == PPS_E_BADMOD);
    cfg.natives_sorted = 0;   /* 線形探索なら並び順は問わない */
    CHECK(pps_vm_init(&vm, &cfg) == PPS_OK);
    defs[2].name_hash = 300u;

    /* 二分探索（先頭・中央・末尾・なし）と線形探索で同じ結果になる */
    for (i = 0; i < 2; i++) {
        cfg.natives_sorted = (uint8_t)i;
        CHECK(pps_vm_init(&vm, &cfg) == PPS_OK);
        make_module(mod, 100u, 0x1000);
        CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_OK);
        make_module(mod, 200u, 0x1001);
        CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_OK);
        make_module(mod, 300u, 0x1002);
        CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_OK);
        make_module(mod, 250u, 0);
        CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_E_BADMOD);
        make_module(mod, 50u, 0);
        CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_E_BADMOD);
        make_module(mod, 400u, 0);
        CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_E_BADMOD);
    }

    /* sig の照合：一致・どちらかが 0 なら通り、食い違えば拒否 */
    cfg.natives_sorted = 1;
    CHECK(pps_vm_init(&vm, &cfg) == PPS_OK);
    make_module(mod, 200u, 0x1002);
    CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_E_BADMOD);
    make_module(mod, 200u, 0);
    CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_OK);
    defs[1].sig = 0;
    CHECK(pps_vm_init(&vm, &cfg) == PPS_OK);
    make_module(mod, 200u, 0x1234);
    CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_OK);
}

int main(void)
{
    test_opcodes();
    test_fnv1a();
    test_init();
    test_sig();
    test_natives();
    if (failures != 0) {
        fprintf(stderr, "%d check(s) failed\n", failures);
        return 1;
    }
    printf("ok\n");
    return 0;
}
