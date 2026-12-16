/*
 * verify.c — ロード時検証（spec/bytecode.md §6 の手順5・6）
 *
 * TS_TRUSTED_BYTECODE を定義すると、この検証は省かれる。
 * P0：枠だけ。本体は P2 で実装する。
 */
#include "ts_internal.h"

#ifndef TS_TRUSTED_BYTECODE
/* C99 では空の翻訳単位が許されないため、P2 で実装するまでの仮の宣言 */
typedef int ts_verify_placeholder;
#else
typedef int ts_verify_disabled;
#endif
