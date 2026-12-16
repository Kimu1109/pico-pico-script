// tests/bind/cxx.pico の関数を pps_bind.hpp でバインドする（動作は cxx.pico の説明のとおり）
#include <cstring>

#include "pps_bind.hpp"

namespace {

int32_t stored;

bool cxx_not(bool b) { return !b; }
int8_t cxx_i8(int8_t x) { return static_cast<int8_t>(~x); }
uint8_t cxx_u8(uint8_t x) { return static_cast<uint8_t>(x + 1u); }
short cxx_i16(short x) { return static_cast<short>(~x); } // int16_t の別名でなくても幅と符号で決まる
uint16_t cxx_u16(uint16_t x) { return static_cast<uint16_t>(x + 1u); }
int32_t cxx_sub(int32_t a, int32_t b) { return a - b; }
float cxx_mul(float a, float b) { return a * b; }
uint32_t cxx_len(const char *s) { return static_cast<uint32_t>(std::strlen(s)); }

int32_t cxx_mix(int8_t a, uint8_t b, int16_t c, uint16_t d, int32_t e, uint32_t f, bool g, const char *s)
{
    return a + b + c + d + e + static_cast<int32_t>(f >> 16) + (g ? 7 : 0) + static_cast<int32_t>(std::strlen(s));
}

struct Store {
    static void set(int32_t v) { stored = v; }
    static int32_t get() { return stored; }
};

pps_status cxx_check(int32_t v) noexcept { return v < 0 ? PPS_E_BOUNDS : PPS_OK; }

constexpr auto inv = [](uint32_t x) -> uint32_t { return ~x; };

constexpr auto table = pps::sorted({
    PPS_BIND(cxx_not),
    PPS_BIND(cxx_i8),
    PPS_BIND(cxx_u8),
    PPS_BIND(cxx_i16),
    PPS_BIND(cxx_u16),
    PPS_BIND(cxx_sub),
    PPS_BIND_AS("cxx_inv", +inv),          // キャプチャなしラムダ
    PPS_BIND(cxx_mul),
    PPS_BIND(cxx_len),
    PPS_BIND(cxx_mix),
    PPS_BIND_AS("cxx_store", Store::set), // 静的メンバ関数
    PPS_BIND_AS("cxx_load", Store::get),
    PPS_BIND(cxx_check),
});

// sig は言語をまたいで同じ（i32(i32, i32) は tools・C の pps_sig と同じ 0xc283）
static_assert(pps::def<&cxx_sub>("cxx_sub").sig == 0xc283u, "");
static_assert(table.size() == 13, "");

} // namespace

// pps_run（vm/port/posix/natives.c）が結合する。table は constexpr なので、どちらも静的に初期化される
extern "C" {
extern const pps_native_def *const pps_test_cxx_natives;
extern const uint16_t pps_test_cxx_natives_count;
const pps_native_def *const pps_test_cxx_natives = table.data();
const uint16_t pps_test_cxx_natives_count = table.size();
}
