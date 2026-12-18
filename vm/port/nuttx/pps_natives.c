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

/* print_i32(i32) */
static pps_status ppsb_pps_nuttx_natives_print_i32(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    host_print_i32(pps_arg_i32(args[0]));
    return PPS_OK;
}

/* print_u32(u32) */
static pps_status ppsb_pps_nuttx_natives_print_u32(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    host_print_u32(pps_arg_u32(args[0]));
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

/* print_str(str) */
static pps_status ppsb_pps_nuttx_natives_print_str(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)ret;
    const char *s0 = pps_arg_str(vm, args[0], args[1]);
    if (s0 == NULL) {
        return PPS_E_MEM;
    }
    host_print_str(s0, args[1]);
    return PPS_OK;
}

/* name_hash の昇順（natives_sorted = 1 で使える） */
const pps_native_def pps_nuttx_natives[] = {
    { NULL, 0x11E4A02Du, 2u, 1u, 0xC283u, ppsb_pps_nuttx_natives_test_add }, /* test_add */
    { NULL, 0x17C9CBF5u, 1u, 0u, 0x852Du, ppsb_pps_nuttx_natives_print_i32 }, /* print_i32 */
    { NULL, 0x36DDE1A1u, 1u, 0u, 0x86BEu, ppsb_pps_nuttx_natives_print_u32 }, /* print_u32 */
    { NULL, 0x48668817u, 0u, 1u, 0x5A6Au, ppsb_pps_nuttx_natives_millis }, /* millis */
    { NULL, 0x70BB0C00u, 2u, 0u, 0xB9A2u, ppsb_pps_nuttx_natives_print_str }, /* print_str */
};
const uint16_t pps_nuttx_natives_count = 5u;
