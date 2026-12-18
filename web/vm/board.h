/* board.h — プレイグラウンドのボードの関数（board.pico）。中身は JavaScript から import する */
#ifndef PPS_WEB_BOARD_H
#define PPS_WEB_BOARD_H
#include <stdbool.h>
#include <stdint.h>

#define PPS_WEB_IMPORT(name) __attribute__((import_module("board"), import_name(name)))

PPS_WEB_IMPORT("print_i32") void web_print_i32(int32_t v);
PPS_WEB_IMPORT("print_u32") void web_print_u32(uint32_t v);
PPS_WEB_IMPORT("print_str") void web_print_str(const char *s, uint32_t len);
PPS_WEB_IMPORT("millis") uint32_t web_millis(void);
PPS_WEB_IMPORT("led_set") void web_led_set(uint8_t n, bool on);
PPS_WEB_IMPORT("button_read") bool web_button_read(uint8_t n);
PPS_WEB_IMPORT("delay_ms") void web_delay_ms(uint32_t ms);

#endif
