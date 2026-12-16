/*
 * interp.c — ディスパッチループ
 *
 * P0：API の枠だけ。インタプリタ本体は P1 で実装する。
 * ディスパッチは TS_USE_COMPUTED_GOTO なら computed goto、なければ switch。
 */
#include "ts_internal.h"

ts_status ts_call(ts_vm *vm, uint16_t func, const uint32_t *args, uint8_t n_args, uint32_t *ret)
{
    (void)func;
    (void)args;
    (void)n_args;
    (void)ret;
    if ((vm->state & TS_ST_LOADED) == 0u || (vm->state & TS_ST_IN_NATIVE) != 0u) {
        return TS_E_BADMOD;
    }
    /* P1 で実装する */
    return TS_E_BADMOD;
}
