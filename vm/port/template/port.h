/*
 * port.h — テンプレートのポートが実装するネイティブ関数（natives.pico の宣言に対応。docs/porting.md §4）
 */
#ifndef PORT_H
#define PORT_H

#include <stdint.h>

void port_write_str(const char *s, uint32_t len); /* 改行しない。NUL 終端はない */
uint32_t port_millis(void);

#endif
