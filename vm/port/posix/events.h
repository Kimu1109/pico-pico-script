/* events.h — posix の pps_run の割り込み・イベントの部品（events.c） */
#ifndef PPS_POSIX_EVENTS_H
#define PPS_POSIX_EVENTS_H

#include "pps_event.h"
#include "pps_vm.h"

/* 状態を初期化し、偽の GPIO の変化をイベントにつなぐ。pps_load の前に呼んでよい */
void pps_posix_events_init(pps_vm *vm);

/* hal_fake.c：ピンの読める値が変わるたびに hook を呼ぶ（NULL で止める） */
void pps_hal_fake_set_hook(void (*hook)(uint8_t pin, bool level));

#endif
