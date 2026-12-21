/* ppsbind が natives.pico, math_libm.pico, gpio.pico, i2c.pico, spi.pico, uart.pico, adc.pico, pwm.pico, event.pico から生成しました。手で編集しないでください。 */
#include "pps_bind.h"
#include "pps_natives_hal_event_math.h"
#include "pps_host.h"
#include <math.h>
#include "pps_hal.h"
#include "pps_event.h"

/* cancel(i32) */
static pps_status ppsb_pps_nuttx_natives_cancel(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    pps_event_cancel(pps_arg_i32(args[0]));
    return PPS_OK;
}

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

/* every_ms(u32, u16) -> i32 */
static pps_status ppsb_pps_nuttx_natives_every_ms(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_event_every_ms(pps_arg_u32(args[0]), pps_arg_u16(args[1])));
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

/* uart_read(u8, &mut [u8]) -> i32 */
static pps_status ppsb_pps_nuttx_natives_uart_read(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    uint8_t *p1 = pps_arg_slice_mut(vm, args[1], args[2], 1u);
    if (p1 == NULL) {
        return PPS_E_MEM;
    }
    *ret = pps_ret_i32(pps_hal_uart_read(pps_arg_u8(args[0]), p1, args[2]));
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

/* events_dropped() -> u32 */
static pps_status ppsb_pps_nuttx_natives_events_dropped(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)args;
    *ret = pps_ret_u32(pps_event_dropped());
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

/* on_gpio(u8, u8, u16) -> i32 */
static pps_status ppsb_pps_nuttx_natives_on_gpio(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_event_on_gpio(pps_arg_u8(args[0]), pps_arg_u8(args[1]), pps_arg_u16(args[2])));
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

/* i2c_write_read(u8, u8, &[u8], &mut [u8]) -> i32 */
static pps_status ppsb_pps_nuttx_natives_i2c_write_read(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    const uint8_t *p2 = pps_arg_slice(vm, args[2], args[3], 1u);
    if (p2 == NULL) {
        return PPS_E_MEM;
    }
    uint8_t *p3 = pps_arg_slice_mut(vm, args[4], args[5], 1u);
    if (p3 == NULL) {
        return PPS_E_MEM;
    }
    *ret = pps_ret_i32(pps_hal_i2c_write_read(pps_arg_u8(args[0]), pps_arg_u8(args[1]), p2, args[3], p3, args[5]));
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

/* gpio_read(u8) -> bool */
static pps_status ppsb_pps_nuttx_natives_gpio_read(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_bool(pps_hal_gpio_read(pps_arg_u8(args[0])));
    return PPS_OK;
}

/* exp2(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_exp2(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(exp2f(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* gpio_write(u8, bool) */
static pps_status ppsb_pps_nuttx_natives_gpio_write(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    pps_hal_gpio_write(pps_arg_u8(args[0]), pps_arg_bool(args[1]));
    return PPS_OK;
}

/* spi_transfer(u8, u8, &[u8], &mut [u8]) -> i32 */
static pps_status ppsb_pps_nuttx_natives_spi_transfer(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    const uint8_t *p2 = pps_arg_slice(vm, args[2], args[3], 1u);
    if (p2 == NULL) {
        return PPS_E_MEM;
    }
    uint8_t *p3 = pps_arg_slice_mut(vm, args[4], args[5], 1u);
    if (p3 == NULL) {
        return PPS_E_MEM;
    }
    *ret = pps_ret_i32(pps_hal_spi_transfer(pps_arg_u8(args[0]), pps_arg_u8(args[1]), p2, args[3], p3, args[5]));
    return PPS_OK;
}

/* tan(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_tan(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(tanf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* spi_config(u8, u32, u8) -> i32 */
static pps_status ppsb_pps_nuttx_natives_spi_config(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_hal_spi_config(pps_arg_u8(args[0]), pps_arg_u32(args[1]), pps_arg_u8(args[2])));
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

/* gpio_mode(u8, u8) */
static pps_status ppsb_pps_nuttx_natives_gpio_mode(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    pps_hal_gpio_mode(pps_arg_u8(args[0]), pps_arg_u8(args[1]));
    return PPS_OK;
}

/* log1p(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_log1p(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(log1pf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* adc_read(u8) -> i32 */
static pps_status ppsb_pps_nuttx_natives_adc_read(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_hal_adc_read(pps_arg_u8(args[0])));
    return PPS_OK;
}

/* pwm_set(u8, u32, u16) -> i32 */
static pps_status ppsb_pps_nuttx_natives_pwm_set(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_hal_pwm_set(pps_arg_u8(args[0]), pps_arg_u32(args[1]), pps_arg_u16(args[2])));
    return PPS_OK;
}

/* trunc(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_trunc(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(truncf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* uart_write(u8, &[u8]) -> i32 */
static pps_status ppsb_pps_nuttx_natives_uart_write(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    const uint8_t *p1 = pps_arg_slice(vm, args[1], args[2], 1u);
    if (p1 == NULL) {
        return PPS_E_MEM;
    }
    *ret = pps_ret_i32(pps_hal_uart_write(pps_arg_u8(args[0]), p1, args[2]));
    return PPS_OK;
}

/* sin(f32) -> f32 */
static pps_status ppsb_pps_nuttx_natives_sin(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_f32(sinf(pps_arg_f32(args[0])));
    return PPS_OK;
}

/* i2c_write(u8, u8, &[u8]) -> i32 */
static pps_status ppsb_pps_nuttx_natives_i2c_write(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    const uint8_t *p2 = pps_arg_slice(vm, args[2], args[3], 1u);
    if (p2 == NULL) {
        return PPS_E_MEM;
    }
    *ret = pps_ret_i32(pps_hal_i2c_write(pps_arg_u8(args[0]), pps_arg_u8(args[1]), p2, args[3]));
    return PPS_OK;
}

/* after_ms(u32, u16) -> i32 */
static pps_status ppsb_pps_nuttx_natives_after_ms(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_event_after_ms(pps_arg_u32(args[0]), pps_arg_u16(args[1])));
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

/* i2c_read(u8, u8, &mut [u8]) -> i32 */
static pps_status ppsb_pps_nuttx_natives_i2c_read(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    uint8_t *p2 = pps_arg_slice_mut(vm, args[2], args[3], 1u);
    if (p2 == NULL) {
        return PPS_E_MEM;
    }
    *ret = pps_ret_i32(pps_hal_i2c_read(pps_arg_u8(args[0]), pps_arg_u8(args[1]), p2, args[3]));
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

/* uart_open(u8, u32) -> i32 */
static pps_status ppsb_pps_nuttx_natives_uart_open(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_hal_uart_open(pps_arg_u8(args[0]), pps_arg_u32(args[1])));
    return PPS_OK;
}

/* name_hash の昇順（natives_sorted = 1 で使える） */
const pps_native_def pps_nuttx_natives[] = {
    { NULL, 0x066E9C1Bu, 1u, 0u, 0x852Du, ppsb_pps_nuttx_natives_cancel }, /* cancel */
    { NULL, 0x0678CABFu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_atan }, /* atan */
    { NULL, 0x092855D0u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_tanh }, /* tanh */
    { NULL, 0x0BA4F995u, 2u, 1u, 0x72E2u, ppsb_pps_nuttx_natives_every_ms }, /* every_ms */
    { NULL, 0x10031ED9u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_log2 }, /* log2 */
    { NULL, 0x10D2583Fu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_sinh }, /* sinh */
    { NULL, 0x11E4A02Du, 2u, 1u, 0xC283u, ppsb_pps_nuttx_natives_test_add }, /* test_add */
    { NULL, 0x18265A25u, 2u, 1u, 0x3145u, ppsb_pps_nuttx_natives_hypot }, /* hypot */
    { NULL, 0x1ACD8758u, 0u, 1u, 0x5A6Au, ppsb_pps_nuttx_natives_micros }, /* micros */
    { NULL, 0x291490D6u, 3u, 1u, 0x3192u, ppsb_pps_nuttx_natives_uart_read }, /* uart_read */
    { NULL, 0x3C01DF1Fu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_acos }, /* acos */
    { NULL, 0x3F515151u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_log }, /* log */
    { NULL, 0x436CB6C9u, 0u, 1u, 0x5A6Au, ppsb_pps_nuttx_natives_events_dropped }, /* events_dropped */
    { NULL, 0x48668817u, 0u, 1u, 0x5A6Au, ppsb_pps_nuttx_natives_millis }, /* millis */
    { NULL, 0x4F0BE23Bu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_round }, /* round */
    { NULL, 0x508F8797u, 2u, 1u, 0x3145u, ppsb_pps_nuttx_natives_fmod }, /* fmod */
    { NULL, 0x54619836u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_cbrt }, /* cbrt */
    { NULL, 0x58336AD5u, 2u, 1u, 0x3145u, ppsb_pps_nuttx_natives_pow }, /* pow */
    { NULL, 0x5AA29C11u, 1u, 0u, 0x86BEu, ppsb_pps_nuttx_natives_delay_ms }, /* delay_ms */
    { NULL, 0x5BDA5FD2u, 3u, 1u, 0x18D7u, ppsb_pps_nuttx_natives_on_gpio }, /* on_gpio */
    { NULL, 0x62E4E208u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_ceil }, /* ceil */
    { NULL, 0x6868D2A4u, 2u, 0u, 0xB9A2u, ppsb_pps_nuttx_natives_write_str }, /* write_str */
    { NULL, 0x72A68728u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_exp }, /* exp */
    { NULL, 0x7DEE3BCFu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_sqrt }, /* sqrt */
    { NULL, 0x82E09F78u, 6u, 1u, 0xB76Fu, ppsb_pps_nuttx_natives_i2c_write_read }, /* i2c_write_read */
    { NULL, 0x8BE20730u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_log10 }, /* log10 */
    { NULL, 0x8C63F160u, 2u, 1u, 0x0DCBu, ppsb_pps_nuttx_natives_ldexp }, /* ldexp */
    { NULL, 0x9023ACA3u, 1u, 1u, 0xCC69u, ppsb_pps_nuttx_natives_gpio_read }, /* gpio_read */
    { NULL, 0x9626ADEEu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_exp2 }, /* exp2 */
    { NULL, 0x98E88EA2u, 2u, 0u, 0x53A6u, ppsb_pps_nuttx_natives_gpio_write }, /* gpio_write */
    { NULL, 0x991AB95Du, 6u, 1u, 0xB76Fu, ppsb_pps_nuttx_natives_spi_transfer }, /* spi_transfer */
    { NULL, 0x9CF73498u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_tan }, /* tan */
    { NULL, 0xA7D7B970u, 3u, 1u, 0xE86Fu, ppsb_pps_nuttx_natives_spi_config }, /* spi_config */
    { NULL, 0xB8E70C1Du, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_floor }, /* floor */
    { NULL, 0xBD26DBF7u, 2u, 1u, 0x3145u, ppsb_pps_nuttx_natives_atan2 }, /* atan2 */
    { NULL, 0xBE4E74EAu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_expm1 }, /* expm1 */
    { NULL, 0xC10EF3F8u, 2u, 0u, 0x569Cu, ppsb_pps_nuttx_natives_gpio_mode }, /* gpio_mode */
    { NULL, 0xCBE26BF0u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_log1p }, /* log1p */
    { NULL, 0xCEF0A122u, 1u, 1u, 0x62FFu, ppsb_pps_nuttx_natives_adc_read }, /* adc_read */
    { NULL, 0xD2BF71F0u, 3u, 1u, 0xE5FDu, ppsb_pps_nuttx_natives_pwm_set }, /* pwm_set */
    { NULL, 0xD55E61E5u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_trunc }, /* trunc */
    { NULL, 0xDC1CCEF9u, 3u, 1u, 0x5F51u, ppsb_pps_nuttx_natives_uart_write }, /* uart_write */
    { NULL, 0xE0302A4Du, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_sin }, /* sin */
    { NULL, 0xEF0BAD33u, 4u, 1u, 0xC77Du, ppsb_pps_nuttx_natives_i2c_write }, /* i2c_write */
    { NULL, 0xF361E76Au, 2u, 1u, 0x72E2u, ppsb_pps_nuttx_natives_after_ms }, /* after_ms */
    { NULL, 0xF45C461Cu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_cosh }, /* cosh */
    { NULL, 0xF8B0B724u, 0u, 1u, 0x5AF5u, ppsb_pps_nuttx_natives_read_byte }, /* read_byte */
    { NULL, 0xFB781F38u, 4u, 1u, 0xA0BCu, ppsb_pps_nuttx_natives_i2c_read }, /* i2c_read */
    { NULL, 0xFB8DE29Cu, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_cos }, /* cos */
    { NULL, 0xFEAE7EA6u, 1u, 1u, 0x3E27u, ppsb_pps_nuttx_natives_asin }, /* asin */
    { NULL, 0xFF8B171Eu, 2u, 1u, 0xEE4Du, ppsb_pps_nuttx_natives_uart_open }, /* uart_open */
};
const uint16_t pps_nuttx_natives_count = 51u;
