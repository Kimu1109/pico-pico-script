/* tests/bind/c.pico の関数の実装（動作は c.pico の説明のとおり） */
#include <string.h>

#include "c_impl.h"

static int32_t stored;

bool c_not(bool b) { return !b; }
int8_t c_i8(int8_t x) { return (int8_t)~x; }
uint8_t c_u8(uint8_t x) { return (uint8_t)(x + 1u); }
int16_t c_i16(int16_t x) { return (int16_t)~x; }
uint16_t c_u16(uint16_t x) { return (uint16_t)(x + 1u); }
int32_t c_sub(int32_t a, int32_t b) { return a - b; }
uint32_t c_inv(uint32_t x) { return ~x; }
float c_mul(float a, float b) { return a * b; }
uint32_t c_len(const char *s) { return (uint32_t)strlen(s); }

int32_t c_mix(int8_t a, uint8_t b, int16_t c, uint16_t d, int32_t e, uint32_t f, bool g, const char *s)
{
    return a + b + c + d + e + (int32_t)(f >> 16) + (g ? 7 : 0) + (int32_t)strlen(s);
}

void c_store_impl(int32_t v) { stored = v; }
int32_t c_load(void) { return stored; }
pps_status c_check(int32_t v) { return v < 0 ? PPS_E_BOUNDS : PPS_OK; }
