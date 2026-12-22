/*
 * loader.c — VM の初期化、ヘッダ解析・ネイティブ解決・__init 実行（spec/bytecode.md §6）
 *
 * 手順1〜4（ヘッダと表の検査）は常に行う。手順5・6 は verify.c（PPS_TRUSTED_BYTECODE で省略）。
 */
#include <string.h>

#include "pps_internal.h"

pps_status pps_vm_init(pps_vm *vm, const pps_config *cfg)
{
    if (vm == NULL || cfg == NULL) {
        return PPS_E_BADMOD;
    }
    memset(vm, 0, sizeof(*vm));

    if (cfg->stack == NULL || cfg->stack_cells == 0u ||
        cfg->frames == NULL || cfg->max_frames == 0u ||
        (cfg->ram == NULL && cfg->ram_size != 0u) ||
        (cfg->natives == NULL && cfg->n_natives != 0u) ||
        (cfg->native_slots == NULL && cfg->max_slots != 0u)) {
        return PPS_E_BADMOD;
    }
#ifndef PPS_TRUSTED_BYTECODE
    if (cfg->verify_buf == NULL || cfg->verify_buf_size == 0u) {
        return PPS_E_BADMOD;
    }
#endif
    if (cfg->natives_sorted > 1u) {
        return PPS_E_BADMOD;
    }
    if (cfg->natives_sorted != 0u) {
        /* 二分探索の前提（狭義の昇順）を確かめる。重複もここで拒否される。 */
        uint16_t i;
        for (i = 1u; i < cfg->n_natives; i++) {
            if (cfg->natives[i - 1u].name_hash >= cfg->natives[i].name_hash) {
                return PPS_E_BADMOD;
            }
        }
    }
    vm->cfg = *cfg;
    return PPS_OK;
}

/* ホストの登録表から名前ハッシュで探す（natives_sorted なら二分探索） */
static const pps_native_def *find_native(const pps_vm *vm, uint32_t hash)
{
    uint16_t i;
    if (vm->cfg.natives_sorted != 0u) {
        uint16_t lo = 0u, hi = vm->cfg.n_natives; /* [lo, hi) */
        while (lo < hi) {
            uint16_t mid = (uint16_t)(lo + (uint16_t)((hi - lo) / 2u));
            uint32_t h = vm->cfg.natives[mid].name_hash;
            if (h == hash) {
                return &vm->cfg.natives[mid];
            }
            if (h < hash) {
                lo = (uint16_t)(mid + 1u);
            } else {
                hi = mid;
            }
        }
        return NULL;
    }
    for (i = 0; i < vm->cfg.n_natives; i++) {
        if (vm->cfg.natives[i].name_hash == hash) {
            return &vm->cfg.natives[i];
        }
    }
    return NULL;
}

/* 手順1〜6。成功すれば vm の各ポインタが設定されている。 */
static pps_status check_module(pps_vm *vm, const uint8_t *m, uint32_t size)
{
    uint16_t flags, n_funcs, n_natives, n_exports, n_gexports;
    uint32_t globals_size, rom_size, code_size, off, i;

    /* 手順1：magic・version・flags・各サイズ */
    if (m == NULL || size < PPS_HEADER_SIZE ||
        m[0] != 'P' || m[1] != 'P' || m[2] != 'B' || m[3] != '0' ||
        pps_rd16(m + 4) != PPS_VERSION || pps_rd32(m + 28) != 0u) {
        return PPS_E_BADMOD;
    }
    flags = pps_rd16(m + 6);
#ifdef PPS_ENABLE_F32
    if ((flags & ~PPS_FLAG_F32) != 0u) {
        return PPS_E_BADMOD;
    }
#else
    if (flags != 0u) {
        return PPS_E_BADMOD;
    }
#endif
    n_funcs = pps_rd16(m + 8);
    n_natives = pps_rd16(m + 10);
    n_exports = pps_rd16(m + 12);
    n_gexports = pps_rd16(m + 14);
    globals_size = pps_rd32(m + 16);
    rom_size = pps_rd32(m + 20);
    code_size = pps_rd32(m + 24);
    if (n_funcs == 0u || n_natives > 256u || n_natives > vm->cfg.max_slots ||
        (globals_size & 3u) != 0u || (rom_size & 3u) != 0u ||
        globals_size > vm->cfg.ram_size || globals_size >= PPS_REF_ROM || rom_size >= PPS_REF_ROM) {
        return PPS_E_BADMOD;
    }
    /* 表の合計は 16bit の数 × 12 以下の和なので 32bit に収まる。ROM とコードは引き算で比べる */
    off = PPS_HEADER_SIZE + PPS_ENTRY_SIZE * ((uint32_t)n_natives + n_exports) +
          PPS_GEXP_SIZE * (uint32_t)n_gexports + PPS_FUNC_SIZE * (uint32_t)n_funcs;
    if (off > size || rom_size > size - off || code_size > size - off - rom_size) {
        return PPS_E_BADMOD;
    }

    vm->mod = m;
    vm->ntab = m + PPS_HEADER_SIZE;
    vm->exports = vm->ntab + PPS_ENTRY_SIZE * (uint32_t)n_natives;
    vm->funcs = vm->exports + PPS_ENTRY_SIZE * (uint32_t)n_exports + PPS_GEXP_SIZE * (uint32_t)n_gexports;
    vm->rom = vm->funcs + PPS_FUNC_SIZE * (uint32_t)n_funcs;
    vm->code = vm->rom + rom_size;
    vm->code_size = code_size;
    vm->n_funcs = n_funcs;
    vm->n_exports = n_exports;
    vm->n_gexports = n_gexports;
    vm->n_mod_natives = n_natives;
    vm->globals_size = globals_size;
    vm->rom_size = rom_size;

    /* 手順2：ネイティブ表をホストの登録表と照合し、番号→関数の対応表を作る */
    for (i = 0; i < n_natives; i++) {
        const uint8_t *e = vm->ntab + i * PPS_ENTRY_SIZE;
        const pps_native_def *d = find_native(vm, pps_rd32(e));
        uint16_t sig = pps_rd16(e + 6);
        if (d == NULL || d->fn == NULL || d->n_args != e[4] || d->n_ret != e[5] ||
            (sig != 0u && d->sig != 0u && sig != d->sig)) {
            return PPS_E_BADMOD;
        }
        vm->cfg.native_slots[i] = d->fn;
    }

    /* 手順3：関数表 */
    for (i = 0; i < n_funcs; i++) {
        const uint8_t *f = pps_func_entry(vm, i);
        if (pps_rd32(f) >= code_size || f[5] < f[4] || f[7] > 2u || (pps_rd16(f + 10) & ~1u) != 0u) {
            return PPS_E_BADMOD;
        }
        /* task（reserved のビット 0）は引数・戻り値・フレーム領域を持たない。関数 0 は task にできない */
        if ((f[10] & 1u) != 0u && (i == 0u || f[4] != 0u || f[7] != 0u || pps_func_frame(f) != 0u)) {
            return PPS_E_BADMOD;
        }
        if (i == 0u && (f[4] != 0u || f[7] != 0u)) {
            return PPS_E_BADMOD;
        }
    }

    /* 手順4：エクスポート表 */
    for (i = 0; i < n_exports; i++) {
        if (pps_rd16(vm->exports + i * PPS_ENTRY_SIZE + 4u) >= n_funcs) {
            return PPS_E_BADMOD;
        }
    }
    for (i = 0; i < n_gexports; i++) {
        const uint8_t *g = vm->exports + (uint32_t)n_exports * PPS_ENTRY_SIZE + i * PPS_GEXP_SIZE;
        uint32_t gsize = pps_rd32(g + 8);
        if (gsize > globals_size || pps_rd32(g + 4) > globals_size - gsize) {
            return PPS_E_BADMOD;
        }
    }

#ifndef PPS_TRUSTED_BYTECODE
    /* 手順5・6 */
    return pps_verify(vm);
#else
    return PPS_OK;
#endif
}

pps_status pps_load(pps_vm *vm, const uint8_t *m, uint32_t size)
{
    pps_status st;

    vm->state = 0u;
    vm->stop = 0u;
    vm->mod = NULL;
    vm->sp = 0u;
    vm->n_frames = 0u;
    vm->trap_pc = 0u;
    vm->trap_arg = 0u;

    st = check_module(vm, m, size);
    if (st != PPS_OK) {
        vm->mod = NULL;
        return st;
    }

    if (vm->cfg.ram_size != 0u) {
        memset(vm->cfg.ram, 0, vm->cfg.ram_size);
    }
    vm->state = PPS_ST_LOADED;
    pps_arena_reset(vm);

    /* 関数0（__init）でグローバルを初期化する */
    st = pps_call(vm, 0u, NULL, 0u, NULL, 0u);
    if (st != PPS_OK) {
        vm->state = 0u;
        vm->mod = NULL;
    }
    return st;
}

int32_t pps_find_export(const pps_vm *vm, const char *name)
{
    uint32_t h;
    uint16_t i;

    if ((vm->state & PPS_ST_LOADED) == 0u || name == NULL) {
        return -1;
    }
    h = pps_fnv1a(name);
    for (i = 0; i < vm->n_exports; i++) {
        const uint8_t *e = vm->exports + (uint32_t)i * PPS_ENTRY_SIZE;
        if (pps_rd32(e) == h) {
            return (int32_t)pps_rd16(e + 4);
        }
    }
    return -1;
}

int32_t pps_find_global(const pps_vm *vm, const char *name, uint32_t *size)
{
    uint32_t h;
    uint16_t i;

    if ((vm->state & PPS_ST_LOADED) == 0u || name == NULL) {
        return -1;
    }
    h = pps_fnv1a(name);
    for (i = 0; i < vm->n_gexports; i++) {
        const uint8_t *g = vm->exports + (uint32_t)vm->n_exports * PPS_ENTRY_SIZE + (uint32_t)i * PPS_GEXP_SIZE;
        if (pps_rd32(g) == h) {
            if (size != NULL) {
                *size = pps_rd32(g + 8);
            }
            return (int32_t)pps_rd32(g + 4);
        }
    }
    return -1;
}

void pps_request_stop(pps_vm *vm)
{
    vm->stop = 1u;
}

int pps_stop_requested(const pps_vm *vm)
{
    return vm->stop != 0u;
}

uint32_t pps_trap_pc(const pps_vm *vm)
{
    return vm->trap_pc;
}

uint8_t pps_trap_arg(const pps_vm *vm)
{
    return vm->trap_arg;
}

uint16_t pps_trap_depth(const pps_vm *vm)
{
    return vm->n_frames;
}

uint32_t pps_trap_caller_pc(const pps_vm *vm, uint16_t level)
{
    /* フレーム k（1 ≤ k < 深さ）は深さ k の関数が積んだもので、戻り pc は呼び出し命令（CALL・CALLI、3 バイト）の次 */
    if (level == 0u || level >= vm->n_frames) {
        return PPS_NO_PC;
    }
    return pps_rd32(vm->cfg.frames + (uint32_t)(vm->n_frames - level) * PPS_FRAME_SIZE) - 3u;
}
