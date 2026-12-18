/*
 * bench.c — Lua 5.4 との比較の本体（bench.h を参照）
 *
 * VM の外（ホスト側）のコードなので malloc を使ってよい（Lua のヒープに使う）。pps の側は静的なバッファだけで動かす。
 */
#include <stdlib.h>
#include <string.h>

#include "bench.h"
#include "lauxlib.h"
#include "lua.h"
#include "pps_bind.h"
#include "pps_vm.h"

/* pps の設定は NuttX ポートの既定値（vm/port/nuttx/Kconfig）と同じ */
#define STACK_CELLS 256u
#define MAX_FRAMES  32u
#define RAM_SIZE    8192u
#define MAX_SLOTS   16u
#define VERIFY_BUF  2048u
#define FILL        0xA5u /* 最大使用量を調べるための詰め物 */

static uint32_t      stack[STACK_CELLS];
static uint8_t       frames[MAX_FRAMES * PPS_FRAME_SIZE];
static uint8_t       ram[RAM_SIZE];
static pps_native_fn slots[MAX_SLOTS];
static uint8_t       verify_buf[VERIFY_BUF];
static pps_vm        vm;

/* bench_add(a: i32, b: i32) -> i32：(a + b) & 0xFFFF */
static pps_status pps_bench_add(pps_vm *v, const uint32_t *args, uint32_t *ret)
{
    (void)v;
    *ret = (args[0] + args[1]) & 0xFFFFu;
    return PPS_OK;
}

static int lua_bench_add(lua_State *L)
{
    lua_Integer a = luaL_checkinteger(L, 1);
    lua_Integer b = luaL_checkinteger(L, 2);
    lua_pushinteger(L, (a + b) & 0xFFFF);
    return 1;
}

size_t bench_sizeof_pps_vm(void)
{
    return sizeof(pps_vm);
}

const char *bench_lua_release(unsigned *int_bits)
{
    *int_bits = (unsigned)(sizeof(lua_Integer) * 8u);
    return LUA_RELEASE;
}

static uint32_t elapsed_us(const struct bench_clock *clk, uint32_t t0)
{
    uint32_t d = clk->now() - t0; /* 符号なしの引き算なのでラップしても正しい */
    return (uint32_t)(((uint64_t)d * 1000000u) / clk->freq);
}

/* buf の末尾から見て、詰め物でない最後のバイトまでの長さ（＝使った量） */
static uint32_t used_bytes(const uint8_t *buf, uint32_t len)
{
    while (len > 0u && buf[len - 1u] == FILL) {
        len--;
    }
    return len;
}

/* 値スタックは下から積むので、詰め物が残っていない先頭からの長さを数える */
static uint32_t used_cells(void)
{
    uint32_t n = STACK_CELLS;
    while (n > 0u && stack[n - 1u] == 0xA5A5A5A5u) {
        n--;
    }
    return n;
}

static void bench_pps(const struct bench_workload *w, const struct bench_clock *clk, int32_t n, unsigned repeat,
                      struct bench_side *s)
{
    static pps_native_def natives[1];
    static const uint8_t add_types[3] = { PPS_T_I32, PPS_T_I32, PPS_T_I32 };
    pps_config cfg;
    int32_t f_setup, f_run;
    uint32_t args[1], ret = 0, t0, verify_used;
    unsigned i;

    natives[0].name = "bench_add";
    natives[0].name_hash = pps_fnv1a("bench_add");
    natives[0].n_args = 2u;
    natives[0].n_ret = 1u;
    natives[0].sig = pps_sig(add_types, 3u);
    natives[0].fn = pps_bench_add;

    memset(stack, FILL, sizeof(stack));
    memset(frames, FILL, sizeof(frames));
    memset(verify_buf, FILL, sizeof(verify_buf));

    memset(&cfg, 0, sizeof(cfg));
    cfg.stack = stack;           cfg.stack_cells = STACK_CELLS;
    cfg.frames = frames;         cfg.max_frames = MAX_FRAMES;
    cfg.ram = ram;               cfg.ram_size = RAM_SIZE;
    cfg.natives = natives;       cfg.n_natives = 1u;
    cfg.native_slots = slots;    cfg.max_slots = MAX_SLOTS;
    cfg.verify_buf = verify_buf; cfg.verify_buf_size = VERIFY_BUF;
    cfg.natives_sorted = 1u;

    s->ok = 0;
    s->code = w->ppb_size;
    t0 = clk->now();
    if (pps_vm_init(&vm, &cfg) != PPS_OK || pps_load(&vm, w->ppb, w->ppb_size) != PPS_OK) {
        return;
    }
    s->load_us = elapsed_us(clk, t0);
    verify_used = used_bytes(verify_buf, VERIFY_BUF);

    f_setup = pps_find_export(&vm, "setup");
    f_run = pps_find_export(&vm, "run");
    if (f_run < 0) {
        return;
    }
    s->run_us = UINT32_MAX;
    for (i = 0; i < repeat; i++) {
        uint32_t us;
        if (f_setup >= 0 && pps_call(&vm, (uint16_t)f_setup, NULL, 0u, NULL, 0u) != PPS_OK) {
            return;
        }
        args[0] = (uint32_t)n;
        t0 = clk->now();
        if (pps_call(&vm, (uint16_t)f_run, args, 1u, &ret, 1u) != PPS_OK) {
            return;
        }
        us = elapsed_us(clk, t0);
        if (us < s->run_us) {
            s->run_us = us;
        }
    }
    s->result = pps_arg_i32(ret);
    /* グローバルは RAM 領域の先頭（モジュールの globals_size バイト。ホストからはモジュールのヘッダで分かる値） */
    s->ram = (uint32_t)sizeof(pps_vm) + (uint32_t)vm.globals_size + used_cells() * 4u +
             used_bytes(frames, sizeof(frames)) + (uint32_t)vm.n_mod_natives * (uint32_t)sizeof(pps_native_fn);
    s->ram_load = s->ram + verify_used;
    s->ok = 1;
}

/* Lua のヒープを数える lua_Alloc */
struct heap {
    size_t cur, peak;
};

static void *counting_alloc(void *ud, void *ptr, size_t osize, size_t nsize)
{
    struct heap *h = ud;
    if (ptr == NULL) {
        osize = 0u; /* ptr が NULL のとき osize はオブジェクトの種類を表す */
    }
    if (nsize == 0u) {
        free(ptr);
        h->cur -= osize;
        return NULL;
    }
    ptr = realloc(ptr, nsize);
    if (ptr != NULL) {
        h->cur = h->cur - osize + nsize;
        if (h->cur > h->peak) {
            h->peak = h->cur;
        }
    }
    return ptr;
}

struct dump_buf {
    char  *p;
    size_t len, cap;
};

static int buf_writer(lua_State *L, const void *p, size_t sz, void *ud)
{
    struct dump_buf *b = ud;
    (void)L;
    if (b->len + sz > b->cap) {
        size_t cap = (b->len + sz) * 2u;
        char *q = realloc(b->p, cap);
        if (q == NULL) {
            return 1;
        }
        b->p = q;
        b->cap = cap;
    }
    memcpy(b->p + b->len, p, sz);
    b->len += sz;
    return 0;
}

/* ソースをコンパイルし、strip したバイトコードを作る（計測の外で行う。pps の .ppb も PC で作ったもの） */
static int lua_precompile(const struct bench_workload *w, struct dump_buf *out)
{
    lua_State *L = luaL_newstate();
    int ok;
    if (L == NULL) {
        return 0;
    }
    ok = luaL_loadbuffer(L, w->lua, w->lua_size, w->name) == LUA_OK && lua_dump(L, buf_writer, out, 1) == 0;
    lua_close(L);
    return ok;
}

static void bench_lua(const struct bench_workload *w, const struct bench_clock *clk, int32_t n, unsigned repeat,
                      struct bench_side *s)
{
    struct heap h = { 0u, 0u };
    struct dump_buf bc = { NULL, 0u, 0u };
    lua_State *L;
    uint32_t t0;
    unsigned i;

    s->ok = 0;
    if (!lua_precompile(w, &bc)) {
        free(bc.p);
        return;
    }
    s->code = (uint32_t)bc.len;

    t0 = clk->now();
    L = lua_newstate(counting_alloc, &h);
    if (L == NULL) {
        free(bc.p);
        return;
    }
    lua_register(L, "bench_add", lua_bench_add);
    if (luaL_loadbufferx(L, bc.p, bc.len, w->name, "b") != LUA_OK || lua_pcall(L, 0, 0, 0) != LUA_OK) {
        goto done;
    }
    s->load_us = elapsed_us(clk, t0);
    s->ram_load = (uint32_t)h.peak;

    s->run_us = UINT32_MAX;
    s->ram = 0u;
    for (i = 0; i < repeat; i++) {
        uint32_t us;
        if (lua_getglobal(L, "setup") == LUA_TFUNCTION) {
            if (lua_pcall(L, 0, 0, 0) != LUA_OK) {
                goto done;
            }
        } else {
            lua_pop(L, 1);
        }
        /* setup が前の回のテーブルをごみにするので、毎回 run の前に完全な GC をして、GC の状態を回ごとにそろえる
           （時間にも RAM にも、前の回のごみが影響しないように）。RAM は run の間のピークの、回ごとの最大 */
        lua_gc(L, LUA_GCCOLLECT);
        h.peak = h.cur;
        lua_getglobal(L, "run");
        lua_pushinteger(L, n);
        t0 = clk->now();
        if (lua_pcall(L, 1, 1, 0) != LUA_OK) {
            goto done;
        }
        us = elapsed_us(clk, t0);
        if (us < s->run_us) {
            s->run_us = us;
        }
        if (h.peak > s->ram) {
            s->ram = (uint32_t)h.peak;
        }
        s->result = (int32_t)lua_tointeger(L, -1);
        lua_pop(L, 1);
    }
    if (s->ram_load < s->ram) {
        s->ram_load = s->ram;
    }
    s->ok = 1;
done:
    lua_close(L);
    free(bc.p);
}

int bench_run(const struct bench_workload *w, const struct bench_clock *clk, int device, unsigned repeat,
              struct bench_result *r)
{
    memset(r, 0, sizeof(*r));
    r->w = w;
    r->n = device ? w->n_device : w->n_host;
    if (repeat == 0u) {
        repeat = 1u;
    }
    bench_pps(w, clk, r->n, repeat, &r->pps);
    bench_lua(w, clk, r->n, repeat, &r->lua);
    return r->pps.ok && r->lua.ok && r->pps.result == r->lua.result;
}
