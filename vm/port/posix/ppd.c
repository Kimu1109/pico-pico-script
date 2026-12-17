/*
 * ppd.c — デバッグ情報 .ppd（spec/debug.md §1）の読み込みと pc の引き当て（pps_run 用）
 *
 * ポート側なので malloc・stdio を使ってよい（VM 本体では禁止）。
 */
#include "ppd.h"

#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    uint32_t start;
    char *name;
} ppd_func;

typedef struct {
    uint32_t pc, line, col;
    uint32_t file;
} ppd_line;

struct ppd {
    char **files;
    uint32_t n_files;
    ppd_func *funcs;
    uint32_t n_funcs;
    ppd_line *lines;
    uint32_t n_lines;
};

static char *dup_str(const char *s)
{
    size_t n = strlen(s) + 1u;
    char *p = malloc(n);
    if (p != NULL) {
        memcpy(p, s, n);
    }
    return p;
}

/* 配列の末尾に 1 要素ぶんの場所を作る（倍々に伸ばす） */
static void *grow(void *arr, uint32_t n, size_t elem)
{
    if ((n & (n - 1u)) == 0u) { /* n が 0 か 2 の累乗なら伸ばす */
        return realloc(arr, (n == 0u ? 8u : (size_t)n * 2u) * elem);
    }
    return arr;
}

void ppd_free(ppd *d)
{
    uint32_t i;
    if (d == NULL) {
        return;
    }
    for (i = 0; i < d->n_files; i++) {
        free(d->files[i]);
    }
    for (i = 0; i < d->n_funcs; i++) {
        free(d->funcs[i].name);
    }
    free(d->files);
    free(d->funcs);
    free(d->lines);
    free(d);
}

static uint32_t fnv1a(const uint8_t *p, uint32_t n)
{
    uint32_t h = 2166136261u;
    uint32_t i;
    for (i = 0; i < n; i++) {
        h = (h ^ p[i]) * 16777619u;
    }
    return h;
}

/* 行末の改行（LF・CR LF）を取る */
static void chomp(char *s)
{
    size_t n = strlen(s);
    while (n > 0u && (s[n - 1u] == '\n' || s[n - 1u] == '\r')) {
        s[--n] = '\0';
    }
}

/* "KEY N rest" の rest（数の後の 1 つの空白の次）。なければ NULL */
static const char *after_field(const char *s)
{
    const char *sp = strchr(s, ' ');
    return sp == NULL ? NULL : sp + 1;
}

ppd *ppd_load(const char *path, const uint8_t *module, uint32_t size, const char **why)
{
    char buf[4096];
    FILE *f = fopen(path, "r");
    ppd *d;
    int seen_ver = 0, seen_hash = 0;

    if (f == NULL) {
        *why = "cannot open";
        return NULL;
    }
    d = calloc(1, sizeof(*d));
    if (d == NULL) {
        fclose(f);
        *why = "out of memory";
        return NULL;
    }
    *why = NULL;
    while (fgets(buf, sizeof(buf), f) != NULL) {
        unsigned long a, b, c, e;
        chomp(buf);
        if (buf[0] == '\0' || buf[0] == '#') {
            continue;
        }
        if (!seen_ver) {
            if (strcmp(buf, "ppd 1") != 0) {
                *why = "not a version 1 .ppd";
                break;
            }
            seen_ver = 1;
        } else if (strncmp(buf, "ppb ", 4) == 0) {
            if (sscanf(buf + 4, "%lx", &a) != 1 || (uint32_t)a != fnv1a(module, size)) {
                *why = "does not match the module (rebuild with ppsc -g)";
                break;
            }
            seen_hash = 1;
        } else if (strncmp(buf, "file ", 5) == 0) {
            const char *name = after_field(buf + 5);
            if (sscanf(buf + 5, "%lu", &a) != 1 || a != d->n_files || name == NULL) {
                *why = "bad file record";
                break;
            }
            d->files = grow(d->files, d->n_files, sizeof(char *));
            if (d->files == NULL || (d->files[d->n_files] = dup_str(name)) == NULL) {
                *why = "out of memory";
                break;
            }
            d->n_files++;
        } else if (strncmp(buf, "func ", 5) == 0) {
            const char *name = after_field(buf + 5);
            name = name == NULL ? NULL : after_field(name);
            if (sscanf(buf + 5, "%lu %lx", &a, &b) != 2 || name == NULL) {
                *why = "bad func record";
                break;
            }
            d->funcs = grow(d->funcs, d->n_funcs, sizeof(ppd_func));
            if (d->funcs == NULL || (d->funcs[d->n_funcs].name = dup_str(name)) == NULL) {
                *why = "out of memory";
                break;
            }
            d->funcs[d->n_funcs].start = (uint32_t)b;
            d->n_funcs++;
        } else if (strncmp(buf, "line ", 5) == 0) {
            if (sscanf(buf + 5, "%lx %lu %lu %lu", &a, &b, &c, &e) != 4 || b >= d->n_files) {
                *why = "bad line record";
                break;
            }
            d->lines = grow(d->lines, d->n_lines, sizeof(ppd_line));
            if (d->lines == NULL) {
                *why = "out of memory";
                break;
            }
            d->lines[d->n_lines].pc = (uint32_t)a;
            d->lines[d->n_lines].file = (uint32_t)b;
            d->lines[d->n_lines].line = (uint32_t)c;
            d->lines[d->n_lines].col = (uint32_t)e;
            d->n_lines++;
        }
        /* 知らないキーワードは読み飛ばす（spec/debug.md §1） */
    }
    fclose(f);
    if (*why == NULL && !(seen_ver && seen_hash)) {
        *why = "incomplete .ppd";
    }
    if (*why != NULL) {
        ppd_free(d);
        return NULL;
    }
    return d;
}

void ppd_describe(const ppd *d, uint32_t pc, char *buf, unsigned bufsize)
{
    const ppd_func *fn = NULL;
    const ppd_line *ln = NULL;
    uint32_t i;

    if (d != NULL) {
        for (i = 0; i < d->n_funcs; i++) {
            if (d->funcs[i].start <= pc && (fn == NULL || d->funcs[i].start > fn->start)) {
                fn = &d->funcs[i];
            }
        }
        for (i = 0; i < d->n_lines; i++) {
            if (d->lines[i].pc <= pc && (ln == NULL || d->lines[i].pc > ln->pc)) {
                ln = &d->lines[i];
            }
        }
    }
    if (fn == NULL) {
        snprintf(buf, bufsize, "pc=%" PRIu32, pc);
    } else if (ln == NULL || ln->pc < fn->start) {
        snprintf(buf, bufsize, "%s", fn->name);
    } else {
        snprintf(buf, bufsize, "%s (%s:%" PRIu32 ":%" PRIu32 ")", fn->name, d->files[ln->file], ln->line, ln->col);
    }
}
