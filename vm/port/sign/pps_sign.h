/* 署名の検証（DESIGN.md §10.12、§9 の 22）。RFC 8032 の Ed25519 の検証だけ（署名・鍵の生成は PC 側の `pps sign`）。
 * ポートの任意の部品で、VM 本体（vm/src）は使わない・変えない。C99、malloc なし、スタックは約 3KB。 */
#ifndef PPS_SIGN_H
#define PPS_SIGN_H

#include <stddef.h>
#include <stdint.h>

#define PPS_SIGN_PUBKEY_SIZE 32u
#define PPS_SIGN_SIG_SIZE 64u

/* sig（64 B）が、公開鍵 pub（32 B）の持ち主による msg（len バイト）の署名なら 1、そうでなければ 0。
 * 署名の S が L 以上のもの（RFC 8032 の 5.1.7）、公開鍵・R が曲線の上にない形も 0。 */
int pps_sign_verify(const uint8_t *pub, const uint8_t *msg, size_t len, const uint8_t *sig);

/* 公開鍵の 16 進 64 文字（大文字小文字どちらも）を 32 B にする。成功で 1、長さや文字が違えば 0 */
int pps_sign_parse_hex(const char *hex, uint8_t *out32);

#endif
