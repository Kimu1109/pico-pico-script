// サイズ計測用（bind/size/measure.sh）：hal.pico と同じ5関数を pps_bind.hpp でバインドする
#include "hal.h"
#include "pps_bind.hpp"

// str はポインタと長さ（NUL 終端はない）。C の関数に渡す
static uint32_t slen_str(pps::str s) { return slen(s.data(), s.size()); }

static constexpr auto table = pps::sorted({
    PPS_BIND(gpio_write),
    PPS_BIND(millis),
    PPS_BIND(add),
    PPS_BIND_AS("slen", slen_str),
    PPS_BIND(check),
});

extern "C" const pps_native_def *const hal_natives = table.data();
