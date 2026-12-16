/*
 * natives.h — posix ポートがテスト用に提供するネイティブ関数（DESIGN.md §8）
 */
#ifndef PPS_POSIX_NATIVES_H
#define PPS_POSIX_NATIVES_H

#include "pps_vm.h"

/* name_hash と sig を計算し、name_hash の昇順に並べた表を返す（natives_sorted = 1 で使う）。
   *n に要素数を書く。失敗したら NULL。 */
const pps_native_def *pps_posix_natives(uint16_t *n);

#endif
