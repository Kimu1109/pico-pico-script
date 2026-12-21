/*
 * pps_events_nuttx.c — NuttX の、割り込み・イベント（std/event.pico、vm/port/event/pps_event.h、Kconfig の PPS_EVENT）の部品
 *
 *   タイマー：clock_gettime の時計と usleep（シグナルで起きれば早く戻る）。ループがタイマーを積む（スレッドなし）。
 *   GPIO    ：/dev/gpioN に GPIOC_REGISTER でシグナル（SIGUSR1）を登録する。シグナルのハンドラは pin を読んで
 *             pps_event_gpio_edge を呼ぶだけ（VM には触らない）。ハンドラはキューを触る間 lock で SIGUSR1 を止める。
 *             pin の割り込みの種類（立ち上がり・立ち下がり）はボードのドライバが決める（RP2350 のボードは GPIO_INTERRUPT_PIN。
 *             両方の変化で来る）ので、変化の向きは読んだ値で決める。登録は /dev/gpioN が GPIO_INTERRUPT_PIN の種類のものだけ
 *             （ほかは GPIOC_REGISTER が -EACCES で、on_gpio は -1 を返す）。実機の確認手順は README.md。
 */
#include <nuttx/config.h>

#include <errno.h>
#include <signal.h>
#include <stdint.h>
#include <time.h>
#include <unistd.h>

#include "pps_event.h"
#include "pps_events_nuttx.h"

#ifdef CONFIG_PPS_EVENT_GPIO
#  include <fcntl.h>
#  include <stdio.h>
#  include <sys/ioctl.h>
#  include <nuttx/ioexpander/gpio.h>
#  define EVENT_SIGNO SIGUSR1
#endif

static uint32_t port_now_ms(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint32_t)((uint64_t)ts.tv_sec * 1000u + (uint64_t)ts.tv_nsec / 1000000u);
}

static void port_sleep_ms(uint32_t ms)
{
    if (ms == 0u) {
        return;
    }
    usleep(ms * 1000u); /* シグナル（Ctrl-C・GPIO の割り込み）で起きれば早く戻る */
}

#ifdef CONFIG_PPS_EVENT_GPIO
static int g_fd[CONFIG_PPS_EVENT_GPIO_MAX]; /* 開いた /dev/gpioN（0 は未使用） */

static void port_lock(void)
{
    sigset_t s;
    sigemptyset(&s);
    sigaddset(&s, EVENT_SIGNO);
    sigprocmask(SIG_BLOCK, &s, NULL);
}

static void port_unlock(void)
{
    sigset_t s;
    sigemptyset(&s);
    sigaddset(&s, EVENT_SIGNO);
    sigprocmask(SIG_UNBLOCK, &s, NULL);
}

/* GPIO の割り込みのシグナル：si_value に pin を入れてある */
static void on_gpio_signal(int signo, siginfo_t *info, void *ctx)
{
    uint8_t pin = (uint8_t)info->si_value.sival_int;
    bool level = false;
    struct timespec ts;
    (void)signo;
    (void)ctx;
    if (pin < CONFIG_PPS_EVENT_GPIO_MAX && g_fd[pin] > 0) {
        bool v = false;
        if (ioctl(g_fd[pin], GPIOC_READ, (unsigned long)((uintptr_t)&v)) == 0) {
            level = v;
        }
    }
    clock_gettime(CLOCK_MONOTONIC, &ts);
    pps_event_gpio_edge(pin, level, (uint32_t)((uint64_t)ts.tv_sec * 1000000u + (uint64_t)ts.tv_nsec / 1000u));
}

static int port_gpio_watch(uint8_t pin, uint8_t edge)
{
    char path[24];
    int fd;
    struct sigevent ev;
    (void)edge; /* 向きの振り分けは pps_event_gpio_edge が読んだ値でする */
    if (pin >= CONFIG_PPS_EVENT_GPIO_MAX) {
        return -4;
    }
    if (g_fd[pin] <= 0) {
        snprintf(path, sizeof(path), "/dev/gpio%u", (unsigned)pin);
        fd = open(path, O_RDWR);
        if (fd < 0) {
            return errno == ENOENT ? -4 : -1;
        }
        g_fd[pin] = fd;
    }
    ev.sigev_notify = SIGEV_SIGNAL;
    ev.sigev_signo = EVENT_SIGNO;
    ev.sigev_value.sival_int = pin;
    if (ioctl(g_fd[pin], GPIOC_REGISTER, (unsigned long)((uintptr_t)&ev)) < 0) {
        return -1;
    }
    return 0;
}

static void port_gpio_unwatch(uint8_t pin)
{
    if (pin < CONFIG_PPS_EVENT_GPIO_MAX && g_fd[pin] > 0) {
        (void)ioctl(g_fd[pin], GPIOC_UNREGISTER, 0);
    }
}

static const pps_event_port g_port = { port_now_ms, port_sleep_ms, port_lock, port_unlock, port_gpio_watch,
                                       port_gpio_unwatch };
#else
static const pps_event_port g_port = { port_now_ms, port_sleep_ms, NULL, NULL, NULL, NULL };
#endif

void pps_nuttx_events_init(void)
{
#ifdef CONFIG_PPS_EVENT_GPIO
    struct sigaction sa;
    sa.sa_sigaction = on_gpio_signal;
    sa.sa_flags = SA_SIGINFO;
    sigemptyset(&sa.sa_mask);
    sigaction(EVENT_SIGNO, &sa, NULL);
#endif
    pps_event_init(&g_port);
}

void pps_nuttx_events_done(void)
{
#ifdef CONFIG_PPS_EVENT_GPIO
    uint8_t pin;
    for (pin = 0; pin < CONFIG_PPS_EVENT_GPIO_MAX; pin++) {
        if (g_fd[pin] > 0) {
            (void)ioctl(g_fd[pin], GPIOC_UNREGISTER, 0); /* ループを抜けた後は割り込みを止める */
        }
    }
    signal(EVENT_SIGNO, SIG_DFL);
#endif
}
