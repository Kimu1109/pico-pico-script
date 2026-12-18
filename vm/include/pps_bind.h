/*
 * pps_bind.h — ネイティブ関数のバインド用ヘルパー（C99、docs/DESIGN.md §6.1）
 *
 * ホスト側で pps_native_fn の形のサンクを書くための、引数・戻り値の変換と型シグネチャの計算。
 * ppsbind が生成する C のサンクと、pps_bind.hpp（C++）が使う。VM 本体はこのヘッダを使わない。
 *
 * 引数のセルは VM の不変条件（spec/bytecode.md §1）により、狭い整数型は拡張済み、bool は 0 か 1 で届く。
 * 変換はすべて定義された動作だけで書いてある（実装定義の符号付き変換も避ける）。
 */
#ifndef PPS_BIND_H
#define PPS_BIND_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "pps_vm.h"

#ifdef __cplusplus
extern "C" {
#endif

/* 型コード（spec/bytecode.md §6 の sig） */
#define PPS_T_VOID 0u
#define PPS_T_BOOL 1u
#define PPS_T_I8   2u
#define PPS_T_U8   3u
#define PPS_T_I16  4u
#define PPS_T_U16  5u
#define PPS_T_I32  6u
#define PPS_T_U32  7u
#define PPS_T_F32  8u
#define PPS_T_SLICE     0x40u /* &[T] は PPS_T_SLICE + T */
#define PPS_T_SLICE_MUT 0x80u /* &mut [T] は PPS_T_SLICE_MUT + T */

/* ---- 引数（セル → C の値） ---- */

static inline bool pps_arg_bool(uint32_t v) { return v != 0u; }

static inline int32_t pps_arg_i32(uint32_t v)
{
    /* 2 の補数の u32 → i32 を、実装定義の変換に頼らずに行う */
    return (v <= 0x7FFFFFFFu) ? (int32_t)v : (int32_t)(-(int32_t)(~v)) - 1;
}

static inline int8_t   pps_arg_i8(uint32_t v)  { return (int8_t)pps_arg_i32(v); }  /* 符号拡張済みなので範囲内 */
static inline int16_t  pps_arg_i16(uint32_t v) { return (int16_t)pps_arg_i32(v); }
static inline uint8_t  pps_arg_u8(uint32_t v)  { return (uint8_t)v; }
static inline uint16_t pps_arg_u16(uint32_t v) { return (uint16_t)v; }
static inline uint32_t pps_arg_u32(uint32_t v) { return v; }

static inline float pps_arg_f32(uint32_t v)
{
    float f;
    memcpy(&f, &v, sizeof(f));
    return f;
}

/* str：ref と長さ len の 2 セルで届く。本体の先頭を返す（NUL 終端はない。DESIGN.md §4.8）。
 * 範囲外なら NULL（サンクは PPS_E_MEM を返す）。len が 0 でも範囲内なら NULL ではない。 */
static inline const char *pps_arg_str(const pps_vm *vm, uint32_t ref, uint32_t len)
{
    return (const char *)pps_mem_ro(vm, ref, len);
}

/* ---- スライスの引数（DESIGN.md §4.7） ----
 * &[T]・&mut [T] は ref と要素数 n の 2 セルで届く。中身はリトルエンディアンで整列していないので、
 * u8 以外の要素は下の pps_get_*・pps_set_* で読み書きする（ポインタは要素の先頭のバイト）。
 * 範囲外なら NULL（サンクは PPS_E_MEM を返す）。n が 0 でも範囲内なら NULL ではない。 */
static inline const uint8_t *pps_arg_slice(const pps_vm *vm, uint32_t ref, uint32_t n, uint32_t size)
{
    if (size != 0u && n > 0xFFFFFFFFu / size) {
        return NULL;
    }
    return pps_mem_ro(vm, ref, n * size);
}

static inline uint8_t *pps_arg_slice_mut(pps_vm *vm, uint32_t ref, uint32_t n, uint32_t size)
{
    if (size != 0u && n > 0xFFFFFFFFu / size) {
        return NULL;
    }
    return pps_mem_rw(vm, ref, n * size);
}

/* i 番目の要素（p はスライスの先頭） */
static inline uint8_t  pps_get_u8(const uint8_t *p, uint32_t i)   { return p[i]; }
static inline bool     pps_get_bool(const uint8_t *p, uint32_t i) { return p[i] != 0u; }
static inline uint16_t pps_get_u16(const uint8_t *p, uint32_t i)
{
    p += (size_t)i * 2u;
    return (uint16_t)((uint16_t)p[0] | (uint16_t)((uint16_t)p[1] << 8));
}
static inline uint32_t pps_get_u32(const uint8_t *p, uint32_t i)
{
    p += (size_t)i * 4u;
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}
static inline int8_t pps_get_i8(const uint8_t *p, uint32_t i)
{
    uint8_t u = p[i];
    return (u <= 0x7Fu) ? (int8_t)u : (int8_t)(-(int)(0xFFu - u) - 1);
}
static inline int16_t pps_get_i16(const uint8_t *p, uint32_t i)
{
    uint16_t u = pps_get_u16(p, i);
    return (u <= 0x7FFFu) ? (int16_t)u : (int16_t)(-(int32_t)(0xFFFFu - u) - 1);
}
static inline int32_t pps_get_i32(const uint8_t *p, uint32_t i) { return pps_arg_i32(pps_get_u32(p, i)); }
static inline float   pps_get_f32(const uint8_t *p, uint32_t i) { return pps_arg_f32(pps_get_u32(p, i)); }

static inline void pps_set_u8(uint8_t *p, uint32_t i, uint8_t v) { p[i] = v; }
static inline void pps_set_bool(uint8_t *p, uint32_t i, bool v)  { p[i] = v ? 1u : 0u; }
static inline void pps_set_u16(uint8_t *p, uint32_t i, uint16_t v)
{
    p += (size_t)i * 2u;
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)(v >> 8);
}
static inline void pps_set_u32(uint8_t *p, uint32_t i, uint32_t v)
{
    p += (size_t)i * 4u;
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
    p[2] = (uint8_t)((v >> 16) & 0xFFu);
    p[3] = (uint8_t)(v >> 24);
}
static inline void pps_set_i8(uint8_t *p, uint32_t i, int8_t v)   { p[i] = (uint8_t)v; } /* 定義された変換 */
static inline void pps_set_i16(uint8_t *p, uint32_t i, int16_t v) { pps_set_u16(p, i, (uint16_t)v); }
static inline void pps_set_i32(uint8_t *p, uint32_t i, int32_t v) { pps_set_u32(p, i, (uint32_t)v); }
static inline void pps_set_f32(uint8_t *p, uint32_t i, float v)
{
    uint32_t u;
    memcpy(&u, &v, sizeof(u));
    pps_set_u32(p, i, u);
}

/* ---- 戻り値（C の値 → セル） ---- */

static inline uint32_t pps_ret_bool(bool b)    { return b ? 1u : 0u; }
static inline uint32_t pps_ret_i32(int32_t x)  { return (uint32_t)x; } /* 負数は 2^32 を足した値（定義された変換） */
static inline uint32_t pps_ret_i8(int8_t x)    { return (uint32_t)(int32_t)x; }
static inline uint32_t pps_ret_i16(int16_t x)  { return (uint32_t)(int32_t)x; }
static inline uint32_t pps_ret_u8(uint8_t x)   { return (uint32_t)x; }
static inline uint32_t pps_ret_u16(uint16_t x) { return (uint32_t)x; }
static inline uint32_t pps_ret_u32(uint32_t x) { return x; }

static inline uint32_t pps_ret_f32(float f)
{
    uint32_t v;
    memcpy(&v, &f, sizeof(v));
    return v;
}

/* ---- 型シグネチャ ----
 * codes[0] は戻り値の型コード（なしは PPS_T_VOID）、codes[1..n-1] は引数の型コード。 */
static inline uint16_t pps_sig(const uint8_t *codes, size_t n)
{
    uint32_t h = 2166136261u;
    size_t i;
    uint16_t s;
    for (i = 0; i < n; i++) {
        h ^= codes[i];
        h *= 16777619u;
    }
    s = (uint16_t)((h >> 16) ^ (h & 0xFFFFu));
    return (s == 0u) ? 1u : s;
}

#ifdef __cplusplus
}
#endif

#endif /* PPS_BIND_H */
