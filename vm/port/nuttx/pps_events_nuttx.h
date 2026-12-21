/* pps_events_nuttx.h — NuttX の割り込み・イベントの部品（pps_events_nuttx.c、Kconfig の PPS_EVENT） */
#ifndef PPS_EVENTS_NUTTX_H
#define PPS_EVENTS_NUTTX_H

/* pps_call の前に呼ぶ（登録を空にし、GPIO のシグナルのハンドラを付ける） */
void pps_nuttx_events_init(void);
/* イベントのループを抜けた後に呼ぶ（GPIO の割り込みの登録を外す） */
void pps_nuttx_events_done(void);

#endif
