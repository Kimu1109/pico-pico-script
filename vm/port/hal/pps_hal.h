/*
 * pps_hal.h — ボードの入出力の共通の宣言（std/gpio.pico・i2c・spi・uart・adc・pwm、DESIGN.md §4.8）に対応する、ポートが
 *             実装する C の関数。グルー pps_hal_bind.c（表 pps_hal_natives）は ppsbind がこれらのファイルから生成する。
 *
 * ポートは、用意するファイルの関数をすべて実装する。失敗は負の戻り値で返す（PPS_HAL_E_*。トラップにはしない）。
 * スライスの引数は、ポインタと要素数（バイト数）の 2 つで届く。長さ 0 でもよい。
 * 実装：posix の pps_run は試験用の偽の機器（vm/port/posix/hal_fake.c）、NuttX は /dev のドライバ（vm/port/nuttx/pps_hal_nuttx.c）。
 */
#ifndef PPS_HAL_H
#define PPS_HAL_H

#include <stdbool.h>
#include <stdint.h>

#define PPS_HAL_E_ERROR   (-1) /* 一般の失敗（機器がない・開けない・用意していない） */
#define PPS_HAL_E_NACK    (-2) /* 応答がない（I2C の NACK） */
#define PPS_HAL_E_TIMEOUT (-3) /* 時間切れ */
#define PPS_HAL_E_RANGE   (-4) /* 番号・設定が範囲の外 */

/* gpio.pico。mode は 0 入力・1 出力・2 入力（プルアップ）・3 入力（プルダウン） */
#define PPS_HAL_GPIO_INPUT          0u
#define PPS_HAL_GPIO_OUTPUT         1u
#define PPS_HAL_GPIO_INPUT_PULLUP   2u
#define PPS_HAL_GPIO_INPUT_PULLDOWN 3u
void pps_hal_gpio_mode(uint8_t pin, uint8_t mode);
void pps_hal_gpio_write(uint8_t pin, bool on);
bool pps_hal_gpio_read(uint8_t pin);

/* i2c.pico。成功なら送った・受けたバイト数 */
int32_t pps_hal_i2c_write(uint8_t bus, uint8_t addr, const uint8_t *d, uint32_t n);
int32_t pps_hal_i2c_read(uint8_t bus, uint8_t addr, uint8_t *buf, uint32_t n);
int32_t pps_hal_i2c_write_read(uint8_t bus, uint8_t addr, const uint8_t *w, uint32_t wn, uint8_t *r, uint32_t rn);

/* spi.pico。transfer は max(txn, rxn) バイト（tx の足りない分は 0xFF を送り、rx に入らない分は捨てる） */
int32_t pps_hal_spi_config(uint8_t bus, uint32_t hz, uint8_t mode);
int32_t pps_hal_spi_transfer(uint8_t bus, uint8_t cs, const uint8_t *tx, uint32_t txn, uint8_t *rx, uint32_t rxn);

/* uart.pico。read は待たない（届いていなければ 0） */
int32_t pps_hal_uart_open(uint8_t port, uint32_t baud);
int32_t pps_hal_uart_write(uint8_t port, const uint8_t *d, uint32_t n);
int32_t pps_hal_uart_read(uint8_t port, uint8_t *buf, uint32_t n);

/* adc.pico。生の値 */
int32_t pps_hal_adc_read(uint8_t ch);

/* pwm.pico。duty は 0〜65535、hz が 0 なら止める */
int32_t pps_hal_pwm_set(uint8_t ch, uint32_t hz, uint16_t duty);

#endif
