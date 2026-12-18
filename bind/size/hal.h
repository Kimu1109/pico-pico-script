/* サイズ計測用の関数（別の翻訳単位にある想定。サンクと表だけを測る） */
#ifndef HAL_H
#define HAL_H
#include <stdbool.h>
#include <stdint.h>
#include "pps_vm.h"
#ifdef __cplusplus
extern "C" {
#endif
void gpio_write(uint8_t pin, bool on);
uint32_t millis(void);
int32_t add(int32_t a, int32_t b);
uint32_t slen(const char *s, uint32_t len);
pps_status check(int32_t v);
#ifdef __cplusplus
}
#endif
#endif
