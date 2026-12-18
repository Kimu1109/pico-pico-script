/*
 * port.h — テンプレートのポートが実装するネイティブ関数（natives.pico の宣言に対応。docs/porting.md §4）
 */
#ifndef PORT_H
#define PORT_H

#include <stdint.h>

void port_print_i32(int32_t v);
void port_print_u32(uint32_t v);
void port_print_str(const char *s, uint32_t len);
uint32_t port_millis(void);

#endif
