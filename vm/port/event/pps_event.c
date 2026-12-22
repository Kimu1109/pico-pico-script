/*
 * pps_event.c — pps_event.h の実装（DESIGN.md §10.11）。C99、malloc なし。
 */
#include "pps_event.h"

#define KIND_FREE  0u
#define KIND_GPIO  1u
#define KIND_EVERY 2u
#define KIND_AFTER 3u

#define HAL_E_ERROR (-1)
#define HAL_E_RANGE (-4)

typedef struct {
    uint8_t  kind;
    uint8_t  pin;
    uint8_t  edge;
    uint8_t  queued;  /* タイマー：キューに積んである（1 件しか積まない） */
    uint8_t  gen;     /* 登録のたびに増やす。取り消した後の古いキューの出来事を見分ける */
    uint16_t func;
    uint32_t period;  /* every のとき */
    uint32_t due;     /* タイマーの次の期限（ms） */
    uint32_t pending; /* タイマーの溜まった回数 */
} reg_t;

typedef struct {
    uint8_t  reg;
    uint8_t  gen;
    uint32_t arg;     /* gpio：時刻。タイマーはループが取るときに pending を入れる */
} ev_t;

static const pps_event_port *g_port;
static reg_t    g_reg[PPS_EVENT_MAX_REGS];
static ev_t     g_q[PPS_EVENT_QUEUE];
static uint32_t g_head, g_tail; /* 取る位置・積む位置（増え続ける。長さは 2 のべき） */
static uint32_t g_dropped;
static int    (*g_allowed)(void); /* pps_event_set_filter */

static void lock(void)
{
    if (g_port != NULL && g_port->lock != NULL) {
        g_port->lock();
    }
}

static void unlock(void)
{
    if (g_port != NULL && g_port->unlock != NULL) {
        g_port->unlock();
    }
}

void pps_event_init(const pps_event_port *port)
{
    uint32_t i;
    g_port = port;
    g_allowed = NULL;
    for (i = 0; i < PPS_EVENT_MAX_REGS; i++) {
        g_reg[i].kind = KIND_FREE;
        g_reg[i].gen = 0u;
    }
    g_head = g_tail = 0u;
    g_dropped = 0u;
}

/* lock の中で呼ぶ。満杯なら 0 を返して数える */
static int push(uint8_t reg, uint32_t arg)
{
    if (g_tail - g_head >= PPS_EVENT_QUEUE) {
        g_dropped++;
        return 0;
    }
    g_q[g_tail & (PPS_EVENT_QUEUE - 1u)].reg = reg;
    g_q[g_tail & (PPS_EVENT_QUEUE - 1u)].gen = g_reg[reg].gen;
    g_q[g_tail & (PPS_EVENT_QUEUE - 1u)].arg = arg;
    g_tail++;
    return 1;
}

static int32_t alloc_reg(uint8_t kind, uint16_t func)
{
    uint32_t i;
    if (func == 0u) { /* 0 は「何も指さない」（§4.7。関数 0 は __init なので呼んではいけない） */
        return HAL_E_RANGE;
    }
    for (i = 0; i < PPS_EVENT_MAX_REGS; i++) {
        if (g_reg[i].kind == KIND_FREE) {
            g_reg[i].kind = kind;
            g_reg[i].func = func;
            g_reg[i].queued = 0u;
            g_reg[i].pending = 0u;
            g_reg[i].gen++;
            return (int32_t)i;
        }
    }
    return HAL_E_ERROR;
}

void pps_event_set_filter(int (*allowed)(void))
{
    g_allowed = allowed;
}

static int refused(void)
{
    return g_allowed != NULL && !g_allowed();
}

int32_t pps_event_on_gpio(uint8_t pin, uint8_t edge, uint16_t handler)
{
    int32_t id;
    if (g_port == NULL || g_port->gpio_watch == NULL || refused()) {
        return HAL_E_ERROR;
    }
    if (edge < PPS_EVENT_EDGE_RISING || edge > PPS_EVENT_EDGE_BOTH || handler == 0u) {
        return HAL_E_RANGE;
    }
    lock();
    id = alloc_reg(KIND_GPIO, handler);
    if (id >= 0) {
        g_reg[id].pin = pin;
        g_reg[id].edge = edge;
    }
    unlock();
    if (id >= 0) {
        int r = g_port->gpio_watch(pin, edge);
        if (r < 0) {
            pps_event_cancel(id);
            return r;
        }
    }
    return id;
}

static int32_t add_timer(uint8_t kind, uint32_t ms, uint16_t handler)
{
    int32_t id;
    if (g_port == NULL || refused()) {
        return HAL_E_ERROR;
    }
    if (ms == 0u || handler == 0u) {
        return HAL_E_RANGE;
    }
    lock();
    id = alloc_reg(kind, handler);
    if (id >= 0) {
        g_reg[id].period = ms;
        g_reg[id].due = g_port->now_ms() + ms;
    }
    unlock();
    return id;
}

int32_t pps_event_every_ms(uint32_t ms, uint16_t handler)
{
    return add_timer(KIND_EVERY, ms, handler);
}

int32_t pps_event_after_ms(uint32_t ms, uint16_t handler)
{
    return add_timer(KIND_AFTER, ms, handler);
}

void pps_event_cancel(int32_t id)
{
    uint8_t pin = 0u;
    int was_gpio = 0, still = 0;
    uint32_t i;
    if (id < 0 || (uint32_t)id >= PPS_EVENT_MAX_REGS || refused()) {
        return;
    }
    lock();
    if (g_reg[id].kind != KIND_FREE) {
        was_gpio = g_reg[id].kind == KIND_GPIO;
        pin = g_reg[id].pin;
        g_reg[id].kind = KIND_FREE;
        g_reg[id].gen++; /* 積んである出来事を無効にする */
    }
    for (i = 0; i < PPS_EVENT_MAX_REGS; i++) {
        if (g_reg[i].kind == KIND_GPIO && g_reg[i].pin == pin) {
            still = 1;
        }
    }
    unlock();
    if (was_gpio && !still && g_port != NULL && g_port->gpio_unwatch != NULL) {
        g_port->gpio_unwatch(pin);
    }
}

uint32_t pps_event_dropped(void)
{
    return g_dropped;
}

uint32_t pps_event_active(void)
{
    uint32_t i, n = 0u;
    for (i = 0; i < PPS_EVENT_MAX_REGS; i++) {
        if (g_reg[i].kind != KIND_FREE) {
            n++;
        }
    }
    return n;
}

void pps_event_gpio_edge(uint8_t pin, bool level, uint32_t micros)
{
    uint32_t i;
    uint8_t want = level ? PPS_EVENT_EDGE_RISING : PPS_EVENT_EDGE_FALLING;
    lock();
    for (i = 0; i < PPS_EVENT_MAX_REGS; i++) {
        if (g_reg[i].kind == KIND_GPIO && g_reg[i].pin == pin && (g_reg[i].edge & want) != 0u) {
            (void)push((uint8_t)i, micros);
        }
    }
    unlock();
}

/* 期限が来たタイマーをキューに積み、次の期限までの ms を返す（タイマーがなければ 0xFFFFFFFF） */
static uint32_t service_timers(uint32_t now)
{
    uint32_t i, next = 0xFFFFFFFFu;
    lock();
    for (i = 0; i < PPS_EVENT_MAX_REGS; i++) {
        reg_t *r = &g_reg[i];
        if (r->kind != KIND_EVERY && r->kind != KIND_AFTER) {
            continue;
        }
        if ((int32_t)(now - r->due) >= 0) {
            if (r->kind == KIND_EVERY) {
                uint32_t n = 1u + (now - r->due) / r->period;
                r->due += n * r->period;
                r->pending += n;
            } else {
                r->pending = 1u;
                r->due = now + 0x7FFFFFFFu; /* 1 回きり：もう期限は来ない */
            }
            if (!r->queued && push((uint8_t)i, 0u)) {
                r->queued = 1u;
            }
        }
        if (r->kind == KIND_EVERY || r->pending == 0u) {
            uint32_t d = r->due - now;
            if ((int32_t)d < 0) {
                d = 0u;
            }
            if (r->queued == 0u || r->kind == KIND_EVERY) {
                if (d < next) {
                    next = d;
                }
            }
        }
    }
    unlock();
    return next;
}

/* 1 件取る。取り消されたものは捨てて次へ。取れたら 1 */
static int pop(ev_t *out, uint16_t *func, int *free_after)
{
    int got = 0;
    *free_after = 0;
    lock();
    while (g_head != g_tail) {
        ev_t e = g_q[g_head & (PPS_EVENT_QUEUE - 1u)];
        reg_t *r = &g_reg[e.reg];
        g_head++;
        if (r->kind == KIND_FREE || r->gen != e.gen) {
            continue;
        }
        if (r->kind == KIND_EVERY || r->kind == KIND_AFTER) {
            e.arg = r->pending;
            r->pending = 0u;
            r->queued = 0u;
            if (r->kind == KIND_AFTER) {
                *free_after = 1;
            }
        }
        *func = r->func;
        *out = e;
        got = 1;
        break;
    }
    unlock();
    return got;
}

pps_status pps_event_step(pps_vm *vm, int *state, uint32_t *wait_ms, int *in_handler)
{
    ev_t e;
    uint16_t func;
    int free_after;
    uint32_t next;
    *in_handler = 0;
    *wait_ms = 0u;
    *state = PPS_EVENT_STEP_RAN;
    if (pps_stop_requested(vm)) {
        return PPS_E_STOPPED;
    }
    next = service_timers(g_port->now_ms());
    if (pop(&e, &func, &free_after)) {
        uint32_t arg = e.arg;
        pps_status st;
        if (free_after) {
            pps_event_cancel((int32_t)e.reg);
        }
        st = pps_call(vm, func, &arg, 1u, NULL, 0u);
        if (st != PPS_OK) {
            *in_handler = 1;
        }
        return st;
    }
    if (pps_event_active() == 0u) {
        *state = PPS_EVENT_STEP_DONE;
        return PPS_OK;
    }
    *state = PPS_EVENT_STEP_IDLE;
    *wait_ms = next < 20u ? next : 20u; /* GPIO だけのときも 20 ms ごとに止める要求と新しい出来事を見る */
    return PPS_OK;
}

pps_status pps_event_loop(pps_vm *vm, int *in_handler)
{
    for (;;) {
        int state;
        uint32_t wait;
        pps_status st = pps_event_step(vm, &state, &wait, in_handler);
        if (st != PPS_OK || state == PPS_EVENT_STEP_DONE) {
            return st;
        }
        if (state == PPS_EVENT_STEP_IDLE) {
            g_port->sleep_ms(wait);
        }
    }
}
