/*
 * pps_recv.h — pps recv：標準入力からモジュールを受け取る（docs/DESIGN.md §10.3・§8 P14、手順は README.md）
 *
 * PC の pps upload が送る形（1 行ずつ、行末は LF。CR は読み飛ばす）：
 *
 *   PPB <長さ（10 進）> <CRC32（16 進 8 桁）>
 *   <base64 の行>...        （RFC 4648 の base64。行の長さは自由、最後だけ = で埋める）
 *   end
 *
 * エラーのあとは、送り手の残りの行がシェルに渡らないよう "end" の行まで読み捨ててから戻る。
 *
 * こちらは始めに "pps recv: ready"、終わりに "pps recv: ok N bytes" か "pps recv: error: 理由" を 1 行で返す。
 * CRC32 は zlib・PNG と同じもの（多項式 0xEDB88320、初期値と最後の反転は 0xFFFFFFFF）。
 */
#ifndef PPS_RECV_H
#define PPS_RECV_H

#include <stdint.h>
#include <stdio.h>

/* in から受け取る。path が NULL なら buf（cap バイト）に、そうでなければファイル path に書く（失敗したら消す）。
 * 受け取ったバイト数を *size に入れて 0、失敗なら 1 を返す。結果の行は out に書く */
int pps_recv(FILE *in, FILE *out, const char *path, uint8_t *buf, uint32_t cap, uint32_t *size);

uint32_t pps_crc32(uint32_t crc, const uint8_t *p, uint32_t n);

#endif
