// tests/bind/cxx.pico の関数を pps_bind.hpp でバインドする（動作は cxx.pico の説明のとおり）
#include <string_view>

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
// str は std::string_view（<string_view> がなければ pps::str）。NUL 終端はない
uint32_t cxx_len(std::string_view s)
{
    uint32_t n = 0;
    for (char ch : s) {
        n += ch == 'a' ? 1u : 0u;
    }
    return static_cast<uint32_t>(s.size()) + 100u * n;
}

int32_t cxx_mix(int8_t a, uint8_t b, int16_t c, int32_t e, uint32_t f, bool g, pps::str s)
{
    return a + b + c + e + static_cast<int32_t>(f >> 16) + (g ? 7 : 0) + static_cast<int32_t>(s.size());
}

struct Store {
    static void set(int32_t v) { stored = v; }
    static int32_t get() { return stored; }
};

pps_status cxx_check(int32_t v) noexcept { return v < 0 ? PPS_E_BOUNDS : PPS_OK; }

uint32_t cxx_sum(pps::slice<uint8_t> a)
{
    uint32_t s = 0;
    for (uint8_t x : a) {
        s += x;
    }
    return s;
}
int32_t cxx_sum16(pps::slice<int16_t> a)
{
    int32_t s = 0;
    for (uint32_t i = 0; i < a.size(); i++) {
        s += a[i];
    }
    return s;
}
void cxx_fill(pps::slice_mut<int32_t> a, int32_t v)
{
    for (uint32_t i = 0; i < a.size(); i++) {
        a.set(i, v + static_cast<int32_t>(i));
    }
}
uint32_t cxx_count(pps::slice<bool> a)
{
    uint32_t s = 0;
    for (bool b : a) {
        s += b ? 1u : 0u;
    }
    return s;
}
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
    PPS_BIND(cxx_sum),
    PPS_BIND(cxx_sum16),
    PPS_BIND(cxx_fill),
    PPS_BIND(cxx_count),
});

// sig は言語をまたいで同じ（i32(i32, i32) は tools・C の pps_sig と同じ 0xc283）
static_assert(pps::def<&cxx_sub>("cxx_sub").sig == 0xc283u, "");
static_assert(table.size() == 17, "");
// スライスは 2 セル、型コードは 0x40 + T
static_assert(pps::def<&cxx_fill>("cxx_fill").n_args == 3u, "");

} // namespace

// pps_run（vm/port/posix/natives.c）が結合する。table は constexpr なので、どちらも静的に初期化される
extern "C" {
extern const pps_native_def *const pps_test_cxx_natives;
extern const uint16_t pps_test_cxx_natives_count;
const pps_native_def *const pps_test_cxx_natives = table.data();
const uint16_t pps_test_cxx_natives_count = table.size();
}
