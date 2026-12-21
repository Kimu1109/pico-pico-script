/* 署名の検証（vm/port/sign）のテスト。tests/sign/vectors.txt の各行を pps_sign_verify に通し、
 * ok の列と結果が一致することを確かめる。そのほか、16 進の読み取り・NULL・長さの境界。 */
#include "pps_sign.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int hexval(int c)
{
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

/* 空白の前までの 16 進を bytes に読む。"-" は空。読んだバイト数、誤りは -1。p は次の空白の位置まで進む */
static long read_hex(const char **p, unsigned char *out, size_t max)
{
    size_t n = 0;
    if (**p == '-') {
        (*p)++;
        return 0;
    }
    while (hexval((unsigned char)**p) >= 0) {
        int hi = hexval((unsigned char)(*p)[0]);
        int lo = hexval((unsigned char)(*p)[1]);
        if (lo < 0 || n >= max) return -1;
        out[n++] = (unsigned char)(hi * 16 + lo);
        *p += 2;
    }
    return (long)n;
}

int main(int argc, char **argv)
{
    FILE *f;
    char line[4096];
    int fails = 0, cases = 0;
    unsigned char zero_pub[32] = {0};

    if (argc != 2) {
        fprintf(stderr, "usage: %s vectors.txt\n", argv[0]);
        return 2;
    }
    f = fopen(argv[1], "r");
    if (f == NULL) {
        fprintf(stderr, "cannot open %s\n", argv[1]);
        return 2;
    }
    while (fgets(line, sizeof line, f) != NULL) {
        unsigned char seed[32], pub[32], msg[1100], sig[64];
        const char *p = line;
        long nm;
        int expect, got;
        if (line[0] == '#' || line[0] == '\n') continue;
        if (read_hex(&p, seed, sizeof seed) != 32 || *p++ != ' ' || read_hex(&p, pub, sizeof pub) != 32 || *p++ != ' ') {
            fprintf(stderr, "bad line: %s", line);
            return 2;
        }
        nm = read_hex(&p, msg, sizeof msg);
        if (nm < 0 || *p++ != ' ' || read_hex(&p, sig, sizeof sig) != 64 || *p++ != ' ') {
            fprintf(stderr, "bad line: %s", line);
            return 2;
        }
        expect = *p - '0';
        got = pps_sign_verify(pub, msg, (size_t)nm, sig);
        cases++;
        if (got != expect) {
            fprintf(stderr, "case %d: expected %d, got %d\n", cases, expect, got);
            fails++;
        }
    }
    fclose(f);

    /* 全部 0 の公開鍵・署名は通らない。NULL や、msg が NULL で長さがあるのも 0 */
    {
        unsigned char sig[64] = {0};
        if (pps_sign_verify(zero_pub, (const uint8_t *)"", 0, sig) != 0) { fprintf(stderr, "zero key accepted\n"); fails++; }
        if (pps_sign_verify(NULL, (const uint8_t *)"", 0, sig) != 0) { fprintf(stderr, "NULL pub accepted\n"); fails++; }
        if (pps_sign_verify(zero_pub, NULL, 5, sig) != 0) { fprintf(stderr, "NULL msg accepted\n"); fails++; }
    }
    /* 16 進の読み取り */
    {
        unsigned char k[32];
        const char *good = "00112233445566778899aabbccddeeff00112233445566778899AABBCCDDEEFF";
        if (!pps_sign_parse_hex(good, k) || k[0] != 0x00 || k[15] != 0xff || k[31] != 0xff) { fprintf(stderr, "parse_hex good\n"); fails++; }
        if (pps_sign_parse_hex("0011", k)) { fprintf(stderr, "parse_hex short\n"); fails++; }
        if (pps_sign_parse_hex("zz112233445566778899aabbccddeeff00112233445566778899AABBCCDDEEFF", k)) { fprintf(stderr, "parse_hex bad char\n"); fails++; }
        if (pps_sign_parse_hex("00112233445566778899aabbccddeeff00112233445566778899AABBCCDDEEFF00", k)) { fprintf(stderr, "parse_hex long\n"); fails++; }
    }
    if (cases < 40) {
        fprintf(stderr, "too few cases: %d\n", cases);
        return 1;
    }
    printf("sign: %d cases, %d failures\n", cases, fails);
    return fails != 0;
}
