/* ppsbind が gpio.pico, i2c.pico, spi.pico, uart.pico, adc.pico, pwm.pico から生成しました。手で編集しないでください。 */
#include "pps_bind.h"
#include "pps_hal_bind.h"
#include "pps_hal.h"

/* uart_read(u8, &mut [u8]) -> i32 */
static pps_status ppsb_pps_hal_natives_uart_read(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    uint8_t *p1 = pps_arg_slice_mut(vm, args[1], args[2], 1u);
    if (p1 == NULL) {
        return PPS_E_MEM;
    }
    *ret = pps_ret_i32(pps_hal_uart_read(pps_arg_u8(args[0]), p1, args[2]));
    return PPS_OK;
}

/* i2c_write_read(u8, u8, &[u8], &mut [u8]) -> i32 */
static pps_status ppsb_pps_hal_natives_i2c_write_read(pps_vm *vm, const uint32_t *args, uint32_t *ret)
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
static pps_status ppsb_pps_hal_natives_gpio_read(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_bool(pps_hal_gpio_read(pps_arg_u8(args[0])));
    return PPS_OK;
}

/* gpio_write(u8, bool) */
static pps_status ppsb_pps_hal_natives_gpio_write(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    pps_hal_gpio_write(pps_arg_u8(args[0]), pps_arg_bool(args[1]));
    return PPS_OK;
}

/* spi_transfer(u8, u8, &[u8], &mut [u8]) -> i32 */
static pps_status ppsb_pps_hal_natives_spi_transfer(pps_vm *vm, const uint32_t *args, uint32_t *ret)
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
static pps_status ppsb_pps_hal_natives_spi_config(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_hal_spi_config(pps_arg_u8(args[0]), pps_arg_u32(args[1]), pps_arg_u8(args[2])));
    return PPS_OK;
}

/* gpio_mode(u8, u8) */
static pps_status ppsb_pps_hal_natives_gpio_mode(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    pps_hal_gpio_mode(pps_arg_u8(args[0]), pps_arg_u8(args[1]));
    return PPS_OK;
}

/* adc_read(u8) -> i32 */
static pps_status ppsb_pps_hal_natives_adc_read(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_hal_adc_read(pps_arg_u8(args[0])));
    return PPS_OK;
}

/* pwm_set(u8, u32, u16) -> i32 */
static pps_status ppsb_pps_hal_natives_pwm_set(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_hal_pwm_set(pps_arg_u8(args[0]), pps_arg_u32(args[1]), pps_arg_u16(args[2])));
    return PPS_OK;
}

/* uart_write(u8, &[u8]) -> i32 */
static pps_status ppsb_pps_hal_natives_uart_write(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    const uint8_t *p1 = pps_arg_slice(vm, args[1], args[2], 1u);
    if (p1 == NULL) {
        return PPS_E_MEM;
    }
    *ret = pps_ret_i32(pps_hal_uart_write(pps_arg_u8(args[0]), p1, args[2]));
    return PPS_OK;
}

/* i2c_write(u8, u8, &[u8]) -> i32 */
static pps_status ppsb_pps_hal_natives_i2c_write(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    const uint8_t *p2 = pps_arg_slice(vm, args[2], args[3], 1u);
    if (p2 == NULL) {
        return PPS_E_MEM;
    }
    *ret = pps_ret_i32(pps_hal_i2c_write(pps_arg_u8(args[0]), pps_arg_u8(args[1]), p2, args[3]));
    return PPS_OK;
}

/* i2c_read(u8, u8, &mut [u8]) -> i32 */
static pps_status ppsb_pps_hal_natives_i2c_read(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    uint8_t *p2 = pps_arg_slice_mut(vm, args[2], args[3], 1u);
    if (p2 == NULL) {
        return PPS_E_MEM;
    }
    *ret = pps_ret_i32(pps_hal_i2c_read(pps_arg_u8(args[0]), pps_arg_u8(args[1]), p2, args[3]));
    return PPS_OK;
}

/* uart_open(u8, u32) -> i32 */
static pps_status ppsb_pps_hal_natives_uart_open(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_hal_uart_open(pps_arg_u8(args[0]), pps_arg_u32(args[1])));
    return PPS_OK;
}

/* name_hash の昇順（natives_sorted = 1 で使える） */
const pps_native_def pps_hal_natives[] = {
    { NULL, 0x291490D6u, 3u, 1u, 0x3192u, ppsb_pps_hal_natives_uart_read }, /* uart_read */
    { NULL, 0x82E09F78u, 6u, 1u, 0xB76Fu, ppsb_pps_hal_natives_i2c_write_read }, /* i2c_write_read */
    { NULL, 0x9023ACA3u, 1u, 1u, 0xCC69u, ppsb_pps_hal_natives_gpio_read }, /* gpio_read */
    { NULL, 0x98E88EA2u, 2u, 0u, 0x53A6u, ppsb_pps_hal_natives_gpio_write }, /* gpio_write */
    { NULL, 0x991AB95Du, 6u, 1u, 0xB76Fu, ppsb_pps_hal_natives_spi_transfer }, /* spi_transfer */
    { NULL, 0xA7D7B970u, 3u, 1u, 0xE86Fu, ppsb_pps_hal_natives_spi_config }, /* spi_config */
    { NULL, 0xC10EF3F8u, 2u, 0u, 0x569Cu, ppsb_pps_hal_natives_gpio_mode }, /* gpio_mode */
    { NULL, 0xCEF0A122u, 1u, 1u, 0x62FFu, ppsb_pps_hal_natives_adc_read }, /* adc_read */
    { NULL, 0xD2BF71F0u, 3u, 1u, 0xE5FDu, ppsb_pps_hal_natives_pwm_set }, /* pwm_set */
    { NULL, 0xDC1CCEF9u, 3u, 1u, 0x5F51u, ppsb_pps_hal_natives_uart_write }, /* uart_write */
    { NULL, 0xEF0BAD33u, 4u, 1u, 0xC77Du, ppsb_pps_hal_natives_i2c_write }, /* i2c_write */
    { NULL, 0xFB781F38u, 4u, 1u, 0xA0BCu, ppsb_pps_hal_natives_i2c_read }, /* i2c_read */
    { NULL, 0xFF8B171Eu, 2u, 1u, 0xEE4Du, ppsb_pps_hal_natives_uart_open }, /* uart_open */
};
const uint16_t pps_hal_natives_count = 13u;
