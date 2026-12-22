/*
 * pps_event.h — 割り込み・イベントからスクリプトの関数（ハンドラ）を呼ぶ、ポート共通の部品（DESIGN.md §10.11、std/event.pico）。
 *
 * VM 本体（vm/src）は変えない。割り込みの中では pps_event_gpio_edge だけを呼び（VM には触らない）、ハンドラはホストのループ
 * pps_event_loop が、main が戻った後に通常の文脈で pps_call で呼ぶ。キューは静的で、1 つの消費者（ループ）と、lock・unlock で
 * 守られた複数の生産者のためのもの。ネイティブ関数（std/event.pico）には VM 以外の文脈がないので、状態はこのファイルの 1 組だけ。
 */
#ifndef PPS_EVENT_H
#define PPS_EVENT_H

#include <stdbool.h>
#include <stdint.h>

#include "pps_vm.h"

#ifndef PPS_EVENT_QUEUE
#define PPS_EVENT_QUEUE 16u /* キューの長さ（2 のべき） */
#endif
#ifndef PPS_EVENT_MAX_REGS
#define PPS_EVENT_MAX_REGS 8u /* 同時に持てる登録の数 */
#endif

#define PPS_EVENT_EDGE_RISING  1u
#define PPS_EVENT_EDGE_FALLING 2u
#define PPS_EVENT_EDGE_BOTH    3u

/* ポートが渡す部品。now_ms と sleep_ms は必須、ほかは NULL でよい */
typedef struct {
    uint32_t (*now_ms)(void);                       /* 単調に増える時計（u32 でラップしてよい） */
    void     (*sleep_ms)(uint32_t ms);              /* 最大 ms 待つ。割り込み（シグナル）で早く戻ってよい */
    void     (*lock)(void);                         /* キューと登録を触る間、割り込みを止める（NULL なら何もしない） */
    void     (*unlock)(void);
    int      (*gpio_watch)(uint8_t pin, uint8_t edge); /* pin の割り込みを有効に（0 で成功、負で失敗）。NULL なら on_gpio は失敗 */
    void     (*gpio_unwatch)(uint8_t pin);          /* 同じ pin の登録が残っていなければ呼ぶ（NULL 可） */
} pps_event_port;

/* 状態を初期化する（登録・キュー・捨てた数を消す）。port はループを抜けるまで有効でなければならない */
void pps_event_init(const pps_event_port *port);
/* 登録と取り消しを受け付けるかを、呼び出した側の文脈で決める（NULL なら常に受け付ける）。0 を返すと on_gpio・every_ms・after_ms は
 * HAL_E_ERROR、cancel は何もしない。pps_event_init で NULL に戻る（NuttX の pps multi は 1 番目の本だけを通す） */
void pps_event_set_filter(int (*allowed)(void));

/* std/event.pico のネイティブの本体（ppsbind が生成するグルーから呼ばれる）。戻り値は登録の番号か負のエラー */
int32_t  pps_event_on_gpio(uint8_t pin, uint8_t edge, uint16_t handler);
int32_t  pps_event_every_ms(uint32_t ms, uint16_t handler);
int32_t  pps_event_after_ms(uint32_t ms, uint16_t handler);
void     pps_event_cancel(int32_t id);
uint32_t pps_event_dropped(void);

/* 割り込みやポートのスレッドから呼んでよい：pin の変化（level は変化の後の値）。登録に合えばキューに積む */
void pps_event_gpio_edge(uint8_t pin, bool level, uint32_t micros);

/* 今ある登録の数。0 ならループは待つものがない */
uint32_t pps_event_active(void);

/* ループの 1 回分（待たずに戻る。ブラウザのように、自分で待ちを作るポートが使う）。戻り値と *in_handler は pps_event_loop と同じ。
   PPS_OK のとき *state は：RAN（ハンドラを 1 つ呼んだ。すぐもう 1 回呼んでよい）、IDLE（何もなかった。*wait_ms 待ってから
   もう 1 回）、DONE（登録がなくなってキューも空） */
#define PPS_EVENT_STEP_RAN  0
#define PPS_EVENT_STEP_IDLE 1
#define PPS_EVENT_STEP_DONE 2
pps_status pps_event_step(pps_vm *vm, int *state, uint32_t *wait_ms, int *in_handler);

/* main が戻った後のループ。期限が来たタイマーをキューに積み、1 件ずつ取ってハンドラを pps_call で呼ぶ。
   次のとき戻る：登録がなくなってキューも空（PPS_OK）、止める要求（PPS_E_STOPPED。*in_handler は 0）、
   ハンドラのトラップ（そのコード。*in_handler は 1 で pps_trap_pc が使える） */
pps_status pps_event_loop(pps_vm *vm, int *in_handler);

#endif
