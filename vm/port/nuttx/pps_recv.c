/*
 * pps_recv.c — pps recv：標準入力から base64＋CRC32 でモジュールを受け取る（形は pps_recv.h）
 *
 * NuttX のホスト側のコード（VM 本体の制約 DESIGN.md §7 は vm/src にだけ適用）。PC でも tests/ からビルドして試す。
 */
#include <fcntl.h>
#include <inttypes.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "pps_recv.h"

#define LINE_MAX_LEN 160 /* これより長い行は分けて読む（base64 の解読は行をまたいでよい） */

uint32_t pps_crc32(uint32_t crc, const uint8_t *p, uint32_t n)
{
    uint32_t i;
    int k;
    crc = ~crc;
    for (i = 0; i < n; i++) {
        crc ^= p[i];
        for (k = 0; k < 8; k++) {
            crc = (crc >> 1) ^ (0xEDB88320u & (0u - (crc & 1u)));
        }
    }
    return ~crc;
}

static int b64_value(int c)
{
    if (c >= 'A' && c <= 'Z') {
        return c - 'A';
    }
    if (c >= 'a' && c <= 'z') {
        return c - 'a' + 26;
    }
    if (c >= '0' && c <= '9') {
        return c - '0' + 52;
    }
    if (c == '+') {
        return 62;
    }
    if (c == '/') {
        return 63;
    }
    return -1;
}

struct sink {
    const char *path; /* NULL ならバッファ */
    int         fd;
    uint8_t    *buf;
    uint32_t    cap;
    uint32_t    len;    /* 予告された長さ */
    uint32_t    got;    /* 受け取ったバイト数 */
    uint32_t    crc;
    uint8_t     chunk[64]; /* ファイルに書く前にためる */
    uint32_t    n_chunk;
};

static int flush_chunk(struct sink *s)
{
    uint32_t off = 0;
    while (off < s->n_chunk) {
        ssize_t w = write(s->fd, s->chunk + off, s->n_chunk - off);
        if (w <= 0) {
            return 0;
        }
        off += (uint32_t)w;
    }
    s->n_chunk = 0;
    return 1;
}

/* 1 バイト受け取る。長さを超えたら 0 */
static int put_byte(struct sink *s, uint8_t b)
{
    if (s->got >= s->len) {
        return 0;
    }
    s->crc = pps_crc32(s->crc, &b, 1);
    if (s->path == NULL) {
        s->buf[s->got] = b;
    } else {
        s->chunk[s->n_chunk++] = b;
        if (s->n_chunk == sizeof(s->chunk) && !flush_chunk(s)) {
            return 0;
        }
    }
    s->got++;
    return 1;
}

static int fail(FILE *out, struct sink *s, const char *why)
{
    if (s->path != NULL && s->fd >= 0) {
        close(s->fd);
        s->fd = -1;
        unlink(s->path);
    }
    fprintf(out, "pps recv: error: %s\n", why);
    fflush(out);
    return 1;
}

/* エラーのあと、送り手が続けて送ってくる行を "end" まで読み捨てる（NSH にコマンドとして渡さないため） */
static void drain(FILE *in)
{
    char l[LINE_MAX_LEN];
    while (fgets(l, sizeof(l), in) != NULL) {
        size_t n = strlen(l);
        while (n > 0 && (l[n - 1] == '\n' || l[n - 1] == '\r')) {
            l[--n] = '\0';
        }
        if (strcmp(l, "end") == 0) {
            break;
        }
    }
}

/* 行末の CR・LF を取る */
static void chomp(char *l)
{
    size_t n = strlen(l);
    while (n > 0 && (l[n - 1] == '\n' || l[n - 1] == '\r')) {
        l[--n] = '\0';
    }
}

int pps_recv(FILE *in, FILE *out, const char *path, uint8_t *buf, uint32_t cap, uint32_t *size)
{
    char line[LINE_MAX_LEN];
    struct sink s;
    uint32_t quad = 0, n_quad = 0, n_pad = 0, want_crc;
    unsigned long len_ul, crc_ul;
    char *end;

    memset(&s, 0, sizeof(s));
    s.path = path;
    s.fd = -1;
    s.buf = buf;
    s.cap = cap;
    *size = 0;

    fprintf(out, "pps recv: ready\n");
    fflush(out);

    /* 見出し。空の行は読み飛ばす */
    do {
        if (fgets(line, sizeof(line), in) == NULL) {
            return fail(out, &s, "no header");
        }
        chomp(line);
    } while (line[0] == '\0');
    if (strncmp(line, "PPB ", 4) != 0) {
        { int r_ = fail(out, &s, "bad header"); drain(in); return r_; }
    }
    len_ul = strtoul(line + 4, &end, 10);
    if (end == line + 4 || *end != ' ') {
        { int r_ = fail(out, &s, "bad header"); drain(in); return r_; }
    }
    crc_ul = strtoul(end + 1, &end, 16);
    if (*end != '\0' || len_ul > 0xFFFFFFFFul || crc_ul > 0xFFFFFFFFul) {
        { int r_ = fail(out, &s, "bad header"); drain(in); return r_; }
    }
    s.len = (uint32_t)len_ul;
    want_crc = (uint32_t)crc_ul;
    if (path == NULL && s.len > cap) {
        fprintf(out, "pps recv: error: %" PRIu32 " bytes is larger than the buffer (%" PRIu32 ")\n", s.len, cap);
        fflush(out);
        drain(in);
        return 1;
    }
    if (path != NULL) {
        s.fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
        if (s.fd < 0) {
            fprintf(out, "pps recv: error: cannot create %s\n", path);
            fflush(out);
            drain(in);
            return 1;
        }
    }

    for (;;) {
        const char *p;
        if (fgets(line, sizeof(line), in) == NULL) {
            return fail(out, &s, "unexpected end of input");
        }
        chomp(line);
        if (strcmp(line, "end") == 0) {
            break;
        }
        for (p = line; *p != '\0'; p++) {
            int v;
            if (*p == ' ' || *p == '\t') {
                continue;
            }
            if (*p == '=') {
                if (n_quad < 2) {
                    { int r_ = fail(out, &s, "bad base64"); drain(in); return r_; }
                }
                n_pad++;
                v = 0;
            } else {
                v = b64_value((unsigned char)*p);
                if (v < 0 || n_pad > 0) {
                    { int r_ = fail(out, &s, "bad base64"); drain(in); return r_; }
                }
            }
            quad = (quad << 6) | (uint32_t)v;
            if (++n_quad == 4) {
                uint32_t k, n_bytes = 3u - n_pad;
                for (k = 0; k < n_bytes; k++) {
                    if (!put_byte(&s, (uint8_t)(quad >> (16u - 8u * k)))) {
                        { int r_ = fail(out, &s, s.got >= s.len ? "more data than the header says" : "write failed"); drain(in); return r_; }
                    }
                }
                quad = 0;
                n_quad = 0;
                if (n_pad > 0) {
                    n_pad = 3; /* = の後ろに続きがあれば誤り */
                }
            }
        }
    }
    if (n_quad != 0) {
        return fail(out, &s, "bad base64");
    }
    if (s.got != s.len) {
        return fail(out, &s, "length mismatch");
    }
    if (s.crc != want_crc) {
        return fail(out, &s, "CRC mismatch");
    }
    if (path != NULL) {
        int ok = flush_chunk(&s);
        ok = close(s.fd) == 0 && ok;
        s.fd = -1;
        if (!ok) {
            unlink(path);
            fprintf(out, "pps recv: error: write failed\n");
            fflush(out);
            return 1;
        }
    }
    *size = s.got;
    fprintf(out, "pps recv: ok %" PRIu32 " bytes\n", s.got);
    fflush(out);
    return 0;
}
