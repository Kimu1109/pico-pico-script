/* ppsbind が natives.pico, gpio.pico, i2c.pico, spi.pico, uart.pico, adc.pico, pwm.pico, event.pico から生成しました。手で編集しないでください。 */
#include "pps_bind.h"
#include "pps_natives_hal_event.h"
#include "pps_host.h"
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

/* every_ms(u32, u16) -> i32 */
static pps_status ppsb_pps_nuttx_natives_every_ms(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_event_every_ms(pps_arg_u32(args[0]), pps_arg_u16(args[1])));
    return PPS_OK;
}

/* test_add(i32, i32) -> i32 */
static pps_status ppsb_pps_nuttx_natives_test_add(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(host_test_add(pps_arg_i32(args[0]), pps_arg_i32(args[1])));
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

/* gpio_read(u8) -> bool */
static pps_status ppsb_pps_nuttx_natives_gpio_read(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_bool(pps_hal_gpio_read(pps_arg_u8(args[0])));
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

/* spi_config(u8, u32, u8) -> i32 */
static pps_status ppsb_pps_nuttx_natives_spi_config(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_hal_spi_config(pps_arg_u8(args[0]), pps_arg_u32(args[1]), pps_arg_u8(args[2])));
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
    { NULL, 0x0BA4F995u, 2u, 1u, 0x72E2u, ppsb_pps_nuttx_natives_every_ms }, /* every_ms */
    { NULL, 0x11E4A02Du, 2u, 1u, 0xC283u, ppsb_pps_nuttx_natives_test_add }, /* test_add */
    { NULL, 0x1ACD8758u, 0u, 1u, 0x5A6Au, ppsb_pps_nuttx_natives_micros }, /* micros */
    { NULL, 0x291490D6u, 3u, 1u, 0x3192u, ppsb_pps_nuttx_natives_uart_read }, /* uart_read */
    { NULL, 0x436CB6C9u, 0u, 1u, 0x5A6Au, ppsb_pps_nuttx_natives_events_dropped }, /* events_dropped */
    { NULL, 0x48668817u, 0u, 1u, 0x5A6Au, ppsb_pps_nuttx_natives_millis }, /* millis */
    { NULL, 0x5AA29C11u, 1u, 0u, 0x86BEu, ppsb_pps_nuttx_natives_delay_ms }, /* delay_ms */
    { NULL, 0x5BDA5FD2u, 3u, 1u, 0x18D7u, ppsb_pps_nuttx_natives_on_gpio }, /* on_gpio */
    { NULL, 0x6868D2A4u, 2u, 0u, 0xB9A2u, ppsb_pps_nuttx_natives_write_str }, /* write_str */
    { NULL, 0x82E09F78u, 6u, 1u, 0xB76Fu, ppsb_pps_nuttx_natives_i2c_write_read }, /* i2c_write_read */
    { NULL, 0x9023ACA3u, 1u, 1u, 0xCC69u, ppsb_pps_nuttx_natives_gpio_read }, /* gpio_read */
    { NULL, 0x98E88EA2u, 2u, 0u, 0x53A6u, ppsb_pps_nuttx_natives_gpio_write }, /* gpio_write */
    { NULL, 0x991AB95Du, 6u, 1u, 0xB76Fu, ppsb_pps_nuttx_natives_spi_transfer }, /* spi_transfer */
    { NULL, 0xA7D7B970u, 3u, 1u, 0xE86Fu, ppsb_pps_nuttx_natives_spi_config }, /* spi_config */
    { NULL, 0xC10EF3F8u, 2u, 0u, 0x569Cu, ppsb_pps_nuttx_natives_gpio_mode }, /* gpio_mode */
    { NULL, 0xCEF0A122u, 1u, 1u, 0x62FFu, ppsb_pps_nuttx_natives_adc_read }, /* adc_read */
    { NULL, 0xD2BF71F0u, 3u, 1u, 0xE5FDu, ppsb_pps_nuttx_natives_pwm_set }, /* pwm_set */
    { NULL, 0xDC1CCEF9u, 3u, 1u, 0x5F51u, ppsb_pps_nuttx_natives_uart_write }, /* uart_write */
    { NULL, 0xEF0BAD33u, 4u, 1u, 0xC77Du, ppsb_pps_nuttx_natives_i2c_write }, /* i2c_write */
    { NULL, 0xF361E76Au, 2u, 1u, 0x72E2u, ppsb_pps_nuttx_natives_after_ms }, /* after_ms */
    { NULL, 0xF8B0B724u, 0u, 1u, 0x5AF5u, ppsb_pps_nuttx_natives_read_byte }, /* read_byte */
    { NULL, 0xFB781F38u, 4u, 1u, 0xA0BCu, ppsb_pps_nuttx_natives_i2c_read }, /* i2c_read */
    { NULL, 0xFF8B171Eu, 2u, 1u, 0xEE4Du, ppsb_pps_nuttx_natives_uart_open }, /* uart_open */
};
const uint16_t pps_nuttx_natives_count = 24u;
