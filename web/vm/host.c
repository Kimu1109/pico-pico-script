/*
 * host.c — ブラウザ（WebAssembly）用のポート（docs/DESIGN.md §5.2、docs/porting.md）
 *
 * vm/src と一緒に clang --target=wasm32 で libc なしでビルドする（web/build.sh）。
 * JavaScript（web/playground/worker.js）は次の順に呼ぶ：
 *   1. web_module_buf() の番地に .ppb を書き、web_load(size)
 *   2. web_name_buf() に export の名前（NUL 終端）を書き、web_find() で番号を引き、web_call(番号)
 *   3. トラップなら web_trap_pc() などで位置と呼び出し元を読む
 * ネイティブ関数（board.pico）は ppsbind が作った board_natives[] で、中身は JavaScript から import する（board.h）。
 */
#include <string.h>

#include "board_bind.h"
#include "board.h"
#include "pps_event.h"
#include "pps_vm.h"

#define WEB_EXPORT(name) __attribute__((export_name(name)))

/* バッファ（すべて静的）。ブラウザなので posix ポートより大きめに取る */
#define STACK_CELLS 1024u
#define MAX_FRAMES  256u
#define RAM_SIZE    65536u
#define MAX_SLOTS   64u   /* 数学のネイティブ 27 個（std/math_libm.pico）とボードの関数を全部使っても足りる数 */
#define VERIFY_BUF  65536u
#define MODULE_MAX  262144u
#define NAME_MAX    64u

static uint32_t      g_stack[STACK_CELLS];
static uint8_t       g_frames[MAX_FRAMES * PPS_FRAME_SIZE];
static uint32_t      g_ram[RAM_SIZE / 4u];
static pps_native_fn g_slots[MAX_SLOTS];
static uint8_t       g_verify[VERIFY_BUF];
static uint32_t      g_module[MODULE_MAX / 4u];
static char          g_name[NAME_MAX];
static pps_vm        g_vm;
static int           g_ready;

WEB_EXPORT("web_module_buf") uint8_t *web_module_buf(void) { return (uint8_t *)g_module; }
WEB_EXPORT("web_module_max") uint32_t web_module_max(void) { return MODULE_MAX; }
WEB_EXPORT("web_name_buf") char *web_name_buf(void) { return g_name; }
WEB_EXPORT("web_name_max") uint32_t web_name_max(void) { return NAME_MAX; }

/* ---- 割り込み・イベント（std/event.pico、DESIGN.md §10.11）：ループは JavaScript が setTimeout で回す ---- */
static uint32_t ev_now_ms(void) { return millis(); }
static void ev_sleep_ms(uint32_t ms) { (void)ms; } /* 使わない（web_event_step は待たずに戻る） */
static int ev_gpio_watch(uint8_t pin, uint8_t edge)
{
    (void)edge;
    return pin >= 8u && pin < 10u ? 0 : -4; /* 画面のボタン（ピン 8・9）だけ */
}
static const pps_event_port g_ev_port = { ev_now_ms, ev_sleep_ms, NULL, NULL, ev_gpio_watch, NULL };

/* VM を用意し直して、web_module_buf() の size バイトのモジュールをロードする（__init を実行） */
WEB_EXPORT("web_load") int32_t web_load(uint32_t size)
{
    pps_config cfg;
    pps_status st;
    g_ready = 0;
    pps_event_init(&g_ev_port);
    if (size > MODULE_MAX) {
        return PPS_E_BADMOD;
    }
    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = g_stack;               cfg.stack_cells = STACK_CELLS;
    cfg.frames = g_frames;             cfg.max_frames = MAX_FRAMES;
    cfg.ram = (uint8_t *)g_ram;        cfg.ram_size = RAM_SIZE;
    cfg.natives = board_natives;       cfg.n_natives = board_natives_count;
    cfg.natives_sorted = 1;
    cfg.native_slots = g_slots;        cfg.max_slots = MAX_SLOTS;
    cfg.verify_buf = g_verify;         cfg.verify_buf_size = VERIFY_BUF;
    st = pps_vm_init(&g_vm, &cfg);
    if (st != PPS_OK) {
        return st;
    }
    st = pps_load(&g_vm, (const uint8_t *)g_module, size);
    if (st == PPS_OK) {
        g_ready = 1;
    }
    return st;
}

/* web_name_buf() の名前の export fn の番号（ないか、ロードしていなければ -1） */
WEB_EXPORT("web_find") int32_t web_find(void)
{
    g_name[NAME_MAX - 1u] = '\0';
    return g_ready ? pps_find_export(&g_vm, g_name) : -1;
}

/* 引数なしで呼ぶ（戻り値は捨てる） */
WEB_EXPORT("web_call") int32_t web_call(uint32_t func)
{
    if (!g_ready || func > 0xFFFFu) {
        return PPS_E_BADMOD;
    }
    return pps_call(&g_vm, (uint16_t)func, NULL, 0, NULL, 0);
}

WEB_EXPORT("web_trap_pc") uint32_t web_trap_pc(void) { return pps_trap_pc(&g_vm); }
WEB_EXPORT("web_trap_arg") uint32_t web_trap_arg(void) { return pps_trap_arg(&g_vm); }
WEB_EXPORT("web_trap_depth") uint32_t web_trap_depth(void) { return pps_trap_depth(&g_vm); }
WEB_EXPORT("web_trap_caller_pc") uint32_t web_trap_caller_pc(uint32_t level)
{
    return level > 0xFFFFu ? PPS_NO_PC : pps_trap_caller_pc(&g_vm, (uint16_t)level);
}

/* main が戻った後：登録が残っているか */
WEB_EXPORT("web_event_active") uint32_t web_event_active(void) { return pps_event_active(); }

/* イベントのループの 1 回分。戻り値は pps_status。*state は web_event_state()、待つ ms は web_event_wait()、
   ハンドラの中のトラップかは web_event_in_handler() */
static int g_ev_state, g_ev_in_handler;
static uint32_t g_ev_wait;
WEB_EXPORT("web_event_step") int32_t web_event_step(void)
{
    if (!g_ready) {
        return PPS_E_BADMOD;
    }
    return pps_event_step(&g_vm, &g_ev_state, &g_ev_wait, &g_ev_in_handler);
}
WEB_EXPORT("web_event_state") int32_t web_event_state(void) { return g_ev_state; }
WEB_EXPORT("web_event_wait") uint32_t web_event_wait(void) { return g_ev_wait; }
WEB_EXPORT("web_event_in_handler") int32_t web_event_in_handler(void) { return g_ev_in_handler; }

/* 画面のボタン（ピン 8・9）の変化 */
WEB_EXPORT("web_event_gpio") void web_event_gpio(uint32_t pin, uint32_t level)
{
    pps_event_gpio_edge((uint8_t)pin, level != 0u, micros());
}
