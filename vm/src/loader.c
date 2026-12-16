/*
 * loader.c — VM の初期化、ヘッダ解析・ネイティブ解決・__init 実行
 *
 * P0：設定の検査とエクスポート検索の枠だけ。ts_load の本体は P1 で実装する。
 */
#include <string.h>

#include "ts_internal.h"

ts_status ts_vm_init(ts_vm *vm, const ts_config *cfg)
{
    if (vm == NULL || cfg == NULL) {
        return TS_E_BADMOD;
    }
    memset(vm, 0, sizeof(*vm));

    if (cfg->stack == NULL || cfg->stack_cells == 0u ||
        cfg->frames == NULL || cfg->max_frames == 0u ||
        (cfg->ram == NULL && cfg->ram_size != 0u) ||
        (cfg->natives == NULL && cfg->n_natives != 0u) ||
        (cfg->native_slots == NULL && cfg->max_slots != 0u)) {
        return TS_E_BADMOD;
    }
#ifndef TS_TRUSTED_BYTECODE
    if (cfg->verify_buf == NULL || cfg->verify_buf_size == 0u) {
        return TS_E_BADMOD;
    }
#endif
    vm->cfg = *cfg;
    return TS_OK;
}

ts_status ts_load(ts_vm *vm, const uint8_t *module, uint32_t size)
{
    (void)module;
    (void)size;
    vm->state = 0u;
    vm->mod = NULL;
    /* P1 で実装する（spec/bytecode.md §6） */
    return TS_E_BADMOD;
}

int32_t ts_find_export(const ts_vm *vm, const char *name)
{
    uint32_t h;
    uint16_t i;

    if ((vm->state & TS_ST_LOADED) == 0u || name == NULL) {
        return -1;
    }
    h = ts_fnv1a(name);
    for (i = 0; i < vm->n_exports; i++) {
        const uint8_t *e = vm->exports + (uint32_t)i * 8u;
        if (ts_rd32(e) == h) {
            return (int32_t)ts_rd16(e + 4);
        }
    }
    return -1;
}

uint32_t ts_trap_pc(const ts_vm *vm)
{
    return vm->trap_pc;
}

uint8_t ts_trap_arg(const ts_vm *vm)
{
    return vm->trap_arg;
}
