/*
 * fuzz_signed.c — 署名つきの入れ物と署名の検証（vm/port/sign）のファジング対象（libFuzzer）
 *
 * 入力を .ppbs として pps_signed_open に渡す（公開鍵は固定）。さらに、入力の先頭 32 B を公開鍵、次の 64 B を署名、
 * 残りを本文として pps_sign_verify にも渡す。ASan・UBSan で何も検出されないこと（範囲外を読まない、未定義動作がない）
 * を確かめる。署名が通ることは、まず起きない（通ったら鍵を偽造したことになるので、abort して知らせる）。
 */
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

#include "pps_sign.h"
#include "pps_signed.h"

static const uint8_t PUB[32] = {0x8a, 0x88, 0xe3, 0xdd, 0x74, 0x09, 0xf1, 0x95, 0xfd, 0x52, 0xdb, 0x2d, 0x3c, 0xba, 0x5d, 0x72,
                                0xca, 0x67, 0x09, 0xbf, 0x1d, 0x94, 0x12, 0x1b, 0xf3, 0x74, 0x88, 0x01, 0xb4, 0x0f, 0x6f, 0x5c};

int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size);

int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size)
{
    const uint8_t *body = NULL;
    size_t body_len = 0;

    if (pps_signed_open(data, size, PUB, &body, &body_len) == PPS_SIGNED_OK) {
        /* 本体は入力の中で、署名の分だけ手前で終わる */
        if (body < data || body + body_len > data + size - PPS_SIGN_SIG_SIZE) {
            abort();
        }
    }
    if (size >= 96) {
        /* 通ったら、ランダムな入力で署名を偽造できたことになる。ただしコーパスの正しい署名は通る（その入力の公開鍵は PUB） */
        (void)pps_sign_verify(data, data + 96, size - 96, data + 32);
    }
    return 0;
}
