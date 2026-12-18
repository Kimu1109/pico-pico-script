/* pps_main.c が実装するネイティブ関数（natives.pico の宣言に対応。ppsbind の生成コードから呼ばれる） */
#ifndef PPS_HOST_H
#define PPS_HOST_H

#include <stdbool.h>
#include <stdint.h>

#include "pps_vm.h"

void host_write_str(const char *s, uint32_t len); /* 改行しない。NUL 終端はない */
uint32_t host_millis(void);
int32_t host_test_add(int32_t a, int32_t b);

#endif
