/*
 * pps_internal.h — VM 内部で共有するヘルパ（公開しない）
 */
#ifndef PPS_INTERNAL_H
#define PPS_INTERNAL_H

#include "pps_vm.h"

#define PPS_HEADER_SIZE 32u
#define PPS_ENTRY_SIZE  8u   /* ネイティブ表・エクスポート表の 1 エントリ */
#define PPS_GEXP_SIZE   12u  /* グローバルのエクスポート表の 1 エントリ */
#define PPS_FUNC_SIZE   12u  /* 関数表の 1 エントリ */
#define PPS_VERSION     3u
#define PPS_FLAG_F32    0x0001u

/* リトルエンディアンの読み書き（非整列アクセスをしないようバイト単位で組み立てる） */
static inline uint16_t pps_rd16(const uint8_t *p)
{
    return (uint16_t)((uint16_t)p[0] | ((uint16_t)p[1] << 8));
}

static inline uint32_t pps_rd32(const uint8_t *p)
{
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) |
           ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static inline void pps_wr16(uint8_t *p, uint32_t v)
{
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
}

static inline void pps_wr32(uint8_t *p, uint32_t v)
{
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
    p[2] = (uint8_t)(v >> 16);
    p[3] = (uint8_t)(v >> 24);
}

static inline uint32_t pps_align4(uint32_t v)
{
    return (v + 3u) & ~(uint32_t)3u;
}

/*
 * ref + off から size バイトを読める位置。範囲外なら NULL（spec §2 の ref の範囲検査）。
 * off は 8bit 以下なので、ref（bit31 を除くと 31bit）に足してもあふれない。
 */
static inline const uint8_t *pps_mem_r(const pps_vm *vm, uint32_t ref, uint32_t off, uint32_t size)
{
    uint32_t o;
    if ((ref & PPS_REF_ROM) != 0u) {
        o = (ref & ~PPS_REF_ROM) + off;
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
static inline uint8_t *pps_mem_w(const pps_vm *vm, uint32_t ref, uint32_t off, uint32_t size)
{
    uint32_t o;
    if ((ref & PPS_REF_ROM) != 0u) {
        return NULL;
    }
    o = ref + off;
    if (size > vm->cfg.ram_size || o > vm->cfg.ram_size - size) {
        return NULL;
    }
    return vm->cfg.ram + o;
}

/* 関数表のエントリ */
static inline const uint8_t *pps_func_entry(const pps_vm *vm, uint32_t idx)
{
    return vm->funcs + idx * PPS_FUNC_SIZE;
}

/* 関数表のエントリの frame_size（フレーム領域のバイト数。spec §2） */
static inline uint32_t pps_func_frame(const uint8_t *f)
{
    return pps_rd16(f + 8);
}

#ifndef PPS_TRUSTED_BYTECODE
/* spec §6 手順5・6（verify.c）。ヘッダと表は検査済みで、vm の各ポインタは設定済みであること。 */
pps_status pps_verify(const pps_vm *vm);
#endif

#endif /* PPS_INTERNAL_H */
