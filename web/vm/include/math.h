/* math.h — プレイグラウンドの VM（libc なし）の、std/math_libm.pico が呼ぶ float の関数だけ。
 * 中身は JavaScript の Math（web/playground/pps.js の import "math"）で、double で計算して float に丸める。 */
#ifndef PPS_WEB_MATH_H
#define PPS_WEB_MATH_H

#define PPS_WEB_MATH(name) __attribute__((import_module("math"), import_name(#name))) float name

PPS_WEB_MATH(sqrtf)(float x);
PPS_WEB_MATH(cbrtf)(float x);
PPS_WEB_MATH(hypotf)(float x, float y);
PPS_WEB_MATH(floorf)(float x);
PPS_WEB_MATH(ceilf)(float x);
PPS_WEB_MATH(roundf)(float x);
PPS_WEB_MATH(truncf)(float x);
PPS_WEB_MATH(fmodf)(float x, float y);
PPS_WEB_MATH(ldexpf)(float x, int n);
PPS_WEB_MATH(expf)(float x);
PPS_WEB_MATH(expm1f)(float x);
PPS_WEB_MATH(exp2f)(float x);
PPS_WEB_MATH(logf)(float x);
PPS_WEB_MATH(log1pf)(float x);
PPS_WEB_MATH(log2f)(float x);
PPS_WEB_MATH(log10f)(float x);
PPS_WEB_MATH(powf)(float x, float y);
PPS_WEB_MATH(sinf)(float x);
PPS_WEB_MATH(cosf)(float x);
PPS_WEB_MATH(tanf)(float x);
PPS_WEB_MATH(asinf)(float x);
PPS_WEB_MATH(acosf)(float x);
PPS_WEB_MATH(atanf)(float x);
PPS_WEB_MATH(atan2f)(float y, float x);
PPS_WEB_MATH(sinhf)(float x);
PPS_WEB_MATH(coshf)(float x);
PPS_WEB_MATH(tanhf)(float x);

#endif
