/*
 * bench_host.c — PC で Lua 5.4 と比べる（bench.h を参照）
 *
 *   bench_host [-r REPEAT]     各処理を REPEAT 回（既定 5）走らせ、run の最小時間を表にする
 *
 * 終了コード：0 = すべて成功して結果が一致、1 = 失敗か不一致
 */
#define _POSIX_C_SOURCE 199309L
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "bench.h"

static uint32_t now_us(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint32_t)((uint64_t)ts.tv_sec * 1000000u + (uint64_t)ts.tv_nsec / 1000u);
}

int main(int argc, char **argv)
{
    static const struct bench_clock clk = { now_us, 1000000u };
    unsigned repeat = 5u, i, bits;
    const char *lua;
    int all_ok = 1;

    if (argc == 3 && strcmp(argv[1], "-r") == 0) {
        repeat = (unsigned)strtoul(argv[2], NULL, 10);
    } else if (argc != 1) {
        fprintf(stderr, "usage: %s [-r REPEAT]\n", argv[0]);
        return 1;
    }
    lua = bench_lua_release(&bits);
    printf("pico-pico-script vs %s (lua_Integer %u bit), sizeof(pps_vm) = %u B, repeat %u\n", lua, bits,
           (unsigned)bench_sizeof_pps_vm(), repeat);
    printf("%-8s %9s %-4s %7s %9s %10s %8s %8s %11s\n", "workload", "n", "vm", "code B", "load us", "run us",
           "ram B", "ramld B", "result");
    for (i = 0; i < bench_n_workloads; i++) {
        struct bench_result r;
        int ok = bench_run(&bench_workloads[i], &clk, 0, repeat, &r);
        const struct bench_side *sides[2] = { &r.pps, &r.lua };
        static const char *const names[2] = { "pps", "lua" };
        unsigned k;
        for (k = 0; k < 2u; k++) {
            const struct bench_side *s = sides[k];
            if (!s->ok) {
                printf("%-8s %9" PRId32 " %-4s FAILED\n", r.w->name, r.n, names[k]);
                continue;
            }
            printf("%-8s %9" PRId32 " %-4s %7" PRIu32 " %9" PRIu32 " %10" PRIu32 " %8" PRIu32 " %8" PRIu32
                   " %11" PRId32 "\n",
                   r.w->name, r.n, names[k], s->code, s->load_us, s->run_us, s->ram, s->ram_load, s->result);
        }
        if (!ok) {
            printf("%-8s MISMATCH or FAILED\n", r.w->name);
            all_ok = 0;
        }
    }
    return all_ok ? 0 : 1;
}
