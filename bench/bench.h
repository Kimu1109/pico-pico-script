/*
 * bench.h — Lua 5.4 との比較（DESIGN.md §8 の P5）
 *
 * 同じ処理を pico-pico-script と Lua で走らせ、コードの大きさ・ロードと実行の時間・RAM を測る。
 * PC（bench_host.c）と NuttX（vm/port/nuttx の `pps bench`）で共用する。ホストは時計だけを渡す。
 * 処理の中身は bench/workloads/、その埋め込み（bench_data.c）は ppsctest bench-embed で作る。
 */
#ifndef PPS_BENCH_H
#define PPS_BENCH_H

#include <stddef.h>
#include <stdint.h>

struct bench_workload {
    const char    *name;
    const uint8_t *ppb;        /* コンパイル済みのモジュール（4 バイト境界） */
    uint32_t       ppb_size;
    const char    *lua;        /* Lua のソース */
    uint32_t       lua_size;
    int32_t        n_host;     /* run(n) に渡す繰り返し回数（PC 向け） */
    int32_t        n_device;   /* 同（マイコン向け） */
};

extern const struct bench_workload bench_workloads[];
extern const unsigned bench_n_workloads;

/* 時計。now は単調増加するカウンタ（ラップしてよい）、freq はその 1 秒あたりのカウント数 */
struct bench_clock {
    uint32_t (*now)(void);
    uint32_t freq;
};

struct bench_side {
    int      ok;         /* 0 ならロードか実行に失敗 */
    int32_t  result;     /* run(n) の戻り値（pps と Lua で一致するはず） */
    uint32_t code;       /* コードの大きさ（pps は .ppb、Lua は lua_dump で strip したチャンク）[B] */
    uint32_t load_us;    /* VM の初期化＋ロード（Lua はチャンクの読み込みと最上位の実行）[µs] */
    uint32_t run_us;     /* run(n) 1 回の時間。repeat 回のうちの最小 [µs] */
    uint32_t ram;        /* 実行中に使う RAM [B]（下の注を参照） */
    uint32_t ram_load;   /* ロード時のピーク [B] */
};

/*
 * RAM の数え方：
 *   pps：sizeof(pps_vm)＋グローバル＋値スタックと呼び出しスタックの最大使用量＋ネイティブの対応表。
 *        ram_load はそれに検証用バッファの最大使用量を足したもの。
 *   Lua：lua_Alloc を通したヒープの最大使用量（lua_newstate から run の終わりまで。malloc の管理領域は含まない）。
 *        ram は、毎回 run の直前に完全な GC をしてから run を走らせた間のピーク（回ごとの最大）。
 *   どちらも C のスタックは含まない。
 */

struct bench_result {
    const struct bench_workload *w;
    int32_t n;
    struct bench_side pps, lua;
};

/* 1 つの処理を両方で測る。device が 0 でなければ n_device、0 なら n_host を使う。
   戻り値：両方が成功し、結果が一致すれば 1 */
int bench_run(const struct bench_workload *w, const struct bench_clock *clk, int device, unsigned repeat,
              struct bench_result *r);

/* 表示用：計測に使った pps_vm の大きさと、Lua の版（"Lua 5.4.9"）と lua_Integer のビット数 */
size_t bench_sizeof_pps_vm(void);
const char *bench_lua_release(unsigned *int_bits);

#endif
