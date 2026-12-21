/* ppsbind が event.pico から生成しました。手で編集しないでください。 */
#include "pps_bind.h"
#include "pps_event_bind.h"
#include "pps_event.h"

/* cancel(i32) */
static pps_status ppsb_pps_event_natives_cancel(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    pps_event_cancel(pps_arg_i32(args[0]));
    return PPS_OK;
}

/* every_ms(u32, u16) -> i32 */
static pps_status ppsb_pps_event_natives_every_ms(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_event_every_ms(pps_arg_u32(args[0]), pps_arg_u16(args[1])));
    return PPS_OK;
}

/* events_dropped() -> u32 */
static pps_status ppsb_pps_event_natives_events_dropped(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)args;
    *ret = pps_ret_u32(pps_event_dropped());
    return PPS_OK;
}

/* on_gpio(u8, u8, u16) -> i32 */
static pps_status ppsb_pps_event_natives_on_gpio(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_event_on_gpio(pps_arg_u8(args[0]), pps_arg_u8(args[1]), pps_arg_u16(args[2])));
    return PPS_OK;
}

/* after_ms(u32, u16) -> i32 */
static pps_status ppsb_pps_event_natives_after_ms(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    *ret = pps_ret_i32(pps_event_after_ms(pps_arg_u32(args[0]), pps_arg_u16(args[1])));
    return PPS_OK;
}

/* name_hash の昇順（natives_sorted = 1 で使える） */
const pps_native_def pps_event_natives[] = {
    { NULL, 0x066E9C1Bu, 1u, 0u, 0x852Du, ppsb_pps_event_natives_cancel }, /* cancel */
    { NULL, 0x0BA4F995u, 2u, 1u, 0x72E2u, ppsb_pps_event_natives_every_ms }, /* every_ms */
    { NULL, 0x436CB6C9u, 0u, 1u, 0x5A6Au, ppsb_pps_event_natives_events_dropped }, /* events_dropped */
    { NULL, 0x5BDA5FD2u, 3u, 1u, 0x18D7u, ppsb_pps_event_natives_on_gpio }, /* on_gpio */
    { NULL, 0xF361E76Au, 2u, 1u, 0x72E2u, ppsb_pps_event_natives_after_ms }, /* after_ms */
};
const uint16_t pps_event_natives_count = 5u;
