/* pps_hal.h — プレイグラウンドのボードの入出力（std/gpio.pico だけ）。vm/port/hal/pps_hal.h の代わりに、中身を JavaScript から
 * import する（web/playground/worker.js：ピン 0〜7 は画面の LED、8・9 はボタン 0・1） */
#ifndef PPS_WEB_HAL_H
#define PPS_WEB_HAL_H
#include <stdbool.h>
#include <stdint.h>

#define PPS_WEB_HAL_IMPORT(name) __attribute__((import_module("board"), import_name(name)))

PPS_WEB_HAL_IMPORT("gpio_mode") void pps_hal_gpio_mode(uint8_t pin, uint8_t mode);
PPS_WEB_HAL_IMPORT("gpio_write") void pps_hal_gpio_write(uint8_t pin, bool on);
PPS_WEB_HAL_IMPORT("gpio_read") bool pps_hal_gpio_read(uint8_t pin);

#endif
