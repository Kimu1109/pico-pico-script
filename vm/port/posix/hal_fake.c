/*
 * hal_fake.c — posix の pps_run の、ボードの入出力（std/gpio.pico・i2c・spi・uart・adc・pwm、vm/port/hal/pps_hal.h）を試すための
 *              偽の機器。e2e テスト（`// requires: hal`）が使う。決まった動きをするので、期待する出力を書ける。
 *
 *   GPIO  ピン 0〜31。偶数と奇数の隣どうし（0 と 1、2 と 3…）が線でつながっている。入力のピンを読むと、相手が出力なら
 *         その値、そうでなければプル（プルアップなら true、ほかは false）。出力のピンを読むと書いた値。
 *   I2C   バス 0 だけ（ほかは -4）。アドレス 0x48 に 16 バイトのレジスタを持つセンサー（書き込みの 1 バイト目がレジスタの
 *         番号、続きはそこから書く。読み出しは今の番号から。番号は 1 バイトごとに進み、16 で 0 に戻る）。
 *         最初は reg[0] = 0x48（ID）、reg[1..2] = 0x01, 0x90（温度 25.0 ℃ を 1/16 ℃ で）、ほかは 0。ほかのアドレスは -2。
 *   SPI   バス 0 だけ。MOSI と MISO がつながったループバック（受けるのは送ったもの）。モードは 0〜3、速さは 1〜50 MHz。
 *   UART  ポート 1 だけ（ほかは -4）。TX と RX がつながったループバック（256 バイト）。開く前は -1。速さは 300〜3,000,000。
 *   ADC   チャンネル 0〜3 が 12 ビットの決まった値（0 → 0、1 → 1365、2 → 2730、3 → 4095）、4 は温度センサー（876）。
 *   PWM   チャンネル 0〜15。周波数は 0（止める）か 1 Hz〜1 MHz。
 */
#include <string.h>

#include "pps_hal.h"

/* ---- GPIO ---- */
#define FAKE_PINS 32u
static uint8_t g_mode[FAKE_PINS];
static bool    g_level[FAKE_PINS];

static void (*g_hook)(uint8_t pin, bool level);
static bool g_seen[FAKE_PINS]; /* フックに最後に知らせた、各ピンの読める値 */

/* 値が変わったピンをフックに知らせる（pps_run の割り込みの試験。std/event.pico の on_gpio） */
static void notify(void)
{
    uint8_t p;
    if (g_hook == NULL) {
        return;
    }
    for (p = 0; p < FAKE_PINS; p++) {
        bool v = pps_hal_gpio_read(p);
        if (v != g_seen[p]) {
            g_seen[p] = v;
            g_hook(p, v);
        }
    }
}

void pps_hal_fake_set_hook(void (*hook)(uint8_t pin, bool level))
{
    uint8_t p;
    g_hook = hook;
    for (p = 0; p < FAKE_PINS; p++) {
        g_seen[p] = pps_hal_gpio_read(p);
    }
}

void pps_hal_gpio_mode(uint8_t pin, uint8_t mode)
{
    if (pin < FAKE_PINS && mode <= PPS_HAL_GPIO_INPUT_PULLDOWN) {
        g_mode[pin] = mode;
        notify();
    }
}

void pps_hal_gpio_write(uint8_t pin, bool on)
{
    if (pin < FAKE_PINS) {
        g_level[pin] = on;
        notify();
    }
}

bool pps_hal_gpio_read(uint8_t pin)
{
    uint8_t peer;
    if (pin >= FAKE_PINS) {
        return false;
    }
    if (g_mode[pin] == PPS_HAL_GPIO_OUTPUT) {
        return g_level[pin];
    }
    peer = (uint8_t)(pin ^ 1u);
    if (g_mode[peer] == PPS_HAL_GPIO_OUTPUT) {
        return g_level[peer];
    }
    return g_mode[pin] == PPS_HAL_GPIO_INPUT_PULLUP;
}

/* ---- I2C ---- */
#define SENSOR_ADDR 0x48u
static uint8_t g_reg[16] = { 0x48u, 0x01u, 0x90u };
static uint8_t g_ptr;

static int32_t i2c_check(uint8_t bus, uint8_t addr)
{
    if (bus != 0u || addr > 0x7Fu) {
        return PPS_HAL_E_RANGE;
    }
    return addr == SENSOR_ADDR ? 0 : PPS_HAL_E_NACK;
}

int32_t pps_hal_i2c_write(uint8_t bus, uint8_t addr, const uint8_t *d, uint32_t n)
{
    uint32_t i;
    int32_t e = i2c_check(bus, addr);
    if (e != 0) {
        return e;
    }
    for (i = 0; i < n; i++) {
        if (i == 0) {
            g_ptr = (uint8_t)(d[0] & 15u);
        } else {
            g_reg[g_ptr] = d[i];
            g_ptr = (uint8_t)((g_ptr + 1u) & 15u);
        }
    }
    return (int32_t)n;
}

int32_t pps_hal_i2c_read(uint8_t bus, uint8_t addr, uint8_t *buf, uint32_t n)
{
    uint32_t i;
    int32_t e = i2c_check(bus, addr);
    if (e != 0) {
        return e;
    }
    for (i = 0; i < n; i++) {
        buf[i] = g_reg[g_ptr];
        g_ptr = (uint8_t)((g_ptr + 1u) & 15u);
    }
    return (int32_t)n;
}

int32_t pps_hal_i2c_write_read(uint8_t bus, uint8_t addr, const uint8_t *w, uint32_t wn, uint8_t *r, uint32_t rn)
{
    int32_t e = pps_hal_i2c_write(bus, addr, w, wn);
    if (e < 0) {
        return e;
    }
    return pps_hal_i2c_read(bus, addr, r, rn);
}

/* ---- SPI ---- */
int32_t pps_hal_spi_config(uint8_t bus, uint32_t hz, uint8_t mode)
{
    if (bus != 0u || mode > 3u || hz == 0u || hz > 50000000u) {
        return PPS_HAL_E_RANGE;
    }
    return 0;
}

int32_t pps_hal_spi_transfer(uint8_t bus, uint8_t cs, const uint8_t *tx, uint32_t txn, uint8_t *rx, uint32_t rxn)
{
    uint32_t i, n = txn > rxn ? txn : rxn;
    (void)cs;
    if (bus != 0u || n > 0x7FFFFFFFu) {
        return PPS_HAL_E_RANGE;
    }
    for (i = 0; i < rxn; i++) {
        rx[i] = i < txn ? tx[i] : 0xFFu; /* ループバック。tx の足りない分は 0xFF を送った */
    }
    return (int32_t)n;
}

/* ---- UART ---- */
static uint8_t  g_uart[256];
static uint32_t g_uart_head, g_uart_len;
static bool     g_uart_open;

int32_t pps_hal_uart_open(uint8_t port, uint32_t baud)
{
    if (port != 1u || baud < 300u || baud > 3000000u) {
        return PPS_HAL_E_RANGE;
    }
    g_uart_open = true;
    g_uart_head = 0;
    g_uart_len = 0;
    return 0;
}

int32_t pps_hal_uart_write(uint8_t port, const uint8_t *d, uint32_t n)
{
    uint32_t i;
    if (port != 1u) {
        return PPS_HAL_E_RANGE;
    }
    if (!g_uart_open) {
        return PPS_HAL_E_ERROR;
    }
    for (i = 0; i < n && g_uart_len < sizeof(g_uart); i++) {
        g_uart[(g_uart_head + g_uart_len) % sizeof(g_uart)] = d[i];
        g_uart_len++;
    }
    return (int32_t)i; /* 受け側のバッファがいっぱいなら、入った分だけ */
}

int32_t pps_hal_uart_read(uint8_t port, uint8_t *buf, uint32_t n)
{
    uint32_t i;
    if (port != 1u) {
        return PPS_HAL_E_RANGE;
    }
    if (!g_uart_open) {
        return PPS_HAL_E_ERROR;
    }
    for (i = 0; i < n && g_uart_len > 0u; i++) {
        buf[i] = g_uart[g_uart_head];
        g_uart_head = (g_uart_head + 1u) % sizeof(g_uart);
        g_uart_len--;
    }
    return (int32_t)i;
}

/* ---- ADC ---- */
int32_t pps_hal_adc_read(uint8_t ch)
{
    static const int32_t v[5] = { 0, 1365, 2730, 4095, 876 };
    return ch < 5u ? v[ch] : PPS_HAL_E_RANGE;
}

/* ---- PWM ---- */
int32_t pps_hal_pwm_set(uint8_t ch, uint32_t hz, uint16_t duty)
{
    (void)duty;
    if (ch >= 16u || hz > 1000000u) {
        return PPS_HAL_E_RANGE;
    }
    return 0;
}
