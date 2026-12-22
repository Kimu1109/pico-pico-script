/*
 * fuzz_load.c — ローダ・検証器・インタプリタのファジング対象（libFuzzer）
 *
 * 入力をモジュールとして pps_load し、通ったら全関数を引数0で呼ぶ。task の関数は pps_task_init・pps_task_run で数回動かす。
 * 検証を通ったモジュールは、どう動いてもホストのメモリを壊してはいけない（DESIGN.md §1）ので、
 * ASan・UBSan で何も検出されないことを確かめる。
 * VM は PPS_STEP_LIMIT 付きでビルドする（無限ループで止まらないように）。
 */
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "pps_vm.h"

static pps_status n_none(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)args;
    (void)ret;
    return PPS_OK;
}

/* str：ref と長さの 2 セル（NUL 終端はない）。len バイトを全部読めること */
static pps_status n_str(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    const uint8_t *s = pps_mem_ro(vm, args[0], args[1]);
    volatile uint8_t sink = 0;
    uint32_t i;
    (void)ret;
    if (s == NULL) {
        return PPS_E_MEM;
    }
    for (i = 0; i < args[1]; i++) {
        sink ^= s[i];
    }
    (void)sink;
    return PPS_OK;
}

static pps_status n_assert(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    return args[0] != 0u ? PPS_OK : PPS_E_TRAP;
}

static pps_status n_add(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = args[0] + args[1];
    return PPS_OK;
}

static pps_status n_sum8(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    uint32_t s = 0;
    int i;
    (void)vm;
    for (i = 0; i < 8; i++) {
        s += args[i];
    }
    *ret = s;
    return PPS_OK;
}

/* pps_call の再入が拒否されること */
static pps_status n_reenter(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)args;
    (void)ret;
    return pps_call(vm, 0, NULL, 0, NULL, 0) == PPS_E_BADMOD ? PPS_OK : PPS_E_TRAP;
}

static pps_native_def natives[] = {
    { "print_i32", 0, 1, 0, 0, n_none },
    { "print_u32", 0, 1, 0, 0, n_none },
    { "print_str", 0, 2, 0, 0, n_str },
    { "assert",    0, 1, 0, 0, n_assert },
    { "test_add",  0, 2, 1, 0, n_add },
    { "sum8",      0, 8, 1, 0, n_sum8 },
    { "reenter",   0, 0, 0, 0, n_reenter },
    { "tick",      0, 0, 0, 0, n_none },
};
#define N_NATIVES (sizeof(natives) / sizeof(natives[0]))

static uint32_t     stack[256];
static uint8_t      frames[16 * PPS_FRAME_SIZE];
static uint8_t      ram[1024];
static pps_native_fn slots[256];
static uint8_t      verify_buf[1024];

int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size);

int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size)
{
    static int initialized;
    static const uint32_t zeros[255];
    pps_vm vm;
    pps_config cfg;
    uint16_t f;
    uint32_t ret;

    if (!initialized) {
        size_t i;
        for (i = 0; i < N_NATIVES; i++) {
            natives[i].name_hash = pps_fnv1a(natives[i].name);
        }
        initialized = 1;
    }
    if (size > 0xFFFFFFFFu) {
        return 0;
    }

    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = stack;           cfg.stack_cells = (uint16_t)(sizeof(stack) / sizeof(stack[0]));
    cfg.frames = frames;         cfg.max_frames = 16;
    cfg.ram = ram;               cfg.ram_size = sizeof(ram);
    cfg.natives = natives;       cfg.n_natives = (uint16_t)N_NATIVES;
    cfg.native_slots = slots;    cfg.max_slots = 256;
    cfg.verify_buf = verify_buf; cfg.verify_buf_size = sizeof(verify_buf);
    if (pps_vm_init(&vm, &cfg) != PPS_OK) {
        return 0;
    }
    if (pps_load(&vm, data, (uint32_t)size) != PPS_OK) {
        return 0;
    }
    /* 全関数を呼ぶ（引数の数はモジュールの関数表から）。トラップしてもよい。 */
    for (f = 0; f < vm.n_funcs; f++) {
        uint8_t n_args = vm.funcs[(uint32_t)f * 8u + 4u];
        (void)pps_call(&vm, f, zeros, n_args, &ret, 1);
        pps_arena_reset(&vm);
    }
    /* task の関数（関数表の reserved の bit 0）を yield ごとに数回動かす。task でなければ pps_task_init が断る */
    for (f = 0; f < vm.n_funcs; f++) {
        static uint32_t task_locals[256];
        pps_task t;
        unsigned round;
        if (pps_task_init(&vm, &t, f, task_locals, 256u) != PPS_OK) {
            continue;
        }
        for (round = 0; round < 8u && t.state != PPS_TASK_DONE; round++) {
            if (pps_task_run(&vm, &t) != PPS_OK) {
                break;
            }
            pps_arena_reset(&vm);
        }
    }
    (void)pps_find_export(&vm, "main");
    return 0;
}
