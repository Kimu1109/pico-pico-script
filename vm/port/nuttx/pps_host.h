/* pps_main.c が実装するネイティブ関数（natives.pico の宣言に対応。ppsbind の生成コードから呼ばれる） */
#ifndef PPS_HOST_H
#define PPS_HOST_H

#include <stdbool.h>
#include <stdint.h>

#include "pps_vm.h"

void host_print_i32(int32_t v);
void host_print_u32(uint32_t v);
void host_print_str(const char *s, uint32_t len);
uint32_t host_millis(void);
int32_t host_test_add(int32_t a, int32_t b);

#endif
