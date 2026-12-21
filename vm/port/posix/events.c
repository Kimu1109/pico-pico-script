/*
 * events.c — posix の pps_run の、割り込み・イベント（std/event.pico、vm/port/event/pps_event.h）の部品。
 *            スレッドもシグナルも使わない：タイマーはループが時計を見て期限が来たものを積み、GPIO の割り込みは
 *            偽の機器（hal_fake.c）がピンの値の変化を知らせる（スクリプト自身の gpio_write でも起きるので、決まった順で試験できる）。
 */
#define _POSIX_C_SOURCE 200112L /* clock_gettime・nanosleep */

#include <errno.h>
#include <time.h>

#include "events.h"
#include "pps_hal.h"

static pps_vm *g_vm;
static uint64_t g_start_us;

static uint64_t now_us(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000u + (uint64_t)ts.tv_nsec / 1000u;
}

static uint32_t port_now_ms(void)
{
    return (uint32_t)((now_us() - g_start_us) / 1000u);
}

static void port_sleep_ms(uint32_t ms)
{
    struct timespec req, rem;
    req.tv_sec = (time_t)(ms / 1000u);
    req.tv_nsec = (long)(ms % 1000u) * 1000000L;
    while (nanosleep(&req, &rem) != 0 && errno == EINTR && !pps_stop_requested(g_vm)) {
        req = rem;
    }
}

static int port_gpio_watch(uint8_t pin, uint8_t edge)
{
    (void)edge;
    return pin < 32u ? 0 : PPS_HAL_E_RANGE; /* 偽の機器のピン 0〜31 */
}

static void on_change(uint8_t pin, bool level)
{
    pps_event_gpio_edge(pin, level, (uint32_t)(now_us() - g_start_us));
}

static const pps_event_port g_port = { port_now_ms, port_sleep_ms, NULL, NULL, port_gpio_watch, NULL };

void pps_posix_events_init(pps_vm *vm)
{
    g_vm = vm;
    g_start_us = now_us();
    pps_event_init(&g_port);
    pps_hal_fake_set_hook(on_change);
}
