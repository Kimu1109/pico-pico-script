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
#define PPS_T_STR  9u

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

/* str：NUL 終端つきの本体を返す。不正な ref なら NULL（サンクは PPS_E_MEM を返す） */
static inline const char *pps_arg_str(const pps_vm *vm, uint32_t v)
{
    return pps_rom_str(vm, v, NULL);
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
