/* ppsbind が gpio.pico, i2c.pico, spi.pico, uart.pico, adc.pico, pwm.pico から生成しました。手で編集しないでください。 */
#ifndef PPSBIND_PPS_HAL_BIND_H
#define PPSBIND_PPS_HAL_BIND_H

#include <stdint.h>

#include "pps_vm.h"

#ifdef __cplusplus
extern "C" {
#endif

/* name_hash の昇順に並んでいる（cfg.natives_sorted = 1 にできる） */
extern const pps_native_def pps_hal_natives[];
extern const uint16_t pps_hal_natives_count;

#ifdef __cplusplus
}
#endif

#endif
