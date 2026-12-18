/*
 * mem.c — ref の範囲検査・アリーナ
 */
#include "pps_internal.h"

/* 32bit ターゲットでは pps_vm を 128B 以下に収める（DESIGN.md §1）。 */
#if defined(__SIZEOF_POINTER__) && __SIZEOF_POINTER__ == 4
typedef char pps_vm_size_check[(sizeof(pps_vm) <= 128u) ? 1 : -1];
#endif

void pps_arena_reset(pps_vm *vm)
{
    vm->arena_top = pps_align4(vm->globals_size);
}

const uint8_t *pps_mem_ro(const pps_vm *vm, uint32_t ref, uint32_t len)
{
    if ((vm->state & PPS_ST_LOADED) == 0u) {
        return NULL;
    }
    return pps_mem_r(vm, ref, 0u, len);
}

uint8_t *pps_mem_rw(pps_vm *vm, uint32_t ref, uint32_t len)
{
    if ((vm->state & PPS_ST_LOADED) == 0u) {
        return NULL;
    }
    return pps_mem_w(vm, ref, 0u, len);
}

uint8_t *pps_global_ptr(pps_vm *vm, int32_t off, uint16_t size)
{
    if (off < 0 || (vm->state & PPS_ST_LOADED) == 0u) {
        return NULL;
    }
    return pps_mem_w(vm, (uint32_t)off, 0u, size);
}

uint32_t pps_fnv1a(const char *s)
{
    uint32_t h = 2166136261u;
    while (*s != '\0') {
        h ^= (uint32_t)(uint8_t)*s++;
        h *= 16777619u;
    }
    return h;
}
