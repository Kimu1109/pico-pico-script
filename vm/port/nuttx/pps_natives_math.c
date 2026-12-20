/* ppsbind が natives.pico, math_libm.pico から生成しました。手で編集しないでください。 */
#include "pps_bind.h"
#include "pps_natives_math.h"
#include "pps_host.h"
#include <math.h>

/* atan(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_atan(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(atanf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* tanh(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_tanh(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(tanhf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* log2(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_log2(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(log2f(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* sinh(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_sinh(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(sinhf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* test_add(i32, i32) -> i32 */
static pps_status ppsb_pps_nuttx_natives_test_add(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(host_test_add(pps_arg_i32(args[0]), pps_arg_i32(args[1])));
    return PPS_OK;
}

/* hypot(f32, f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_hypot(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(hypotf(pps_arg_f32(args[0]), pps_arg_f32(args[1])));
    return PPS_OK;
}

/* micros() -> u32 */
static pps_status ppsb_pps_nuttx_natives_micros(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)args;
    *ret = pps_ret_u32(host_micros());
    return PPS_OK;
}

/* acos(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_acos(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(acosf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* log(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_log(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(logf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* millis() -> u32 */
static pps_status ppsb_pps_nuttx_natives_millis(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)args;
    *ret = pps_ret_u32(host_millis());
    return PPS_OK;
}

/* round(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_round(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(roundf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* fmod(f32, f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_fmod(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(fmodf(pps_arg_f32(args[0]), pps_arg_f32(args[1])));
    return PPS_OK;
}

/* cbrt(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_cbrt(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(cbrtf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* pow(f32, f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_pow(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(powf(pps_arg_f32(args[0]), pps_arg_f32(args[1])));
    return PPS_OK;
}

/* delay_ms(u32) */
static pps_status ppsb_pps_nuttx_natives_delay_ms(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    host_delay_ms(pps_arg_u32(args[0]));
    return PPS_OK;
}

/* ceil(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_ceil(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(ceilf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* write_str(str) */
static pps_status ppsb_pps_nuttx_natives_write_str(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)ret;
    const char *s0 = pps_arg_str(vm, args[0], args[1]);
    if (s0 == NULL) {
        return PPS_E_MEM;
    }
    host_write_str(s0, args[1]);
    return PPS_OK;
}

/* exp(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_exp(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(expf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* sqrt(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_sqrt(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(sqrtf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* log10(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_log10(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(log10f(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* ldexp(f32, i32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_ldexp(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(ldexpf(pps_arg_f32(args[0]), pps_arg_i32(args[1])));
    return PPS_OK;
}

/* exp2(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_exp2(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(exp2f(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* tan(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_tan(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(tanf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* floor(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_floor(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(floorf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* atan2(f32, f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_atan2(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(atan2f(pps_arg_f32(args[0]), pps_arg_f32(args[1])));
    return PPS_OK;
}

/* expm1(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_expm1(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(expm1f(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* log1p(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_log1p(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(log1pf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* trunc(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_trunc(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(truncf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* sin(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_sin(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(sinf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* cosh(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_cosh(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(coshf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* read_byte() -> i32 */
static pps_status ppsb_pps_nuttx_natives_read_byte(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)args;
    *ret = pps_ret_i32(host_read_byte());
    return PPS_OK;
}

/* cos(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_cos(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(cosf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* asin(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_asin(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(asinf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* name_hash の昇順（natives_sorted = 1 で使える） */
const pps_native_def pps_nuttx_natives[] = {
    { NULL, 0x0678CABFu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_atan }, /* atan */
    { NULL, 0x092855D0u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_tanh }, /* tanh */
    { NULL, 0x10031ED9u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_log2 }, /* log2 */
    { NULL, 0x10D2583Fu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_sinh }, /* sinh */
    { NULL, 0x11E4A02Du, 2u, 1u, 0xC283u, ppsb_pps_nuttx_natives_test_add }, /* test_add */
    { NULL, 0x18265A25u, 2u, 1u, 0x3145u, ppsb_pps_nuttx_natives_hypot }, /* hypot */
    { NULL, 0x1ACD8758u, 0u, 1u, 0x5A6Au, ppsb_pps_nuttx_natives_micros }, /* micros */
    { NULL, 0x3C01DF1Fu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_acos }, /* acos */
    { NULL, 0x3F515151u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_log }, /* log */
    { NULL, 0x48668817u, 0u, 1u, 0x5A6Au, ppsb_pps_nuttx_natives_millis }, /* millis */
    { NULL, 0x4F0BE23Bu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_round }, /* round */
    { NULL, 0x508F8797u, 2u, 1u, 0x3145u, ppsb_pps_nuttx_natives_fmod }, /* fmod */
    { NULL, 0x54619836u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_cbrt }, /* cbrt */
    { NULL, 0x58336AD5u, 2u, 1u, 0x3145u, ppsb_pps_nuttx_natives_pow }, /* pow */
    { NULL, 0x5AA29C11u, 1u, 0u, 0x86BEu, ppsb_pps_nuttx_natives_delay_ms }, /* delay_ms */
    { NULL, 0x62E4E208u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_ceil }, /* ceil */
    { NULL, 0x6868D2A4u, 2u, 0u, 0xB9A2u, ppsb_pps_nuttx_natives_write_str }, /* write_str */
    { NULL, 0x72A68728u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_exp }, /* exp */
    { NULL, 0x7DEE3BCFu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_sqrt }, /* sqrt */
    { NULL, 0x8BE20730u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_log10 }, /* log10 */
    { NULL, 0x8C63F160u, 2u, 1u, 0x0DCBu, ppsb_pps_nuttx_natives_ldexp }, /* ldexp */
    { NULL, 0x9626ADEEu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_exp2 }, /* exp2 */
    { NULL, 0x9CF73498u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_tan }, /* tan */
    { NULL, 0xB8E70C1Du, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_floor }, /* floor */
    { NULL, 0xBD26DBF7u, 2u, 1u, 0x3145u, ppsb_pps_nuttx_natives_atan2 }, /* atan2 */
    { NULL, 0xBE4E74EAu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_expm1 }, /* expm1 */
    { NULL, 0xCBE26BF0u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_log1p }, /* log1p */
    { NULL, 0xD55E61E5u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_trunc }, /* trunc */
    { NULL, 0xE0302A4Du, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_sin }, /* sin */
    { NULL, 0xF45C461Cu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_cosh }, /* cosh */
    { NULL, 0xF8B0B724u, 0u, 1u, 0x5AF5u, ppsb_pps_nuttx_natives_read_byte }, /* read_byte */
    { NULL, 0xFB8DE29Cu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_cos }, /* cos */
    { NULL, 0xFEAE7EA6u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_asin }, /* asin */
};
const uint16_t pps_nuttx_natives_count = 33u;
