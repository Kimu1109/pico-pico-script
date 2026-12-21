/* 署名つきの入れ物 .ppbs（DESIGN.md §10.12）。.ppb の形式（spec/bytecode.md）は変えず、外側に包む：
 *
 *   0   "PPSG"
 *   4   u8  版（1）
 *   5   u8[3] 0（予約。0 でなければ拒否）
 *   8   u32 本体の長さ（リトルエンディアン）
 *   12  本体（.ppb）
 *   12+長さ  Ed25519 の署名 64 B。署名は先頭から本体の終わりまでの全体（ヘッダも含む）にかける
 *
 * ホストは先に pps_signed_open で署名を確かめ、通った本体だけを pps_load に渡す。 */
#ifndef PPS_SIGNED_H
#define PPS_SIGNED_H

#include <stddef.h>
#include <stdint.h>

#define PPS_SIGNED_HEADER 12u

enum {
    PPS_SIGNED_OK = 0,            /* 署名が正しい。*body と *body_len に本体 */
    PPS_SIGNED_NOT_SIGNED = 1,    /* "PPSG" で始まらない（ふつうの .ppb など）。何も確かめていない */
    PPS_SIGNED_BAD_FORMAT = -1,   /* "PPSG" だが形が違う（版・予約・長さ） */
    PPS_SIGNED_BAD_SIG = -2       /* 署名が合わない */
};

/* data（size バイト）を調べる。pub は公開鍵（32 B）。OK のときだけ body・body_len を書く */
int pps_signed_open(const uint8_t *data, size_t size, const uint8_t *pub, const uint8_t **body, size_t *body_len);

/* data が "PPSG" で始まるか（署名は確かめない） */
int pps_signed_is_container(const uint8_t *data, size_t size);

#endif
