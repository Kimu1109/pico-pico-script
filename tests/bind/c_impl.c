/* tests/bind/c.pico の関数の実装（動作は c.pico の説明のとおり） */
#include "c_impl.h"
#include "pps_bind.h"

static int32_t stored;

bool c_not(bool b) { return !b; }
int8_t c_i8(int8_t x) { return (int8_t)~x; }
uint8_t c_u8(uint8_t x) { return (uint8_t)(x + 1u); }
int16_t c_i16(int16_t x) { return (int16_t)~x; }
uint16_t c_u16(uint16_t x) { return (uint16_t)(x + 1u); }
int32_t c_sub(int32_t a, int32_t b) { return a - b; }
uint32_t c_inv(uint32_t x) { return ~x; }
float c_mul(float a, float b) { return a * b; }
/* str：ポインタと長さ（NUL 終端はない）。中身の 'a' の数を長さに足して、中身が届いていることも見る */
static uint32_t count_a(const char *s, uint32_t len)
{
    uint32_t n = 0, i;
    for (i = 0; i < len; i++) {
        n += s[i] == 'a' ? 1u : 0u;
    }
    return n;
}
uint32_t c_len(const char *s, uint32_t len) { return len + 100u * count_a(s, len); }

int32_t c_mix(int8_t a, uint8_t b, int16_t c, int32_t e, uint32_t f, bool g, const char *s, uint32_t len)
{
    (void)s;
    return a + b + c + e + (int32_t)(f >> 16) + (g ? 7 : 0) + (int32_t)len;
}

void c_store_impl(int32_t v) { stored = v; }
int32_t c_load(void) { return stored; }
pps_status c_check(int32_t v) { return v < 0 ? PPS_E_BOUNDS : PPS_OK; }

/* スライス：ポインタと要素数。u8 以外は pps_get_*・pps_set_* で読み書きする（整列していない） */
uint32_t c_sum(const uint8_t *a, uint32_t n)
{
    uint32_t s = 0, i;
    for (i = 0; i < n; i++) {
        s += a[i];
    }
    return s;
}
int32_t c_sum16(const uint8_t *a, uint32_t n)
{
    int32_t s = 0;
    uint32_t i;
    for (i = 0; i < n; i++) {
        s += pps_get_i16(a, i);
    }
    return s;
}
void c_fill(uint8_t *a, uint32_t n, int32_t v)
{
    uint32_t i;
    for (i = 0; i < n; i++) {
        pps_set_i32(a, i, v + (int32_t)i);
    }
}
uint32_t c_count(const uint8_t *a, uint32_t n)
{
    uint32_t s = 0, i;
    for (i = 0; i < n; i++) {
        s += pps_get_bool(a, i) ? 1u : 0u;
    }
    return s;
}
