/* tests/bind/c.pico の関数の C の実装（ppsbind が生成するサンクから呼ばれる） */
#ifndef C_IMPL_H
#define C_IMPL_H

#include <stdbool.h>
#include <stdint.h>

#include "pps_vm.h"

bool c_not(bool b);
int8_t c_i8(int8_t x);
uint8_t c_u8(uint8_t x);
int16_t c_i16(int16_t x);
uint16_t c_u16(uint16_t x);
int32_t c_sub(int32_t a, int32_t b);
uint32_t c_inv(uint32_t x);
float c_mul(float a, float b);
uint32_t c_len(const char *s, uint32_t len);
int32_t c_mix(int8_t a, uint8_t b, int16_t c, int32_t e, uint32_t f, bool g, const char *s, uint32_t len);
void c_store_impl(int32_t v);
int32_t c_load(void);
pps_status c_check(int32_t v);
uint32_t c_sum(const uint8_t *a, uint32_t n);
int32_t c_sum16(const uint8_t *a, uint32_t n);
void c_fill(uint8_t *a, uint32_t n, int32_t v);
uint32_t c_count(const uint8_t *a, uint32_t n);

#endif
