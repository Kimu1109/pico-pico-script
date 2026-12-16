/*
 * ts_internal.h — VM 内部で共有するヘルパ（公開しない）
 */
#ifndef TS_INTERNAL_H
#define TS_INTERNAL_H

#include "ts_vm.h"

#define TS_HEADER_SIZE 24u
#define TS_ENTRY_SIZE  8u
#define TS_FLAG_F32    0x0001u

/* リトルエンディアンの読み書き（非整列アクセスをしないようバイト単位で組み立てる） */
static inline uint16_t ts_rd16(const uint8_t *p)
{
    return (uint16_t)((uint16_t)p[0] | ((uint16_t)p[1] << 8));
}

static inline uint32_t ts_rd32(const uint8_t *p)
{
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) |
           ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static inline void ts_wr16(uint8_t *p, uint32_t v)
{
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
}

static inline void ts_wr32(uint8_t *p, uint32_t v)
{
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
    p[2] = (uint8_t)(v >> 16);
    p[3] = (uint8_t)(v >> 24);
}

static inline uint32_t ts_align4(uint32_t v)
{
    return (v + 3u) & ~(uint32_t)3u;
}

/*
 * ref + off から size バイトを読める位置。範囲外なら NULL（spec §2 の ref の範囲検査）。
 * off は 16bit 以下なので、ref（bit31 を除くと 31bit）に足してもあふれない。
 */
static inline const uint8_t *ts_mem_r(const ts_vm *vm, uint32_t ref, uint32_t off, uint32_t size)
{
    uint32_t o;
    if ((ref & TS_REF_ROM) != 0u) {
        o = (ref & ~TS_REF_ROM) + off;
        if (size > vm->rom_size || o > (uint32_t)vm->rom_size - size) {
            return NULL;
        }
        return vm->rom + o;
    }
    o = ref + off;
    if (size > vm->cfg.ram_size || o > vm->cfg.ram_size - size) {
        return NULL;
    }
    return vm->cfg.ram + o;
}

/* 書き込み用。ROM への書き込みは常に NULL。 */
static inline uint8_t *ts_mem_w(const ts_vm *vm, uint32_t ref, uint32_t off, uint32_t size)
{
    uint32_t o;
    if ((ref & TS_REF_ROM) != 0u) {
        return NULL;
    }
    o = ref + off;
    if (size > vm->cfg.ram_size || o > vm->cfg.ram_size - size) {
        return NULL;
    }
    return vm->cfg.ram + o;
}

/* 関数表のエントリ */
static inline const uint8_t *ts_func_entry(const ts_vm *vm, uint32_t idx)
{
    return vm->funcs + idx * TS_ENTRY_SIZE;
}

#ifndef TS_TRUSTED_BYTECODE
/* spec §6 手順5・6（verify.c）。ヘッダと表は検査済みで、vm の各ポインタは設定済みであること。 */
ts_status ts_verify(const ts_vm *vm);
#endif

#endif /* TS_INTERNAL_H */
