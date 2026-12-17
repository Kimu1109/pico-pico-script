/*
 * mem.c — ref の範囲検査・アリーナ・ROM 文字列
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

const char *pps_rom_str(const pps_vm *vm, uint32_t ref, uint16_t *len)
{
    uint32_t off;
    uint16_t n;

    if (vm->rom == NULL || (ref & PPS_REF_ROM) == 0u) {
        return NULL;
    }
    off = ref & ~PPS_REF_ROM;
    /* 長さフィールド（2B） */
    if (vm->rom_size < 2u || off > (uint32_t)vm->rom_size - 2u) {
        return NULL;
    }
    n = pps_rd16(vm->rom + off);
    /* 本体 n バイト＋NUL */
    if ((uint32_t)n + 1u > (uint32_t)vm->rom_size - 2u - off) {
        return NULL;
    }
    if (vm->rom[off + 2u + n] != 0u) {
        return NULL;
    }
    if (len != NULL) {
        *len = n;
    }
    return (const char *)(vm->rom + off + 2u);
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
