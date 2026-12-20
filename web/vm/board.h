/* board.h — プレイグラウンドのボードの関数（board.pico）。中身は JavaScript から import する */
#ifndef PPS_WEB_BOARD_H
#define PPS_WEB_BOARD_H
#include <stdbool.h>
#include <stdint.h>

#define PPS_WEB_IMPORT(name) __attribute__((import_module("board"), import_name(name)))

/* std/std.pico の標準の 4 つと std/io.pico の read_byte（ppsbind の既定でスクリプトと同じ名前の C の関数を呼ぶ） */
PPS_WEB_IMPORT("write_str") void write_str(const char *s, uint32_t len);
PPS_WEB_IMPORT("millis") uint32_t millis(void);
PPS_WEB_IMPORT("delay_ms") void delay_ms(uint32_t ms);
PPS_WEB_IMPORT("micros") uint32_t micros(void);
PPS_WEB_IMPORT("read_byte") int32_t read_byte(void);
PPS_WEB_IMPORT("write_f32") void web_write_f32(float v);
PPS_WEB_IMPORT("fmt_f32") int32_t web_fmt_f32(uint8_t *buf, uint32_t len, int32_t p, float v);
PPS_WEB_IMPORT("led_set") void web_led_set(uint8_t n, bool on);
PPS_WEB_IMPORT("button_read") bool web_button_read(uint8_t n);

#endif
