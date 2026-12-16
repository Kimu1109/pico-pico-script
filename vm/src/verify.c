/*
 * verify.c — ロード時検証（spec/bytecode.md §6 の手順5・6）
 *
 * TS_TRUSTED_BYTECODE を定義すると、この検証は省かれる。
 * P1 の時点では未実装で、常に TS_OK を返す（P2 で実装する）。
 */
#include "ts_internal.h"

#ifndef TS_TRUSTED_BYTECODE
ts_status ts_verify(const ts_vm *vm)
{
    (void)vm;
    return TS_OK; /* TODO(P2): 命令境界・ジャンプ先・オペランド範囲・スタック深さの検証 */
}
#else
typedef int ts_verify_disabled; /* C99 では空の翻訳単位が許されない */
#endif
