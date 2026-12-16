/*
 * ts_internal.h — VM 内部で共有するヘルパ（公開しない）
 */
#ifndef TS_INTERNAL_H
#define TS_INTERNAL_H

#include "ts_vm.h"

/* リトルエンディアンの読み出し（非整列アクセスをしないようバイト単位で組み立てる） */
static inline uint16_t ts_rd16(const uint8_t *p)
{
    return (uint16_t)((uint16_t)p[0] | ((uint16_t)p[1] << 8));
}

static inline uint32_t ts_rd32(const uint8_t *p)
{
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) |
           ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static inline uint32_t ts_align4(uint32_t v)
{
    return (v + 3u) & ~(uint32_t)3u;
}

#endif /* TS_INTERNAL_H */
