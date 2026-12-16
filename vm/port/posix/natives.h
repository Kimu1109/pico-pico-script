/*
 * natives.h — posix ポートがテスト用に提供するネイティブ関数（DESIGN.md §8）
 */
#ifndef TS_POSIX_NATIVES_H
#define TS_POSIX_NATIVES_H

#include "ts_vm.h"

/* name_hash を計算して表を返す。*n に要素数を書く。 */
const ts_native_def *ts_posix_natives(uint16_t *n);

#endif
