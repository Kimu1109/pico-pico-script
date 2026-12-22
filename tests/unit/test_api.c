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

    /* spec/bytecode.md §1：コア 90 個（YIELD を含む）、f32 10 個 */
    CHECK((0 PPS_OPCODES_CORE(COUNT)) == 92);
    CHECK((0 PPS_OPCODES_F32(COUNT)) == 10);

    memset(seen, 0, sizeof(seen));
    for (i = 0; i < sizeof(core) / sizeof(core[0]); i++) {
        /* 0x6_ は f32、0x70 は YIELD。0x80 以降はスーパー命令 */
        CHECK((core[i] >= 0x00 && core[i] <= 0x5F) || core[i] == 0x70 || (core[i] >= 0x80 && core[i] <= 0xFF));
        CHECK(!seen[core[i]]);
        seen[core[i]] = 1;
    }
    for (i = 0; i < sizeof(f32) / sizeof(f32[0]); i++) {
        CHECK(f32[i] >= 0x60 && f32[i] <= 0x6F);
        CHECK(!seen[f32[i]]);
        seen[f32[i]] = 1;
    }
    CHECK(seen[0x70]);  /* YIELD（task の切り替え） */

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
    CHECK(pps_call(&vm, 0, NULL, 0, NULL, 0) == PPS_E_BADMOD);
    CHECK(pps_mem_ro(&vm, PPS_REF_ROM, 0u) == NULL);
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

/* ヘッダ（spec/bytecode.md §6、32 バイト）。m は 0 で埋めてあること */
static void put_header(uint8_t *m, uint32_t n_funcs, uint32_t n_natives, uint32_t n_exports, uint32_t n_gexports,
                       uint32_t globals_size, uint32_t rom_size, uint32_t code_size)
{
    memcpy(m, "PPB0", 4);
    m[4] = 3;      /* version */
    m[8] = (uint8_t)n_funcs;
    m[10] = (uint8_t)n_natives;
    m[12] = (uint8_t)n_exports;
    m[14] = (uint8_t)n_gexports;
    put32(m + 16, globals_size);
    put32(m + 20, rom_size);
    put32(m + 24, code_size);
}

#define MOD_NATIVE_SIZE (32 + 8 + 12 + 1)

/* ネイティブ1つ（引数1・戻り値0）を使い、RET だけの __init を持つモジュール */
static void make_module(uint8_t *m, uint32_t hash, uint16_t sig)
{
    memset(m, 0, MOD_NATIVE_SIZE);
    put_header(m, 1u, 1u, 0u, 0u, 0u, 0u, 1u);
    put32(m + 32, hash);
    m[36] = 1;     /* n_args */
    m[37] = 0;     /* n_ret */
    m[38] = (uint8_t)sig;
    m[39] = (uint8_t)(sig >> 8);
    /* 関数表 m[40..51] は 0（code_off 0、引数・ローカル・max_stack・戻り値・frame_size 0） */
    m[52] = PPS_OP_RET;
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
    uint8_t mod[MOD_NATIVE_SIZE];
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

/* §6.2 の API：export var をホストから読み書きする。pps_mem_ro・pps_mem_rw の範囲 */
static void test_globals(void)
{
    static uint32_t stack[16];
    static uint8_t frames[4 * PPS_FRAME_SIZE];
    static uint8_t verify_buf[64];
    static uint8_t ram[32];
    /* ヘッダ 32、エクスポート 1（8）、グローバルのエクスポート 2（12）、関数 2（12）、ROM 4、コード 10 */
    static uint8_t m[32 + 8 + 24 + 24 + 4 + 10];
    uint8_t *e = m + 32, *g = m + 40, *f = m + 64, *rom = m + 88, *code = m + 92;
    pps_vm vm;
    pps_config cfg;
    uint32_t size = 0;
    uint32_t r = 0;
    int32_t off;
    uint8_t *p;

    memset(m, 0, sizeof(m));
    put_header(m, 2u, 0u, 1u, 2u, 8u, 4u, 10u);
    put32(e, pps_fnv1a("get"));
    e[4] = 1;                      /* func 1 */
    put32(g, pps_fnv1a("speed"));
    put32(g + 4, 0u); put32(g + 8, 4u);   /* off 0, size 4 */
    put32(g + 12, pps_fnv1a("buf"));
    put32(g + 16, 4u); put32(g + 20, 4u); /* off 4, size 4 */
    f[6] = 1;                      /* 関数0（__init）：max_stack 1 */
    f[12] = 6; f[18] = 1; f[19] = 1; /* 関数1（get）：code_off 6、max_stack 1、戻り値 1 */
    rom[0] = 0xAB;
    code[0] = PPS_OP_PUSH_I8; code[1] = 100;      /* __init：speed = 100 */
    code[2] = PPS_OP_STG; code[3] = 0; code[4] = 0;
    code[5] = PPS_OP_RET;
    code[6] = PPS_OP_LDG; code[7] = 0; code[8] = 0; /* get：return speed */
    code[9] = PPS_OP_RET1;

    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = stack;           cfg.stack_cells = 16;
    cfg.frames = frames;         cfg.max_frames = 4;
    cfg.verify_buf = verify_buf; cfg.verify_buf_size = sizeof(verify_buf);
    cfg.ram = ram;               cfg.ram_size = sizeof(ram);
    CHECK(pps_vm_init(&vm, &cfg) == PPS_OK);
    CHECK(pps_find_global(&vm, "speed", &size) == -1); /* ロード前 */
    CHECK(pps_mem_ro(&vm, 0u, 4u) == NULL);
    CHECK(pps_load(&vm, m, sizeof(m)) == PPS_OK);

    /* 名前で引いて読み書きする */
    off = pps_find_global(&vm, "speed", &size);
    CHECK(off == 0 && size == 4u);
    p = pps_global_ptr(&vm, off, size);
    CHECK(p != NULL && p[0] == 100u);
    p[0] = 7u;
    CHECK(pps_call(&vm, 1u, NULL, 0u, &r, 1u) == PPS_OK && r == 7u);
    CHECK(pps_find_global(&vm, "buf", NULL) == 4);
    CHECK(pps_find_global(&vm, "nope", &size) == -1);
    CHECK(pps_global_ptr(&vm, -1, 4u) == NULL);
    CHECK(pps_global_ptr(&vm, 30, 4u) == NULL);      /* RAM 領域の外 */

    /* pps_mem_ro は ROM も読める。pps_mem_rw は ROM を拒否する */
    CHECK(pps_mem_ro(&vm, PPS_REF_ROM, 4u) != NULL && pps_mem_ro(&vm, PPS_REF_ROM, 1u)[0] == 0xABu);
    CHECK(pps_mem_ro(&vm, PPS_REF_ROM, 5u) == NULL);
    CHECK(pps_mem_ro(&vm, PPS_REF_ROM | 4u, 1u) == NULL);
    CHECK(pps_mem_rw(&vm, PPS_REF_ROM, 1u) == NULL);
    CHECK(pps_mem_rw(&vm, 28u, 4u) == ram + 28);
    CHECK(pps_mem_rw(&vm, 29u, 4u) == NULL);
    CHECK(pps_mem_ro(&vm, 0xFFFFFFFFu, 2u) == NULL);

    /* off + size が globals_size を超えるグローバルのエクスポートは拒否する（u32 の和があふれる値も） */
    g[20] = 5;
    CHECK(pps_load(&vm, m, sizeof(m)) == PPS_E_BADMOD);
    put32(g + 16, 0xFFFFFFFCu); put32(g + 20, 8u);
    CHECK(pps_load(&vm, m, sizeof(m)) == PPS_E_BADMOD);
    put32(g + 16, 4u); put32(g + 20, 4u);
    m[4] = 2;      /* version 2 は拒否する */
    CHECK(pps_load(&vm, m, sizeof(m)) == PPS_E_BADMOD);
    m[4] = 3;
    m[28] = 1;     /* reserved は 0 */
    CHECK(pps_load(&vm, m, sizeof(m)) == PPS_E_BADMOD);
    m[28] = 0;
    CHECK(pps_load(&vm, m, sizeof(m)) == PPS_OK);
}

/* バックトレース（spec/debug.md §2）：トラップで深さが残り、成功した呼び出しで 0 に戻る */
static void test_backtrace(void)
{
    static uint32_t stack[16];
    static uint8_t frames[4 * PPS_FRAME_SIZE];
    static uint8_t verify_buf[64];
    static pps_native_fn slots[1];
    /* 関数 0 = __init（RET）、1 = CALL 2; RET、2 = 1 / 0（DIV0） */
    static const uint8_t code[] = {
        PPS_OP_RET,
        PPS_OP_CALL, 2, 0, PPS_OP_RET,
        PPS_OP_PUSH_1, PPS_OP_PUSH_0, PPS_OP_DIV_S, PPS_OP_DROP, PPS_OP_RET,
    };
    uint8_t mod[32 + 3 * 12 + sizeof(code)];
    pps_vm vm;
    pps_config cfg;

    memset(mod, 0, sizeof(mod));
    put_header(mod, 3u, 0u, 0u, 0u, 0u, 0u, sizeof(code));
    put32(mod + 44, 1u);           /* 関数 1：code_off 1、max_stack 0 */
    put32(mod + 56, 5u);           /* 関数 2：code_off 5、max_stack 2 */
    mod[62] = 2;
    memcpy(mod + 68, code, sizeof(code));

    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = stack;           cfg.stack_cells = 16;
    cfg.frames = frames;         cfg.max_frames = 4;
    cfg.verify_buf = verify_buf; cfg.verify_buf_size = sizeof(verify_buf);
    cfg.native_slots = slots;    cfg.max_slots = 1;
    CHECK(pps_vm_init(&vm, &cfg) == PPS_OK);
    CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_OK);
    CHECK(pps_trap_depth(&vm) == 0u);

    CHECK(pps_call(&vm, 1, NULL, 0, NULL, 0) == PPS_E_DIV0);
    CHECK(pps_trap_pc(&vm) == 7u);
    CHECK(pps_trap_depth(&vm) == 2u);
    CHECK(pps_trap_caller_pc(&vm, 0) == PPS_NO_PC);
    CHECK(pps_trap_caller_pc(&vm, 1) == 1u); /* CALL 2 の位置 */
    CHECK(pps_trap_caller_pc(&vm, 2) == PPS_NO_PC);

    CHECK(pps_call(&vm, 2, NULL, 0, NULL, 0) == PPS_E_DIV0);
    CHECK(pps_trap_depth(&vm) == 1u);
    CHECK(pps_trap_caller_pc(&vm, 1) == PPS_NO_PC);

    CHECK(pps_call(&vm, 0, NULL, 0, NULL, 0) == PPS_OK);
    CHECK(pps_trap_depth(&vm) == 0u);
}

/* 止める要求（DESIGN.md §10.10）：pps_call の外で出した要求は残り、次の pps_call の最初の確かめる地点で止まる */
static void test_stop(void)
{
    static uint32_t stack[16];
    static uint8_t frames[4 * PPS_FRAME_SIZE];
    static uint8_t verify_buf[64];
    /* 関数 0 = __init（RET）、1 = 無限ループ（JMP_S 自身）、2 = CALL 3; RET、3 = RET */
    static const uint8_t code[] = {
        PPS_OP_RET,
        PPS_OP_JMP_S, 0xFE,
        PPS_OP_CALL, 3, 0, PPS_OP_RET,
        PPS_OP_RET,
    };
    uint8_t mod[32 + 4 * 12 + sizeof(code)];
    pps_vm vm;
    pps_config cfg;

    memset(mod, 0, sizeof(mod));
    put_header(mod, 4u, 0u, 0u, 0u, 0u, 0u, sizeof(code));
    put32(mod + 44, 1u);           /* 関数 1：code_off 1 */
    put32(mod + 56, 3u);           /* 関数 2：code_off 3 */
    put32(mod + 68, 7u);           /* 関数 3：code_off 7 */
    memcpy(mod + 80, code, sizeof(code));

    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = stack;           cfg.stack_cells = 16;
    cfg.frames = frames;         cfg.max_frames = 4;
    cfg.verify_buf = verify_buf; cfg.verify_buf_size = sizeof(verify_buf);
    CHECK(pps_vm_init(&vm, &cfg) == PPS_OK);
    CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_OK);
    CHECK(!pps_stop_requested(&vm));

    /* 要求が出ていなければ CALL は通る */
    CHECK(pps_call(&vm, 2, NULL, 0, NULL, 0) == PPS_OK);

    /* pps_call の外で出した要求：無限ループが最初の後ろへの分岐で止まる。要求は消える */
    pps_request_stop(&vm);
    CHECK(pps_stop_requested(&vm));
    CHECK(pps_call(&vm, 1, NULL, 0, NULL, 0) == PPS_E_STOPPED);
    CHECK(pps_trap_pc(&vm) == 1u);
    CHECK(pps_trap_depth(&vm) == 1u);
    CHECK(!pps_stop_requested(&vm));

    /* CALL の入口でも止まる（呼び出し先は実行されない）。止まったあとも続けて呼べる */
    pps_request_stop(&vm);
    CHECK(pps_call(&vm, 2, NULL, 0, NULL, 0) == PPS_E_STOPPED);
    CHECK(pps_trap_pc(&vm) == 3u);
    CHECK(pps_call(&vm, 2, NULL, 0, NULL, 0) == PPS_OK);

    /* pps_load は古い要求を捨てる */
    pps_request_stop(&vm);
    CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_OK);
    CHECK(!pps_stop_requested(&vm));
    CHECK(pps_call(&vm, 2, NULL, 0, NULL, 0) == PPS_OK);
}

/* pps_call が 2 セルの戻り値（RET2、DESIGN.md §4.8）を ret[0]・ret[1] に書く */
static void test_ret2(void)
{
    static uint32_t stack[16];
    static uint8_t frames[4 * PPS_FRAME_SIZE];
    static uint8_t verify_buf[64];
    /* 関数 0 = __init（RET）、1 = (x) -> (x, x + 1) */
    static const uint8_t code[] = {
        PPS_OP_RET,
        PPS_OP_LDL0, PPS_OP_LDL0, PPS_OP_ADDI8, 1, PPS_OP_RET2,
    };
    uint8_t mod[32 + 2 * 12 + sizeof(code)];
    pps_vm vm;
    pps_config cfg;
    uint32_t arg = 41u, r[2] = { 0u, 0u };

    memset(mod, 0, sizeof(mod));
    put_header(mod, 2u, 0u, 0u, 0u, 0u, 0u, sizeof(code));
    put32(mod + 44, 1u);           /* 関数 1：code_off 1、引数 1、ローカル 1、max_stack 2、n_ret 2 */
    mod[48] = 1; mod[49] = 1; mod[50] = 2; mod[51] = 2;
    memcpy(mod + 56, code, sizeof(code));

    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = stack;           cfg.stack_cells = 16;
    cfg.frames = frames;         cfg.max_frames = 4;
    cfg.verify_buf = verify_buf; cfg.verify_buf_size = sizeof(verify_buf);
    CHECK(pps_vm_init(&vm, &cfg) == PPS_OK);
    CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_OK);
    CHECK(pps_call(&vm, 1, &arg, 1, r, 2) == PPS_OK && r[0] == 41u && r[1] == 42u);
    CHECK(pps_call(&vm, 1, &arg, 1, NULL, 2) == PPS_OK);
    /* n_ret は ret の大きさ：1 なら先頭だけを書き、後ろは触らない */
    r[0] = 0u; r[1] = 99u;
    CHECK(pps_call(&vm, 1, &arg, 1, r, 1) == PPS_OK && r[0] == 41u && r[1] == 99u);
    r[0] = 7u;
    CHECK(pps_call(&vm, 1, &arg, 1, r, 0) == PPS_OK && r[0] == 7u && r[1] == 99u);
    mod[51] = 3;                   /* n_ret は 2 まで */
    CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_E_BADMOD);
    mod[51] = 2;
    mod[54] = 1;                   /* 関数表の reserved は 0 */
    CHECK(pps_load(&vm, mod, sizeof(mod)) == PPS_E_BADMOD);
}

int main(void)
{
    test_opcodes();
    test_fnv1a();
    test_init();
    test_sig();
    test_natives();
    test_globals();
    test_backtrace();
    test_ret2();
    test_stop();
    if (failures != 0) {
        fprintf(stderr, "%d check(s) failed\n", failures);
        return 1;
    }
    printf("ok\n");
    return 0;
}
