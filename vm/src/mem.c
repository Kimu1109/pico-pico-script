/*
 * mem.c — ref の範囲検査・アリーナ・ROM 文字列
 */
#include "ts_internal.h"

/* 32bit ターゲットでは ts_vm を 128B 以下に収める（DESIGN.md §1）。 */
#if defined(__SIZEOF_POINTER__) && __SIZEOF_POINTER__ == 4
typedef char ts_vm_size_check[(sizeof(ts_vm) <= 128u) ? 1 : -1];
#endif

void ts_arena_reset(ts_vm *vm)
{
    vm->arena_top = ts_align4(vm->globals_size);
}

const char *ts_rom_str(const ts_vm *vm, uint32_t ref, uint16_t *len)
{
    uint32_t off;
    uint16_t n;

    if (vm->rom == NULL || (ref & TS_REF_ROM) == 0u) {
        return NULL;
    }
    off = ref & ~TS_REF_ROM;
    /* 長さフィールド（2B） */
    if (vm->rom_size < 2u || off > (uint32_t)vm->rom_size - 2u) {
        return NULL;
    }
    n = ts_rd16(vm->rom + off);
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

uint32_t ts_fnv1a(const char *s)
{
    uint32_t h = 2166136261u;
    while (*s != '\0') {
        h ^= (uint32_t)(uint8_t)*s++;
        h *= 16777619u;
    }
    return h;
}
