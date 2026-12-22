/*
 * verify.c — ロード時検証（spec/bytecode.md §6 の手順5・6）
 *
 * PPS_TRUSTED_BYTECODE を定義すると、この検証は省かれる。
 *
 * 関数ごとに、作業配列 verify_buf（関数のコード長と同じバイト数）を使って 3 回走査する。
 *   走査1：先頭から命令をデコードし、opcode・オペランドの長さと範囲を確かめ、命令の先頭に印を付ける。
 *   走査2：ジャンプ先が関数内の命令の先頭であることを確かめる。
 *   走査3：スタックの深さを抽象実行で確かめる。作業配列の命令の先頭に「深さ＋1」を入れる（0 は未到達）。
 *          深さが決まった命令を先頭から順に処理し、後方のジャンプで新しく深さが決まったら、
 *          もう一度先頭から走査する（新しい命令に深さが付かなくなるまで繰り返す）。
 *          深さ＋1 を 1 バイトに入れるため、max_stack は 254 以下に限る。
 */
#include <string.h>

#include "pps_internal.h"

#ifndef PPS_TRUSTED_BYTECODE

/*
 * opcode ごとの情報（pps_opcodes.h の X-macro から生成）。1 バイトに詰める：
 *   bit7-4：オペランドの種類 + 1（0 は未定義の opcode）
 *   bit3-2：pops（CALL/CALLN の -1 は 3 になるが、opcode で別に扱う）
 *   bit1-0：pushes
 */
#define PPS_OPINFO_TABLE_SIZE 0x91u
#define PPS_X_INFO(name, code, opd, pops, pushes) \
    [code] = (uint8_t)((((unsigned)(opd) + 1u) << 4) | (((unsigned)(pops) & 3u) << 2) | ((unsigned)(pushes) & 3u)),
static const uint8_t pps_opinfo[PPS_OPINFO_TABLE_SIZE] = {
    PPS_OPCODES_ALL(PPS_X_INFO)
};
#undef PPS_X_INFO

#define OI_KIND(i)   ((pps_operand_kind)(((i) >> 4) - 1u))
#define OI_POPS(i)   (((uint32_t)(i) >> 2) & 3u)
#define OI_PUSHES(i) ((uint32_t)(i) & 3u)

#define PPS_MAX_VERIFIED_STACK 254u

/* 関数のコード範囲の終わり：code_off が次に大きい関数の手前、なければ code_size */
static uint32_t func_end(const pps_vm *vm, uint32_t start)
{
    uint32_t end = vm->code_size;
    uint32_t i;
    for (i = 0; i < vm->n_funcs; i++) {
        uint32_t o = pps_rd32(pps_func_entry(vm, i));
        if (o > start && o < end) {
            end = o;
        }
    }
    return end;
}

/* rel8/rel16 の符号付き値 */
static int32_t rel8_at(const uint8_t *p)
{
    return (int32_t)p[0] - (int32_t)((p[0] & 0x80u) << 1);
}

static int32_t rel16_at(const uint8_t *p)
{
    uint32_t v = pps_rd16(p);
    return (int32_t)v - (int32_t)((v & 0x8000u) << 1);
}

/* 命令の長さ（オペランドを含む）。c は関数のコードの先頭、len は関数の長さ、pc は命令の位置。
   未定義の opcode か、オペランドが関数の範囲をはみ出すなら 0。 */
static uint32_t instr_len(const pps_vm *vm, const uint8_t *c, uint32_t len, uint32_t pc)
{
    uint8_t op = c[pc];
    uint8_t info;
    uint32_t n;

    if (op >= PPS_OPINFO_TABLE_SIZE || (info = pps_opinfo[op]) == 0u) {
        return 0u;
    }
    if ((op & 0xF0u) == 0x60u) {
        /* f32 命令は、VM が対応していて、モジュールの flags bit0 が立っているときだけ */
#ifdef PPS_ENABLE_F32
        if ((pps_rd16(vm->mod + 6) & PPS_FLAG_F32) == 0u) {
            return 0u;
        }
#else
        (void)vm;
        return 0u;
#endif
    }
    if (OI_KIND(info) == PPS_OPD_SWITCH) {
        if (len - pc < 2u) {
            return 0u;
        }
        n = 4u + 2u * (uint32_t)c[pc + 1u];
    } else {
        n = 1u + pps_operand_len(OI_KIND(info));
    }
    return n <= len - pc ? n : 0u;
}

/* 走査1で確かめる、ジャンプ以外のオペランドの範囲 */
static int operand_ok(const pps_vm *vm, const uint8_t *f, const uint8_t *p)
{
    uint8_t n_locals = f[5];
    switch (p[0]) {
    case PPS_OP_LDL:
    case PPS_OP_STL:
    case PPS_OP_TEEL:
    case PPS_OP_INCL:
    case PPS_OP_LDF32:
        return p[1] < n_locals;
    case PPS_OP_LDL0:
    case PPS_OP_LDL1:
    case PPS_OP_LDL2:
    case PPS_OP_LDL3:
        return (uint32_t)p[0] - PPS_OP_LDL0 < n_locals;
    case PPS_OP_LDG:
    case PPS_OP_STG:
        return (uint32_t)pps_rd16(p + 1) * 4u + 4u <= vm->globals_size;
    case PPS_OP_GADDR:
        return pps_rd16(p + 1) < vm->globals_size;
    case PPS_OP_LADDR:
        return pps_rd16(p + 1) < pps_func_frame(f);
    case PPS_OP_CALL:
        /* 呼び先は task ではない（task は pps_task_run だけで動く） */
        return pps_rd16(p + 1) < vm->n_funcs && (pps_func_entry(vm, pps_rd16(p + 1))[10] & 1u) == 0u;
    case PPS_OP_YIELD:
        return (f[10] & 1u) != 0u;
    case PPS_OP_CALLN:
        return p[1] < vm->n_mod_natives;
    case PPS_OP_CALLI:
        return p[2] <= 2u;
    case PPS_OP_PUSH_ROM:
        return pps_rd16(p + 1) < vm->rom_size;
    default:
        return 1;
    }
}

/* 分岐命令のジャンプ先を順に返す。k 番目がなければ 0 を返す。
   ジャンプ量はどれも次の命令の先頭（TSWITCH では表の末尾）から数える。 */
static int jump_target(const uint8_t *c, uint32_t pc, uint32_t ilen, uint32_t k, int32_t *target)
{
    int32_t next = (int32_t)(pc + ilen);
    switch (OI_KIND(pps_opinfo[c[pc]])) {
    case PPS_OPD_REL16:
        if (k != 0u) {
            return 0;
        }
        *target = next + rel16_at(c + pc + 1u);
        return 1;
    case PPS_OPD_REL8:
        if (k != 0u) {
            return 0;
        }
        *target = next + rel8_at(c + pc + 1u);
        return 1;
    case PPS_OPD_SWITCH:
        /* k = 0 が default（pc+2）、k = 1.. が case k-1（pc+4+2(k-1)） */
        if (k > c[pc + 1u]) {
            return 0;
        }
        *target = next + rel16_at(c + pc + 2u + 2u * k);
        return 1;
    default:
        return 0;
    }
}

/* 走査3：後続の命令に深さを伝える。未到達なら設定し、到達済みなら一致を確かめる。 */
static int set_depth(uint8_t *buf, uint32_t pc, uint32_t t, uint32_t depth, int *changed)
{
    if (buf[t] == 0u) {
        buf[t] = (uint8_t)(depth + 1u);
        if (t <= pc) {
            *changed = 1; /* 後方への分岐：もう一度走査する */
        }
        return 1;
    }
    return buf[t] == depth + 1u;
}

static pps_status verify_func(const pps_vm *vm, const uint8_t *f)
{
    uint32_t start = pps_rd32(f);
    uint32_t len = func_end(vm, start) - start;
    const uint8_t *c = vm->code + start;
    uint8_t *buf = vm->cfg.verify_buf;
    uint32_t max_stack = f[6];
    uint32_t n_ret = f[7];
    uint32_t pc, k, ilen = 0u;
    int32_t t;
    uint8_t last = 0u;
    int changed;

    if (len > vm->cfg.verify_buf_size || max_stack > PPS_MAX_VERIFIED_STACK) {
        return PPS_E_BADMOD;
    }

    /* 走査1：命令の先頭に印を付ける */
    memset(buf, 0, len);
    for (pc = 0; pc < len; pc += ilen) {
        ilen = instr_len(vm, c, len, pc);
        if (ilen == 0u || !operand_ok(vm, f, c + pc)) {
            return PPS_E_BADMOD;
        }
        buf[pc] = 1u;
        last = c[pc];
    }
    /* 関数の末尾を素通りしないこと（最後の命令が RET・RET1・RET2・JMP・JMP_S・TRAP） */
    if (last != PPS_OP_RET && last != PPS_OP_RET1 && last != PPS_OP_RET2 && last != PPS_OP_JMP &&
        last != PPS_OP_JMP_S && last != PPS_OP_TRAP) {
        return PPS_E_BADMOD;
    }

    /* 走査2：ジャンプ先は関数内の命令の先頭 */
    for (pc = 0; pc < len; pc += ilen) {
        ilen = instr_len(vm, c, len, pc);
        for (k = 0; jump_target(c, pc, ilen, k, &t); k++) {
            if (t < 0 || (uint32_t)t >= len || buf[t] == 0u) {
                return PPS_E_BADMOD;
            }
        }
    }

    /* 走査3：スタックの深さ。ジャンプ先と次の命令はどれも命令の先頭だと分かっている。 */
    memset(buf, 0, len);
    buf[0] = 1u; /* 入口の深さは 0 */
    do {
        changed = 0;
        for (pc = 0; pc < len; pc += ilen) {
            uint8_t op = c[pc];
            uint32_t d, pops, pushes, nd;
            ilen = instr_len(vm, c, len, pc);
            if (buf[pc] == 0u) {
                continue; /* まだ到達していない */
            }
            d = buf[pc] - 1u;
            if (op == PPS_OP_CALL) {
                const uint8_t *g = pps_func_entry(vm, pps_rd16(c + pc + 1u));
                pops = g[4];
                pushes = g[7];
            } else if (op == PPS_OP_CALLN) {
                const uint8_t *ne = vm->ntab + (uint32_t)c[pc + 1u] * PPS_ENTRY_SIZE;
                pops = ne[4];
                pushes = ne[5];
            } else if (op == PPS_OP_CALLI) {
                pops = (uint32_t)c[pc + 1u] + 1u;
                pushes = c[pc + 2u];
            } else {
                pops = OI_POPS(pps_opinfo[op]);
                pushes = OI_PUSHES(pps_opinfo[op]);
            }
            if (d < pops) {
                return PPS_E_BADMOD;
            }
            nd = d - pops + pushes;
            if (nd > max_stack) {
                return PPS_E_BADMOD;
            }
            if (op == PPS_OP_RET) {
                /* RET は深さ0、値を返さない関数だけ（値を返す関数で RET すると呼び出し元の深さが狂う） */
                if (d != 0u || n_ret != 0u) {
                    return PPS_E_BADMOD;
                }
                continue;
            }
            if (op == PPS_OP_RET1 || op == PPS_OP_RET2) {
                uint32_t want = op == PPS_OP_RET1 ? 1u : 2u;
                if (d != want || n_ret != want) {
                    return PPS_E_BADMOD;
                }
                continue;
            }
            if (op == PPS_OP_TRAP) {
                continue;
            }
            if (op == PPS_OP_YIELD && d != 0u) {
                return PPS_E_BADMOD;
            }
            for (k = 0; jump_target(c, pc, ilen, k, &t); k++) {
                if (!set_depth(buf, pc, (uint32_t)t, nd, &changed)) {
                    return PPS_E_BADMOD;
                }
            }
            if (op != PPS_OP_JMP && op != PPS_OP_JMP_S && op != PPS_OP_TSWITCH) {
                /* 次の命令へ進む。最後の命令は RET・RET1・JMP・JMP_S・TRAP のどれかなので、
                   ここに来る命令は最後ではなく、pc + ilen < len。 */
                if (!set_depth(buf, pc, pc + ilen, nd, &changed)) {
                    return PPS_E_BADMOD;
                }
            }
        }
    } while (changed);
    return PPS_OK;
}

pps_status pps_verify(const pps_vm *vm)
{
    uint32_t i;
    for (i = 0; i < vm->n_funcs; i++) {
        pps_status st = verify_func(vm, pps_func_entry(vm, i));
        if (st != PPS_OK) {
            return st;
        }
    }
    return PPS_OK;
}

#else
typedef int pps_verify_disabled; /* C99 では空の翻訳単位が許されない */
#endif
