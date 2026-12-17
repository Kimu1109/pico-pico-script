/*
 * ppd.h — デバッグ情報 .ppd（spec/debug.md）を読んで pc をソースの位置にする（pps_run 用）
 */
#ifndef PPS_PPD_H
#define PPS_PPD_H

#include <stdint.h>

typedef struct ppd ppd;

/* path の .ppd を読む。読めない・形式が違う・module のハッシュと合わなければ NULL（why に理由） */
ppd *ppd_load(const char *path, const uint8_t *module, uint32_t size, const char **why);
void ppd_free(ppd *d);
/* "NAME (file:line:col)" か "NAME"（位置が分からない）か "pc=N"（関数も分からない）を buf に書く */
void ppd_describe(const ppd *d, uint32_t pc, char *buf, unsigned bufsize);

#endif
