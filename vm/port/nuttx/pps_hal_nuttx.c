/*
 * pps_hal_nuttx.c — ボードの入出力（std/gpio.pico・i2c・spi・uart・adc・pwm、vm/port/hal/pps_hal.h）の NuttX での実装
 *                   （DESIGN.md §4.8。Kconfig の PPS_HAL のときだけビルドする）
 *
 * NuttX の /dev のドライバを使う。番号はデバイスの番号のまま（README.md の「ボードの入出力」）：
 *   GPIO  pin  → /dev/gpioN（GPIOC_SETPINTYPE・GPIOC_WRITE・GPIOC_READ。RP2350 のボードは N = GPIO の番号）
 *   I2C   bus  → /dev/i2cN（I2CIOC_TRANSFER。速さは CONFIG_PPS_HAL_I2C_FREQUENCY）
 *   SPI   bus  → /dev/spiN（SPIIOC_TRANSFER。cs は SPIDEV_USER(cs) としてボードの select に渡る）
 *   UART  port → /dev/ttySN（待たない読み出し。termios があれば速さを設定し、生のモードにする）
 *   ADC   ch   → /dev/adc0 のチャンネル（古い値を捨て、変換して届いたそのチャンネルの値を CONFIG_PPS_HAL_ADC_SHIFT
 *                だけ右にずらして返す。RP2350 のドライバは 19 ビット左に寄せて渡す）
 *   PWM   ch   → /dev/pwmN の出力（CONFIG_PWM_NCHANNELS が 2 なら ch = N * 2 + 出力）
 * 周辺機器ごとの Kconfig（PPS_HAL_GPIO など）が無いものは、何もせずに -1 を返す（GPIO の読み出しは false）。
 * デバイスは最初に使うときに開き、開いたままにする（pps コマンドが終わると OS が閉じる）。
 * pps multi では複数のスレッドが呼ぶので、fd の表は g_fd_lock、SPI・ADC・PWM の共有する状態と一連の操作は g_io_lock で守る
 * （DESIGN.md §10.15）。
 */
#include <nuttx/config.h>

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <unistd.h>

#include "pps_hal.h"

#if defined(CONFIG_PPS_HAL_GPIO) || defined(CONFIG_PPS_HAL_I2C) || defined(CONFIG_PPS_HAL_SPI) || \
    defined(CONFIG_PPS_HAL_UART) || defined(CONFIG_PPS_HAL_ADC) || defined(CONFIG_PPS_HAL_PWM)
#  define PPS_HAL_ANY 1
#endif

#if defined(CONFIG_PPS_HAL_SPI) || defined(CONFIG_PPS_HAL_ADC) || defined(CONFIG_PPS_HAL_PWM)
static pthread_mutex_t g_io_lock = PTHREAD_MUTEX_INITIALIZER;
#endif

#ifdef PPS_HAL_ANY
static pthread_mutex_t g_fd_lock = PTHREAD_MUTEX_INITIALIZER;

/* fds[n] に /dev/<name><n> を開いておく（0 はまだ開いていない印。開いた fd は 0 より大きい）。失敗なら負の値 */
static int dev_open_locked(int *fds, unsigned max, const char *name, unsigned n, int flags)
{
    char path[24];
    int fd;
    if (n >= max) {
        return PPS_HAL_E_RANGE;
    }
    if (fds[n] > 0) {
        return fds[n];
    }
    snprintf(path, sizeof(path), "/dev/%s%u", name, n);
    fd = open(path, flags);
    if (fd < 0) {
        return errno == ENOENT ? PPS_HAL_E_RANGE : PPS_HAL_E_ERROR;
    }
    fds[n] = fd;
    return fd;
}

static int dev_open(int *fds, unsigned max, const char *name, unsigned n, int flags)
{
    int fd;
    pthread_mutex_lock(&g_fd_lock);
    fd = dev_open_locked(fds, max, name, n, flags);
    pthread_mutex_unlock(&g_fd_lock);
    return fd;
}

/* ioctl・read などの errno をエラーの値にする */
static int32_t err_value(int e)
{
    switch (e) {
    case ENXIO: case EIO: case ENODEV: case ECONNREFUSED:
        return PPS_HAL_E_NACK;
    case ETIMEDOUT:
        return PPS_HAL_E_TIMEOUT;
    case EINVAL: case ERANGE:
        return PPS_HAL_E_RANGE;
    default:
        return PPS_HAL_E_ERROR;
    }
}
#endif

/* ---- GPIO ---- */
#ifdef CONFIG_PPS_HAL_GPIO
#  include <nuttx/ioexpander/gpio.h>
static int g_gpio[CONFIG_PPS_HAL_GPIO_MAX];

void pps_hal_gpio_mode(uint8_t pin, uint8_t mode)
{
    static const enum gpio_pintype_e types[4] = {
        GPIO_INPUT_PIN, GPIO_OUTPUT_PIN, GPIO_INPUT_PIN_PULLUP, GPIO_INPUT_PIN_PULLDOWN
    };
    int fd = dev_open(g_gpio, CONFIG_PPS_HAL_GPIO_MAX, "gpio", pin, O_RDWR);
    if (fd > 0 && mode < 4u) {
        /* ピンの種類を変えられないドライバもある（ボードの設定のままになる） */
        (void)ioctl(fd, GPIOC_SETPINTYPE, (unsigned long)types[mode]);
    }
}

void pps_hal_gpio_write(uint8_t pin, bool on)
{
    int fd = dev_open(g_gpio, CONFIG_PPS_HAL_GPIO_MAX, "gpio", pin, O_RDWR);
    if (fd > 0) {
        (void)ioctl(fd, GPIOC_WRITE, (unsigned long)on);
    }
}

bool pps_hal_gpio_read(uint8_t pin)
{
    bool v = false;
    int fd = dev_open(g_gpio, CONFIG_PPS_HAL_GPIO_MAX, "gpio", pin, O_RDWR);
    if (fd > 0 && ioctl(fd, GPIOC_READ, (unsigned long)((uintptr_t)&v)) < 0) {
        v = false;
    }
    return v;
}
#else
void pps_hal_gpio_mode(uint8_t pin, uint8_t mode) { (void)pin; (void)mode; }
void pps_hal_gpio_write(uint8_t pin, bool on) { (void)pin; (void)on; }
bool pps_hal_gpio_read(uint8_t pin) { (void)pin; return false; }
#endif

/* ---- I2C ---- */
#ifdef CONFIG_PPS_HAL_I2C
#  include <nuttx/i2c/i2c_master.h>
#  define I2C_MAX 4u
static int g_i2c[I2C_MAX];

/* msgc 個のメッセージを 1 回の転送で（2 つなら間はリピーテッドスタート） */
static int32_t i2c_xfer(uint8_t bus, uint8_t addr, struct i2c_msg_s *msgs, size_t msgc, uint32_t n)
{
    struct i2c_transfer_s xfer;
    int fd;
    if (addr > 0x7Fu) {
        return PPS_HAL_E_RANGE;
    }
    fd = dev_open(g_i2c, I2C_MAX, "i2c", bus, O_RDWR);
    if (fd < 0) {
        return fd;
    }
    xfer.msgv = msgs;
    xfer.msgc = msgc;
    if (ioctl(fd, I2CIOC_TRANSFER, (unsigned long)((uintptr_t)&xfer)) < 0) {
        return err_value(errno);
    }
    return (int32_t)n;
}

static void i2c_msg(struct i2c_msg_s *m, uint8_t addr, uint16_t flags, uint8_t *p, uint32_t n)
{
    memset(m, 0, sizeof(*m));
    m->frequency = CONFIG_PPS_HAL_I2C_FREQUENCY;
    m->addr = addr;
    m->flags = flags;
    m->buffer = p;
    m->length = (ssize_t)n;
}

int32_t pps_hal_i2c_write(uint8_t bus, uint8_t addr, const uint8_t *d, uint32_t n)
{
    struct i2c_msg_s m;
    i2c_msg(&m, addr, 0, (uint8_t *)(uintptr_t)d, n); /* 送るだけなので書き換えられない */
    return i2c_xfer(bus, addr, &m, 1, n);
}

int32_t pps_hal_i2c_read(uint8_t bus, uint8_t addr, uint8_t *buf, uint32_t n)
{
    struct i2c_msg_s m;
    i2c_msg(&m, addr, I2C_M_READ, buf, n);
    return i2c_xfer(bus, addr, &m, 1, n);
}

int32_t pps_hal_i2c_write_read(uint8_t bus, uint8_t addr, const uint8_t *w, uint32_t wn, uint8_t *r, uint32_t rn)
{
    struct i2c_msg_s m[2];
    i2c_msg(&m[0], addr, I2C_M_NOSTOP, (uint8_t *)(uintptr_t)w, wn);
    i2c_msg(&m[1], addr, I2C_M_READ, r, rn);
    return i2c_xfer(bus, addr, m, 2, rn);
}
#else
int32_t pps_hal_i2c_write(uint8_t bus, uint8_t addr, const uint8_t *d, uint32_t n)
{
    (void)bus; (void)addr; (void)d; (void)n;
    return PPS_HAL_E_ERROR;
}
int32_t pps_hal_i2c_read(uint8_t bus, uint8_t addr, uint8_t *buf, uint32_t n)
{
    (void)bus; (void)addr; (void)buf; (void)n;
    return PPS_HAL_E_ERROR;
}
int32_t pps_hal_i2c_write_read(uint8_t bus, uint8_t addr, const uint8_t *w, uint32_t wn, uint8_t *r, uint32_t rn)
{
    (void)bus; (void)addr; (void)w; (void)wn; (void)r; (void)rn;
    return PPS_HAL_E_ERROR;
}
#endif

/* ---- SPI ---- */
#ifdef CONFIG_PPS_HAL_SPI
#  include <nuttx/spi/spi.h>
#  include <nuttx/spi/spi_transfer.h>
#  define SPI_MAX 4u
static int      g_spi[SPI_MAX];
static uint32_t g_spi_hz[SPI_MAX];
static uint8_t  g_spi_mode[SPI_MAX];
static uint8_t  g_spi_tx[CONFIG_PPS_HAL_SPI_BUFSIZE];
static uint8_t  g_spi_rx[CONFIG_PPS_HAL_SPI_BUFSIZE];

int32_t pps_hal_spi_config(uint8_t bus, uint32_t hz, uint8_t mode)
{
    if (bus >= SPI_MAX || mode > 3u || hz == 0u) {
        return PPS_HAL_E_RANGE;
    }
    pthread_mutex_lock(&g_io_lock);
    g_spi_hz[bus] = hz;
    g_spi_mode[bus] = mode;
    pthread_mutex_unlock(&g_io_lock);
    return 0;
}

static int32_t spi_transfer_locked(uint8_t bus, uint8_t cs, const uint8_t *tx, uint32_t txn, uint8_t *rx, uint32_t rxn)
{
    struct spi_trans_s trans;
    struct spi_sequence_s seq;
    uint32_t n = txn > rxn ? txn : rxn;
    int fd;
    if (bus >= SPI_MAX || n > sizeof(g_spi_tx)) {
        return PPS_HAL_E_RANGE;
    }
    fd = dev_open(g_spi, SPI_MAX, "spi", bus, O_RDWR);
    if (fd < 0) {
        return fd;
    }
    /* 長さをそろえる（tx の足りない分は 0xFF） */
    memcpy(g_spi_tx, tx, txn);
    memset(g_spi_tx + txn, 0xFF, n - txn);
    memset(&trans, 0, sizeof(trans));
    trans.deselect = true;
    trans.nwords = n;
    trans.txbuffer = g_spi_tx;
    trans.rxbuffer = g_spi_rx;
    memset(&seq, 0, sizeof(seq));
    seq.dev = SPIDEV_USER(cs);
    seq.mode = g_spi_mode[bus];
    seq.nbits = 8;
    seq.ntrans = 1;
    seq.frequency = g_spi_hz[bus] != 0u ? g_spi_hz[bus] : 1000000u; /* spi_config の前は 1 MHz・モード 0 */
    seq.trans = &trans;
    if (ioctl(fd, SPIIOC_TRANSFER, (unsigned long)((uintptr_t)&seq)) < 0) {
        return err_value(errno);
    }
    memcpy(rx, g_spi_rx, rxn);
    return (int32_t)n;
}

int32_t pps_hal_spi_transfer(uint8_t bus, uint8_t cs, const uint8_t *tx, uint32_t txn, uint8_t *rx, uint32_t rxn)
{
    int32_t r;
    pthread_mutex_lock(&g_io_lock);
    r = spi_transfer_locked(bus, cs, tx, txn, rx, rxn);
    pthread_mutex_unlock(&g_io_lock);
    return r;
}
#else
int32_t pps_hal_spi_config(uint8_t bus, uint32_t hz, uint8_t mode)
{
    (void)bus; (void)hz; (void)mode;
    return PPS_HAL_E_ERROR;
}
int32_t pps_hal_spi_transfer(uint8_t bus, uint8_t cs, const uint8_t *tx, uint32_t txn, uint8_t *rx, uint32_t rxn)
{
    (void)bus; (void)cs; (void)tx; (void)txn; (void)rx; (void)rxn;
    return PPS_HAL_E_ERROR;
}
#endif

/* ---- UART ---- */
#ifdef CONFIG_PPS_HAL_UART
#  ifdef CONFIG_SERIAL_TERMIOS
#    include <termios.h>
#  endif
#  define UART_MAX 8u
static int g_uart[UART_MAX];

int32_t pps_hal_uart_open(uint8_t port, uint32_t baud)
{
    int fd;
    if (port >= UART_MAX || baud == 0u) {
        return PPS_HAL_E_RANGE;
    }
    fd = dev_open(g_uart, UART_MAX, "ttyS", port, O_RDWR | O_NONBLOCK | O_NOCTTY);
    if (fd < 0) {
        return fd;
    }
#  ifdef CONFIG_SERIAL_TERMIOS
    {
        struct termios t;
        if (tcgetattr(fd, &t) != 0) {
            return PPS_HAL_E_ERROR;
        }
        cfmakeraw(&t);
        if (cfsetspeed(&t, (speed_t)baud) != 0) {
            return PPS_HAL_E_RANGE;
        }
        if (tcsetattr(fd, TCSANOW, &t) != 0) {
            return PPS_HAL_E_ERROR;
        }
    }
#  endif
    return 0;
}

int32_t pps_hal_uart_write(uint8_t port, const uint8_t *d, uint32_t n)
{
    uint32_t done = 0;
    if (port >= UART_MAX) {
        return PPS_HAL_E_RANGE;
    }
    if (g_uart[port] <= 0) {
        return PPS_HAL_E_ERROR;
    }
    while (done < n) { /* O_NONBLOCK なので、送りのバッファが空くまで少しずつ */
        ssize_t w = write(g_uart[port], d + done, n - done);
        if (w > 0) {
            done += (uint32_t)w;
        } else if (w < 0 && errno != EAGAIN) {
            return err_value(errno);
        } else {
            usleep(1000);
        }
    }
    return (int32_t)done;
}

int32_t pps_hal_uart_read(uint8_t port, uint8_t *buf, uint32_t n)
{
    ssize_t r;
    if (port >= UART_MAX) {
        return PPS_HAL_E_RANGE;
    }
    if (g_uart[port] <= 0) {
        return PPS_HAL_E_ERROR;
    }
    if (n == 0u) {
        return 0;
    }
    r = read(g_uart[port], buf, n);
    if (r < 0) {
        return errno == EAGAIN ? 0 : err_value(errno);
    }
    return (int32_t)r;
}
#else
int32_t pps_hal_uart_open(uint8_t port, uint32_t baud)
{
    (void)port; (void)baud;
    return PPS_HAL_E_ERROR;
}
int32_t pps_hal_uart_write(uint8_t port, const uint8_t *d, uint32_t n)
{
    (void)port; (void)d; (void)n;
    return PPS_HAL_E_ERROR;
}
int32_t pps_hal_uart_read(uint8_t port, uint8_t *buf, uint32_t n)
{
    (void)port; (void)buf; (void)n;
    return PPS_HAL_E_ERROR;
}
#endif

/* ---- ADC ---- */
#ifdef CONFIG_PPS_HAL_ADC
#  include <nuttx/analog/adc.h>
#  include <nuttx/analog/ioctl.h>
static int g_adc[1];

static int32_t adc_read_locked(uint8_t ch)
{
    struct adc_msg_s msgs[8];
    int tries;
    int fd = dev_open(g_adc, 1, "adc", 0, O_RDONLY);
    if (fd < 0) {
        return fd;
    }
    /* 古い値を捨ててから変換を始める。いつも変換し続けるドライバ（RP2350 など）は ANIOC_TRIGGER を断るが、
       そのまま読めば新しい値が届く */
#  ifdef ANIOC_RESET_FIFO
    (void)ioctl(fd, ANIOC_RESET_FIFO, 0);
#  endif
    (void)ioctl(fd, ANIOC_TRIGGER, 0);
    /* 有効なチャンネルの値が順に届く。目当てのチャンネルを探す */
    for (tries = 0; tries < 8; tries++) {
        ssize_t r = read(fd, msgs, sizeof(msgs));
        size_t i;
        if (r < 0) {
            return err_value(errno);
        }
        for (i = 0; i < (size_t)r / sizeof(msgs[0]); i++) {
            if (msgs[i].am_channel == ch) {
#  if CONFIG_PPS_HAL_ADC_SHIFT > 0
                /* 左に寄せた値を戻す（符号のある値の右シフトは処理系定義なので、符号なしで） */
                return (int32_t)((uint32_t)msgs[i].am_data >> CONFIG_PPS_HAL_ADC_SHIFT);
#  else
                return msgs[i].am_data;
#  endif
            }
        }
    }
    return PPS_HAL_E_RANGE; /* そのチャンネルは有効になっていない */
}

int32_t pps_hal_adc_read(uint8_t ch)
{
    int32_t r;
    pthread_mutex_lock(&g_io_lock);
    r = adc_read_locked(ch);
    pthread_mutex_unlock(&g_io_lock);
    return r;
}
#else
int32_t pps_hal_adc_read(uint8_t ch)
{
    (void)ch;
    return PPS_HAL_E_ERROR;
}
#endif

/* ---- PWM ---- */
#ifdef CONFIG_PPS_HAL_PWM
#  include <nuttx/timers/pwm.h>
#  define PWM_DEVS 12u
static int      g_pwm[PWM_DEVS];
static uint16_t g_pwm_duty[PWM_DEVS][CONFIG_PWM_NCHANNELS]; /* 同じデバイスのほかの出力の duty を覚えておく */
static bool     g_pwm_on[PWM_DEVS];

static int32_t pwm_set_locked(uint8_t ch, uint32_t hz, uint16_t duty)
{
    struct pwm_info_s info;
    unsigned dev = ch / CONFIG_PWM_NCHANNELS, out = ch % CONFIG_PWM_NCHANNELS, i;
    int fd = dev_open(g_pwm, PWM_DEVS, "pwm", dev, O_RDONLY);
    if (fd < 0) {
        return fd;
    }
    if (hz == 0u) {
        g_pwm_duty[dev][out] = 0;
        if (g_pwm_on[dev] && ioctl(fd, PWMIOC_STOP, 0) < 0) {
            return err_value(errno);
        }
        g_pwm_on[dev] = false;
        return 0;
    }
    g_pwm_duty[dev][out] = duty;
    memset(&info, 0, sizeof(info));
#  ifdef CONFIG_PWM_FREQUENCY_FIXED
    info.frequency = (pwm_freq_t)hz << 16;
#  else
    info.frequency = hz;
#  endif
    for (i = 0; i < CONFIG_PWM_NCHANNELS; i++) {
        info.channels[i].duty = g_pwm_duty[dev][i]; /* ub16：65535 でほぼ 100% */
        info.channels[i].channel = (int8_t)(i + 1);
    }
    if (ioctl(fd, PWMIOC_SETCHARACTERISTICS, (unsigned long)((uintptr_t)&info)) < 0) {
        return err_value(errno);
    }
    if (!g_pwm_on[dev]) {
        if (ioctl(fd, PWMIOC_START, 0) < 0) {
            return err_value(errno);
        }
        g_pwm_on[dev] = true;
    }
    return 0;
}

int32_t pps_hal_pwm_set(uint8_t ch, uint32_t hz, uint16_t duty)
{
    int32_t r;
    pthread_mutex_lock(&g_io_lock);
    r = pwm_set_locked(ch, hz, duty);
    pthread_mutex_unlock(&g_io_lock);
    return r;
}
#else
int32_t pps_hal_pwm_set(uint8_t ch, uint32_t hz, uint16_t duty)
{
    (void)ch; (void)hz; (void)duty;
    return PPS_HAL_E_ERROR;
}
#endif
