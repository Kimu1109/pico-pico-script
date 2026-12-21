/*
 * main.c — pico-pico-script の VM を載せる最小のポート（docs/porting.md）
 *
 *   pps_template <module.ppb> [export]
 *
 * 新しいマイコン・RTOS に移植するときは、このファイルを写して、次の 3 か所をボードに合わせる：
 *   1. ネイティブ関数（port_write_str の出力先、port_millis・port_micros の時計、port_delay_ms の待ち方、
 *      port_read_byte の入力元）
 *   2. モジュールの置き場所（ここではファイルから読む。マイコンでは Flash 上の配列を指せばよい）
 *   3. バッファの大きさ（下の #define。docs/porting.md §3）
 * VM 本体（vm/src）は C99 で、malloc も printf も使わない。stdio はこのポート側だけが使う。
 */
#include <inttypes.h>
#include <stdio.h>
#include <string.h>
#include <time.h>

#include "natives_bind.h" /* ppsbind が natives.pico から生成した port_natives[] */
#include "port.h"
#include "pps_vm.h"

/* ---- 3. バッファ（すべて静的。VM は中で確保しない） ---- */
#define STACK_CELLS 256u     /* 値スタック（4 バイト × セル） */
#define MAX_FRAMES  32u      /* 呼び出しの深さ（8 バイト × フレーム） */
#define RAM_SIZE    8192u    /* グローバル変数＋ローカルの配列・構造体（フレーム領域）。4 の倍数 */
#define MAX_SLOTS   16u      /* モジュールが使うネイティブ関数の数の上限（4 バイト × スロット） */
#define VERIFY_BUF  2048u    /* 検証の作業領域（いちばん長い関数のコードのバイト数以上） */
#define MODULE_MAX  16384u

static uint32_t      g_stack[STACK_CELLS];
static uint8_t       g_frames[MAX_FRAMES * PPS_FRAME_SIZE];
static uint32_t      g_ram[RAM_SIZE / 4u];          /* 4 バイト境界に置く */
static pps_native_fn g_slots[MAX_SLOTS];
static uint8_t       g_verify[VERIFY_BUF];
static uint32_t      g_module[MODULE_MAX / 4u];     /* 4 バイト境界に置く */
static pps_vm        g_vm;

/* ---- 1. ネイティブ関数（natives.pico の宣言に対応） ---- */
void port_write_str(const char *s, uint32_t len) { fwrite(s, 1, len, stdout); }
uint32_t port_millis(void)
{
    /* ボードの起動からのミリ秒に置き換える（SysTick など）。ここでは標準 C の clock() で代用する */
    return (uint32_t)((uint64_t)clock() * 1000u / CLOCKS_PER_SEC);
}
uint32_t port_micros(void)
{
    /* ボードのマイクロ秒のタイマーに置き換える（u32 でラップしてよい） */
    return (uint32_t)((uint64_t)clock() * 1000000u / CLOCKS_PER_SEC);
}
void port_delay_ms(uint32_t ms)
{
    /* RTOS があればそのスリープ（vTaskDelay・usleep など）に置き換える。ここでは時計を回して待つ */
    uint32_t t0 = port_millis();
    while ((uint32_t)(port_millis() - t0) < ms) {
    }
}
int32_t port_read_byte(void)
{
    /* UART の受信バッファなどから 1 バイト返す。届いていなければ待たずに -1（標準 C には待たない読み方がないので、
       ここでは入力なし） */
    return -1;
}

static const char *status_name(pps_status s)
{
    switch (s) {
    case PPS_OK:       return "OK";
    case PPS_E_TRAP:   return "TRAP";
    case PPS_E_DIV0:   return "DIV0";
    case PPS_E_MEM:    return "MEM";
    case PPS_E_BOUNDS: return "BOUNDS";
    case PPS_E_OOM:    return "OOM";
    case PPS_E_STACK:  return "STACK";
    case PPS_E_BADMOD: return "BADMOD";
    case PPS_E_STOPPED: return "STOPPED";
    }
    return "?";
}

/* トラップの位置と呼び出し元。PC で `ppsdis prog.ppb --pc N` に渡すとソースの位置になる（spec/debug.md） */
static void report(const char *what, pps_status st)
{
    uint16_t lv;
    printf("%s: %s at pc=%" PRIu32, what, status_name(st), pps_trap_pc(&g_vm));
    if (st == PPS_E_TRAP) {
        printf(" arg=%u", (unsigned)pps_trap_arg(&g_vm));
    }
    printf("\n");
    for (lv = 1; lv < pps_trap_depth(&g_vm); lv++) {
        printf("  called from pc=%" PRIu32 "\n", pps_trap_caller_pc(&g_vm, lv));
    }
}

/* ---- 2. モジュールを読む（マイコンでは不要：Flash 上の .ppb を直接指す） ---- */
static uint32_t read_module(const char *path)
{
    FILE *f = fopen(path, "rb");
    size_t n;
    if (f == NULL) {
        return 0u;
    }
    n = fread(g_module, 1, sizeof(g_module), f);
    fclose(f);
    return (uint32_t)n;
}

int main(int argc, char **argv)
{
    pps_config cfg;
    pps_status st;
    uint32_t size;
    int32_t func;
    const char *entry = argc > 2 ? argv[2] : "main";

    if (argc < 2 || (size = read_module(argv[1])) == 0u) {
        printf("usage: %s <module.ppb> [export]\n", argv[0]);
        return 2;
    }

    /* VM を用意する（起動時に 1 回） */
    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = g_stack;               cfg.stack_cells = STACK_CELLS;
    cfg.frames = g_frames;             cfg.max_frames = MAX_FRAMES;
    cfg.ram = (uint8_t *)g_ram;        cfg.ram_size = RAM_SIZE;
    cfg.natives = port_natives;        cfg.n_natives = port_natives_count;
    cfg.natives_sorted = 1;            /* ppsbind の表は name_hash 順なので二分探索できる */
    cfg.native_slots = g_slots;        cfg.max_slots = MAX_SLOTS;
    cfg.verify_buf = g_verify;         cfg.verify_buf_size = VERIFY_BUF;
    st = pps_vm_init(&g_vm, &cfg);
    if (st != PPS_OK) {
        printf("pps_vm_init: %s\n", status_name(st));
        return 1;
    }

    /* モジュールを検証してロードし、グローバルを初期化する（__init を実行） */
    st = pps_load(&g_vm, (const uint8_t *)g_module, size);
    if (st != PPS_OK) {
        report("load failed", st);
        return 1;
    }

    /* エクスポートした関数を名前で引いて呼ぶ。周期的に呼ぶなら、番号を覚えておいて pps_call だけを繰り返す */
    func = pps_find_export(&g_vm, entry);
    if (func < 0) {
        printf("export not found: %s\n", entry);
        return 1;
    }
    /* スクリプトが走り続けるなら、割り込み（ボタン・タイマー）やほかのタスクから pps_request_stop(&g_vm) を呼ぶと、
       次の後ろへの分岐か CALL で PPS_E_STOPPED になって戻る。port_delay_ms も pps_stop_requested(&g_vm) を見て早く戻すとよい */
    st = pps_call(&g_vm, (uint16_t)func, NULL, 0, NULL, 0);
    if (st != PPS_OK) {
        report("trap", st);
        return 1;
    }
    return 0;
}
