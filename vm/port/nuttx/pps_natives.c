/* ppsbind が natives.pico から生成しました。手で編集しないでください。 */
#include "pps_bind.h"
#include "pps_natives.h"
#include "pps_host.h"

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

/* read_byte() -> i32 */
static pps_status ppsb_pps_nuttx_natives_read_byte(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)args;
    *ret = pps_ret_i32(host_read_byte());
    return PPS_OK;
}

/* name_hash の昇順（natives_sorted = 1 で使える） */
const pps_native_def pps_nuttx_natives[] = {
    { NULL, 0x11E4A02Du, 2u, 1u, 0xC283u, ppsb_pps_nuttx_natives_test_add }, /* test_add */
    { NULL, 0x1ACD8758u, 0u, 1u, 0x5A6Au, ppsb_pps_nuttx_natives_micros }, /* micros */
    { NULL, 0x48668817u, 0u, 1u, 0x5A6Au, ppsb_pps_nuttx_natives_millis }, /* millis */
    { NULL, 0x5AA29C11u, 1u, 0u, 0x86BEu, ppsb_pps_nuttx_natives_delay_ms }, /* delay_ms */
    { NULL, 0x6868D2A4u, 2u, 0u, 0xB9A2u, ppsb_pps_nuttx_natives_write_str }, /* write_str */
    { NULL, 0xF8B0B724u, 0u, 1u, 0x5AF5u, ppsb_pps_nuttx_natives_read_byte }, /* read_byte */
};
const uint16_t pps_nuttx_natives_count = 6u;
