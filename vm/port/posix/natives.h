/*
 * natives.h — posix ポートがテスト用に提供するネイティブ関数（DESIGN.md §8）
 */
#ifndef PPS_POSIX_NATIVES_H
#define PPS_POSIX_NATIVES_H

#include "pps_vm.h"

/* name_hash を計算して表を返す。*n に要素数を書く。 */
const pps_native_def *pps_posix_natives(uint16_t *n);

#endif
