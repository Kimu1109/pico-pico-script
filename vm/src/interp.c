/*
 * interp.c — ディスパッチループ（spec/bytecode.md §2〜§5）
 *
 * ディスパッチは PPS_USE_COMPUTED_GOTO なら computed goto（GCC/Clang 拡張）、なければ switch。
 * 命令の実装は CASE()/NEXT マクロで両方に共通にしている。
 *
 * 規則：
 * - 各命令はオペランドを ip からの相対位置で読み、最後に ip を進める。
 *   こうしておくと、トラップ時の命令の先頭は常に ip - 1 になる。
 * - 検証済みのコードを前提に、ローカル番号・ジャンプ先・スタックの深さは実行時に検査しない。
 *   実行時に検査するのは ref の範囲・除算の0・BCHK・CALL 時のスタック残量とフレーム領域の残り・CALLI の関数の番号と型・アリーナ残量だけ。
 * - フレーム領域（spec §2）の先頭 mtop は pps_run の局所変数に持つ（pps_vm は増やさない）。
 * - 整数演算はすべて uint32_t で行い、符号付きの意味は明示的に組み立てる（未定義動作を書かない）。
 */
#include <string.h>

#include "pps_internal.h"

#if defined(PPS_USE_COMPUTED_GOTO) && !(defined(__GNUC__) || defined(__clang__))
#undef PPS_USE_COMPUTED_GOTO
#endif

#define PPS_HOST_RET 0xFFFFFFFFu /* ホストから呼ばれたフレームの戻り pc */

/* 符号付きのオペランド（8/16bit）を int32_t に。実装定義の変換を使わない。 */
static inline int32_t pps_s8(uint8_t v)
{
    return (int32_t)v - (int32_t)((v & 0x80u) << 1);
}

static inline int32_t pps_s16(uint16_t v)
{
    return (int32_t)v - (int32_t)(((uint32_t)v & 0x8000u) << 1);
}

/* 32bit 値の下位 8/16bit を符号拡張 */
static inline uint32_t pps_sext8(uint32_t v)
{
    return ((v & 0xFFu) ^ 0x80u) - 0x80u;
}

static inline uint32_t pps_sext16(uint32_t v)
{
    return ((v & 0xFFFFu) ^ 0x8000u) - 0x8000u;
}

/* 符号付き比較：符号ビットを反転すると符号なし比較に帰着できる */
#define PPS_SLT(a, b) (((a) ^ 0x80000000u) < ((b) ^ 0x80000000u))

/* 符号付き除算・剰余（b != 0）。大きさで計算し、符号を付け直す。
   INT32_MIN / -1 は INT32_MIN、INT32_MIN % -1 は 0 になる。 */
static inline uint32_t pps_div_s(uint32_t a, uint32_t b)
{
    uint32_t na = a >> 31, nb = b >> 31;
    uint32_t ma = na ? 0u - a : a, mb = nb ? 0u - b : b;
    uint32_t q = ma / mb;
    return (na ^ nb) ? 0u - q : q;
}

static inline uint32_t pps_rem_s(uint32_t a, uint32_t b)
{
    uint32_t na = a >> 31, nb = b >> 31;
    uint32_t ma = na ? 0u - a : a, mb = nb ? 0u - b : b;
    uint32_t r = ma % mb;
    return na ? 0u - r : r;
}

/* 算術右シフト（負数の >> は処理系定義なので、符号ビットを明示的に埋める） */
static inline uint32_t pps_sar(uint32_t a, uint32_t n)
{
    n &= 31u;
    return (a & 0x80000000u) ? ~((~a) >> n) : (a >> n);
}

#ifdef PPS_ENABLE_F32
static inline float pps_u2f(uint32_t u)
{
    float f;
    memcpy(&f, &u, sizeof(f));
    return f;
}

static inline uint32_t pps_f2u(float f)
{
    uint32_t u;
    memcpy(&u, &f, sizeof(u));
    return u;
}

/* F2I：0方向へ切り捨て。NaN は 0、範囲外は INT32_MIN/MAX に飽和 */
static inline uint32_t pps_f2i(float f)
{
    if (f != f) {
        return 0u;
    }
    if (f >= 2147483648.0f) {
        return 0x7FFFFFFFu;
    }
    if (f < -2147483648.0f) {
        return 0x80000000u;
    }
    return (uint32_t)(int32_t)f; /* int32_t → uint32_t は剰余で定義される */
}

/* I2F：u32 を i32 として解釈して float に */
static inline float pps_i2f(uint32_t a)
{
    if (a & 0x80000000u) {
        return -(float)(0u - a);
    }
    return (float)a;
}
#endif

/* フレームの読み書き（戻り pc u32、fp u16、関数番号 u16） */
static inline void pps_push_frame(uint8_t *fr, uint32_t ret_pc, uint32_t fp, uint32_t func)
{
    pps_wr32(fr, ret_pc);
    pps_wr16(fr + 4, fp);
    pps_wr16(fr + 6, func);
}

/*
 * PPS_STEP_LIMIT：ファジング専用。1 回の pps_call で実行する命令数の上限で、超えると PPS_E_TRAP。
 * 無限ループするモジュールでファザが止まらないようにする。通常のビルドでは定義しない。
 */
#ifdef PPS_STEP_LIMIT
#define STEP_CHECK if (++steps > (uint32_t)(PPS_STEP_LIMIT)) { st = PPS_E_TRAP; ip++; goto trap; }
#else
#define STEP_CHECK
#endif

#ifdef PPS_USE_COMPUTED_GOTO
/* computed goto は GCC/Clang の拡張なので、-Wpedantic の警告をこのファイルの残りで止める */
#pragma GCC diagnostic ignored "-Wpedantic"
#ifdef __clang__
#pragma GCC diagnostic ignored "-Winitializer-overrides"
#else
#pragma GCC diagnostic ignored "-Woverride-init"
#endif
#define CASE(name)     L_##name:
#define NEXT           do { STEP_CHECK goto *pps_dispatch[*ip++]; } while (0)
#define DISPATCH_BEGIN NEXT;
#define DISPATCH_END
#else
#define CASE(name)     case PPS_OP_##name:
#define NEXT           continue
#define DISPATCH_BEGIN STEP_CHECK switch (*ip++) {
#define DISPATCH_END   default: goto bad_op; }
#endif

/* 止める要求（pps_request_stop）：taken な後ろ向きの飛び（rel < 0）と CALL・CALLI で確かめる。
   ip はオペランドの先頭（命令の先頭は ip - 1）のうちに呼ぶこと。stop は volatile なので毎回読む */
#define STOP_CHECK(rel) do { if ((rel) < 0 && vm->stop != 0u) { goto stop_req; } } while (0)

/* トラップ：命令の先頭は ip - 1（オペランドを読んでも ip を進める前に呼ぶこと） */
#define TRAP(status) do { st = (status); goto trap; } while (0)

static pps_status pps_run(pps_vm *vm, uint32_t func, uint32_t *ret, uint32_t n_ret, uint32_t mtop, pps_task *task)
{
#ifdef PPS_USE_COMPUTED_GOTO
    static const void *const pps_dispatch[256] = {
        [0 ... 255] = &&L_BAD,
#define PPS_X_LABEL(name, code, opd, pops, pushes) [code] = &&L_##name,
        PPS_OPCODES_CORE(PPS_X_LABEL)
#ifdef PPS_ENABLE_F32
        PPS_OPCODES_F32(PPS_X_LABEL)
#endif
#undef PPS_X_LABEL
    };
#endif
    const uint8_t *const code = vm->code;
    uint32_t *const stack = vm->cfg.stack;
    uint8_t *const frames = vm->cfg.frames;
    const uint8_t *fe = pps_func_entry(vm, func);
    const uint8_t *ip = code + (task != NULL ? task->pc : pps_rd32(fe));
    uint32_t *fp = stack;
    uint32_t *sp = stack + fe[5];
    uint32_t nf = 1u; /* ホストのフレーム（pps_call が積んだ） */
    uint32_t cur = func;
    uint32_t a = 0u;
    uint32_t b2 = 0u; /* RET2 の 2 つ目の値 */
    uint32_t callee;
    const uint8_t *g;
    int has_ret = 0;
    pps_status st;
#ifdef PPS_STEP_LIMIT
    uint32_t steps = 0u;
#endif

    for (;;) {
        DISPATCH_BEGIN

        /* ---- 0x00 スタック・定数 ---- */
        CASE(NOP) {
        } NEXT;
        CASE(TRAP) {
            vm->trap_arg = ip[0];
            TRAP(PPS_E_TRAP);
        }
        CASE(DUP) {
            sp[0] = sp[-1];
            sp++;
        } NEXT;
        CASE(DROP) {
            sp--;
        } NEXT;
        CASE(SWAP) {
            a = sp[-1];
            sp[-1] = sp[-2];
            sp[-2] = a;
        } NEXT;
        CASE(PUSH_0) {
            *sp++ = 0u;
        } NEXT;
        CASE(PUSH_1) {
            *sp++ = 1u;
        } NEXT;
        CASE(PUSH_I8) {
            *sp++ = pps_sext8(ip[0]);
            ip += 1;
        } NEXT;
        CASE(PUSH_I16) {
            *sp++ = pps_sext16(pps_rd16(ip));
            ip += 2;
        } NEXT;
        CASE(PUSH_I32) {
            *sp++ = pps_rd32(ip);
            ip += 4;
        } NEXT;
        CASE(PUSH_ROM) {
            *sp++ = PPS_REF_ROM | pps_rd16(ip);
            ip += 2;
        } NEXT;

        /* ---- 0x10 ローカル・グローバル ---- */
        CASE(LDL) {
            *sp++ = fp[ip[0]];
            ip += 1;
        } NEXT;
        CASE(STL) {
            fp[ip[0]] = *--sp;
            ip += 1;
        } NEXT;
        CASE(TEEL) {
            fp[ip[0]] = sp[-1];
            ip += 1;
        } NEXT;
        CASE(LDL0) {
            *sp++ = fp[0];
        } NEXT;
        CASE(LDL1) {
            *sp++ = fp[1];
        } NEXT;
        CASE(LDL2) {
            *sp++ = fp[2];
        } NEXT;
        CASE(LDL3) {
            *sp++ = fp[3];
        } NEXT;
        CASE(INCL) {
            fp[ip[0]] += (uint32_t)pps_s8(ip[1]);
            ip += 2;
        } NEXT;
        CASE(LDG) {
            *sp++ = pps_rd32(vm->cfg.ram + (uint32_t)pps_rd16(ip) * 4u);
            ip += 2;
        } NEXT;
        CASE(STG) {
            pps_wr32(vm->cfg.ram + (uint32_t)pps_rd16(ip) * 4u, *--sp);
            ip += 2;
        } NEXT;
        CASE(GADDR) {
            *sp++ = pps_rd16(ip);
            ip += 2;
        } NEXT;
        CASE(LADDR) {
            *sp++ = mtop + pps_rd16(ip);
            ip += 2;
        } NEXT;

        /* ---- 0x20 整数演算 ---- */
        CASE(ADD) {
            sp--;
            sp[-1] += sp[0];
        } NEXT;
        CASE(SUB) {
            sp--;
            sp[-1] -= sp[0];
        } NEXT;
        CASE(MUL) {
            sp--;
            sp[-1] *= sp[0];
        } NEXT;
        CASE(DIV_S) {
            if (sp[-1] == 0u) {
                TRAP(PPS_E_DIV0);
            }
            sp--;
            sp[-1] = pps_div_s(sp[-1], sp[0]);
        } NEXT;
        CASE(DIV_U) {
            if (sp[-1] == 0u) {
                TRAP(PPS_E_DIV0);
            }
            sp--;
            sp[-1] /= sp[0];
        } NEXT;
        CASE(REM_S) {
            if (sp[-1] == 0u) {
                TRAP(PPS_E_DIV0);
            }
            sp--;
            sp[-1] = pps_rem_s(sp[-1], sp[0]);
        } NEXT;
        CASE(REM_U) {
            if (sp[-1] == 0u) {
                TRAP(PPS_E_DIV0);
            }
            sp--;
            sp[-1] %= sp[0];
        } NEXT;
        CASE(NEG) {
            sp[-1] = 0u - sp[-1];
        } NEXT;
        CASE(AND) {
            sp--;
            sp[-1] &= sp[0];
        } NEXT;
        CASE(OR) {
            sp--;
            sp[-1] |= sp[0];
        } NEXT;
        CASE(XOR) {
            sp--;
            sp[-1] ^= sp[0];
        } NEXT;
        CASE(BNOT) {
            sp[-1] = ~sp[-1];
        } NEXT;
        CASE(SHL) {
            sp--;
            sp[-1] <<= (sp[0] & 31u);
        } NEXT;
        CASE(SHR_S) {
            sp--;
            sp[-1] = pps_sar(sp[-1], sp[0]);
        } NEXT;
        CASE(SHR_U) {
            sp--;
            sp[-1] >>= (sp[0] & 31u);
        } NEXT;
        CASE(ADDI8) {
            sp[-1] += (uint32_t)pps_s8(ip[0]);
            ip += 1;
        } NEXT;

        /* ---- 0x30 比較・変換 ---- */
        CASE(EQ) {
            sp--;
            sp[-1] = sp[-1] == sp[0];
        } NEXT;
        CASE(NE) {
            sp--;
            sp[-1] = sp[-1] != sp[0];
        } NEXT;
        CASE(LT_S) {
            sp--;
            sp[-1] = PPS_SLT(sp[-1], sp[0]);
        } NEXT;
        CASE(LE_S) {
            sp--;
            sp[-1] = !PPS_SLT(sp[0], sp[-1]);
        } NEXT;
        CASE(GT_S) {
            sp--;
            sp[-1] = PPS_SLT(sp[0], sp[-1]);
        } NEXT;
        CASE(GE_S) {
            sp--;
            sp[-1] = !PPS_SLT(sp[-1], sp[0]);
        } NEXT;
        CASE(LT_U) {
            sp--;
            sp[-1] = sp[-1] < sp[0];
        } NEXT;
        CASE(LE_U) {
            sp--;
            sp[-1] = sp[-1] <= sp[0];
        } NEXT;
        CASE(GT_U) {
            sp--;
            sp[-1] = sp[-1] > sp[0];
        } NEXT;
        CASE(GE_U) {
            sp--;
            sp[-1] = sp[-1] >= sp[0];
        } NEXT;
        CASE(EQZ) {
            sp[-1] = sp[-1] == 0u;
        } NEXT;
        CASE(SEXT8) {
            sp[-1] = pps_sext8(sp[-1]);
        } NEXT;
        CASE(ZEXT8) {
            sp[-1] &= 0xFFu;
        } NEXT;
        CASE(SEXT16) {
            sp[-1] = pps_sext16(sp[-1]);
        } NEXT;
        CASE(ZEXT16) {
            sp[-1] &= 0xFFFFu;
        } NEXT;

        /* ---- 0x40 制御 ---- */
        CASE(JMP) {
            int32_t rel = pps_s16(pps_rd16(ip));
            STOP_CHECK(rel);
            ip += 2 + rel;
        } NEXT;
        CASE(JZ) {
            int32_t rel = (*--sp == 0u ? pps_s16(pps_rd16(ip)) : 0);
            STOP_CHECK(rel);
            ip += 2 + rel;
        } NEXT;
        CASE(JNZ) {
            int32_t rel = (*--sp != 0u ? pps_s16(pps_rd16(ip)) : 0);
            STOP_CHECK(rel);
            ip += 2 + rel;
        } NEXT;
        CASE(JMP_S) {
            int32_t rel = pps_s8(ip[0]);
            STOP_CHECK(rel);
            ip += 1 + rel;
        } NEXT;
        CASE(JZ_S) {
            int32_t rel = (*--sp == 0u ? pps_s8(ip[0]) : 0);
            STOP_CHECK(rel);
            ip += 1 + rel;
        } NEXT;
        CASE(JNZ_S) {
            int32_t rel = (*--sp != 0u ? pps_s8(ip[0]) : 0);
            STOP_CHECK(rel);
            ip += 1 + rel;
        } NEXT;
        CASE(TSWITCH) {
            uint32_t n = ip[0];
            const uint8_t *end = ip + 3u + 2u * n;
            const uint8_t *to;
            a = *--sp;
            to = end + pps_s16(pps_rd16(a < n ? ip + 3u + 2u * a : ip + 1));
            STOP_CHECK(to - end);
            ip = to;
        } NEXT;
        CASE(CALLI) {
            /* 関数の値：番号は実行時の値なので、範囲と型（引数・戻り値の数）をここで確かめる */
            a = *--sp;
            if (a == 0u || a >= vm->n_funcs) {
                TRAP(PPS_E_BOUNDS);
            }
            callee = a;
            g = pps_func_entry(vm, callee);
            if (g[4] != ip[0] || g[7] != ip[1] || (g[10] & 1u) != 0u) {
                TRAP(PPS_E_BOUNDS);
            }
            goto do_call; /* CALL と同じくオペランドは 2 バイト */
        }
        CASE(CALL) {
            callee = pps_rd16(ip);
            g = pps_func_entry(vm, callee);
        do_call: {
            if (vm->stop != 0u) {
                goto stop_req;
            }
            uint32_t used = (uint32_t)(sp - stack);
            uint32_t extra = (uint32_t)g[5] - g[4]; /* 引数以外のローカル */
            uint32_t fs = pps_func_frame(g);        /* フレーム領域（spec §2） */
            if (nf >= vm->cfg.max_frames ||
                extra + g[6] > (uint32_t)vm->cfg.stack_cells - used ||
                fs > mtop - vm->arena_top) {
                TRAP(PPS_E_STACK);
            }
            if (fs != 0u) {
                mtop -= fs;
                memset(vm->cfg.ram + mtop, 0, fs);
            }
            pps_push_frame(frames + nf * PPS_FRAME_SIZE, (uint32_t)(ip + 2 - code),
                          (uint32_t)(fp - stack), cur);
            nf++;
            fp = sp - g[4];
            while (extra-- != 0u) {
                *sp++ = 0u;
            }
            cur = callee;
            ip = code + pps_rd32(g);
        } } NEXT;
        CASE(CALLN) {
            const uint8_t *ne = vm->ntab + (uint32_t)ip[0] * PPS_ENTRY_SIZE;
            uint32_t r = 0u;
            sp -= ne[4];
            vm->state |= PPS_ST_IN_NATIVE;
            st = vm->cfg.native_slots[ip[0]](vm, sp, &r);
            vm->state &= (uint8_t)~PPS_ST_IN_NATIVE;
            if (st != PPS_OK) {
                TRAP(st);
            }
            if (ne[5] != 0u) {
                *sp++ = r;
            }
            ip += 1;
        } NEXT;
        CASE(YIELD) {
            /* task のローカルを退避して、pps_task_run から戻る（値スタックは空。検証器が深さ 0 を保証する） */
            uint32_t k;
            if (task == NULL) {
                TRAP(PPS_E_BADMOD);
            }
            for (k = 0; k < task->n_locals; k++) {
                task->locals[k] = fp[k];
            }
            task->pc = (uint32_t)(ip - code);
            task->state = PPS_TASK_YIELDED;
            vm->sp = 0u;
            vm->n_frames = 0u;
            return PPS_OK;
        }
        CASE(RET) {
            has_ret = 0;
            goto do_ret;
        }
        CASE(RET1) {
            a = *--sp;
            has_ret = 1;
            goto do_ret;
        }
        CASE(RET2) {
            b2 = *--sp;
            a = *--sp;
            has_ret = 2;
            goto do_ret;
        }

        /* ---- 0x50 メモリ ---- */
        CASE(LD8_U) {
            const uint8_t *p = pps_mem_r(vm, sp[-1], ip[0], 1u);
            if (p == NULL) {
                TRAP(PPS_E_MEM);
            }
            sp[-1] = p[0];
            ip += 1;
        } NEXT;
        CASE(LD8_S) {
            const uint8_t *p = pps_mem_r(vm, sp[-1], ip[0], 1u);
            if (p == NULL) {
                TRAP(PPS_E_MEM);
            }
            sp[-1] = pps_sext8(p[0]);
            ip += 1;
        } NEXT;
        CASE(LD16_U) {
            const uint8_t *p = pps_mem_r(vm, sp[-1], ip[0], 2u);
            if (p == NULL) {
                TRAP(PPS_E_MEM);
            }
            sp[-1] = pps_rd16(p);
            ip += 1;
        } NEXT;
        CASE(LD16_S) {
            const uint8_t *p = pps_mem_r(vm, sp[-1], ip[0], 2u);
            if (p == NULL) {
                TRAP(PPS_E_MEM);
            }
            sp[-1] = pps_sext16(pps_rd16(p));
            ip += 1;
        } NEXT;
        CASE(LD32) {
            const uint8_t *p = pps_mem_r(vm, sp[-1], ip[0], 4u);
            if (p == NULL) {
                TRAP(PPS_E_MEM);
            }
            sp[-1] = pps_rd32(p);
            ip += 1;
        } NEXT;
        CASE(ST8) {
            uint8_t *p = pps_mem_w(vm, sp[-2], ip[0], 1u);
            if (p == NULL) {
                TRAP(PPS_E_MEM);
            }
            p[0] = (uint8_t)sp[-1];
            sp -= 2;
            ip += 1;
        } NEXT;
        CASE(ST16) {
            uint8_t *p = pps_mem_w(vm, sp[-2], ip[0], 2u);
            if (p == NULL) {
                TRAP(PPS_E_MEM);
            }
            pps_wr16(p, sp[-1]);
            sp -= 2;
            ip += 1;
        } NEXT;
        CASE(ST32) {
            uint8_t *p = pps_mem_w(vm, sp[-2], ip[0], 4u);
            if (p == NULL) {
                TRAP(PPS_E_MEM);
            }
            pps_wr32(p, sp[-1]);
            sp -= 2;
            ip += 1;
        } NEXT;
        CASE(IDX) {
            sp--;
            sp[-1] += sp[0] * pps_rd16(ip);
            ip += 2;
        } NEXT;
        CASE(BCHK) {
            if (sp[-1] >= pps_rd16(ip)) {
                TRAP(PPS_E_BOUNDS);
            }
            ip += 2;
        } NEXT;
        CASE(BCHKV) {
            /* ( i n -- i )：スライスの添字の検査 */
            if (sp[-2] >= sp[-1]) {
                TRAP(PPS_E_BOUNDS);
            }
            sp -= 1;
        } NEXT;
        CASE(ALLOC) {
            uint32_t n = pps_align4(pps_rd16(ip));
            uint32_t top = vm->arena_top;
            if (n > mtop - top) {
                TRAP(PPS_E_OOM);
            }
            if (n != 0u) {
                memset(vm->cfg.ram + top, 0, n);
            }
            vm->arena_top = top + n;
            *sp++ = top;
            ip += 2;
        } NEXT;
        CASE(MCOPY) {
            uint32_t n = pps_rd16(ip);
            const uint8_t *s = pps_mem_r(vm, sp[-1], 0u, n);
            uint8_t *d = pps_mem_w(vm, sp[-2], 0u, n);
            if (s == NULL || d == NULL) {
                TRAP(PPS_E_MEM);
            }
            if (n != 0u) {
                memmove(d, s, n);
            }
            sp -= 2;
            ip += 2;
        } NEXT;

        /* ---- 0x80 比較＋分岐（a = sp[0]、b = sp[1]。成り立てば rel8 だけ飛ぶ） ---- */
#define BR(cond) do { int32_t rel_; sp -= 2; rel_ = (cond) ? pps_s8(ip[0]) : 0; STOP_CHECK(rel_); ip += 1 + rel_; } while (0)
        CASE(BR_EQ) {
            BR(sp[0] == sp[1]);
        } NEXT;
        CASE(BR_NE) {
            BR(sp[0] != sp[1]);
        } NEXT;
        CASE(BR_LT_S) {
            BR(PPS_SLT(sp[0], sp[1]));
        } NEXT;
        CASE(BR_LE_S) {
            BR(!PPS_SLT(sp[1], sp[0]));
        } NEXT;
        CASE(BR_GT_S) {
            BR(PPS_SLT(sp[1], sp[0]));
        } NEXT;
        CASE(BR_GE_S) {
            BR(!PPS_SLT(sp[0], sp[1]));
        } NEXT;
        CASE(BR_LT_U) {
            BR(sp[0] < sp[1]);
        } NEXT;
        CASE(BR_LE_U) {
            BR(sp[0] <= sp[1]);
        } NEXT;
        CASE(BR_GT_U) {
            BR(sp[0] > sp[1]);
        } NEXT;
        CASE(BR_GE_U) {
            BR(sp[0] >= sp[1]);
        } NEXT;
#undef BR

        /* ---- 0x90 ローカルの ref からの読み出し ---- */
        CASE(LDF32) {
            const uint8_t *p = pps_mem_r(vm, fp[ip[0]], ip[1], 4u);
            if (p == NULL) {
                TRAP(PPS_E_MEM);
            }
            *sp++ = pps_rd32(p);
            ip += 2;
        } NEXT;

#ifdef PPS_ENABLE_F32
        /* ---- 0x60 f32 ---- */
        CASE(FADD) {
            sp--;
            sp[-1] = pps_f2u(pps_u2f(sp[-1]) + pps_u2f(sp[0]));
        } NEXT;
        CASE(FSUB) {
            sp--;
            sp[-1] = pps_f2u(pps_u2f(sp[-1]) - pps_u2f(sp[0]));
        } NEXT;
        CASE(FMUL) {
            sp--;
            sp[-1] = pps_f2u(pps_u2f(sp[-1]) * pps_u2f(sp[0]));
        } NEXT;
        CASE(FDIV) {
            sp--;
            sp[-1] = pps_f2u(pps_u2f(sp[-1]) / pps_u2f(sp[0]));
        } NEXT;
        CASE(FNEG) {
            sp[-1] ^= 0x80000000u;
        } NEXT;
        CASE(FEQ) {
            sp--;
            sp[-1] = pps_u2f(sp[-1]) == pps_u2f(sp[0]);
        } NEXT;
        CASE(FLT) {
            sp--;
            sp[-1] = pps_u2f(sp[-1]) < pps_u2f(sp[0]);
        } NEXT;
        CASE(FLE) {
            sp--;
            sp[-1] = pps_u2f(sp[-1]) <= pps_u2f(sp[0]);
        } NEXT;
        CASE(I2F) {
            sp[-1] = pps_f2u(pps_i2f(sp[-1]));
        } NEXT;
        CASE(F2I) {
            sp[-1] = pps_f2i(pps_u2f(sp[-1]));
        } NEXT;
#endif

        DISPATCH_END

#ifdef PPS_USE_COMPUTED_GOTO
    L_BAD:
#else
    bad_op:
#endif
        /* 未定義 opcode。検証済みのモジュールでは起きない。 */
        TRAP(PPS_E_BADMOD);

    do_ret:
        /* RET/RET1/RET2：作業値とローカルを捨て、呼び出し元に戻る */
        sp = fp;
        nf--;
        mtop += pps_func_frame(pps_func_entry(vm, cur));
        {
            const uint8_t *fr = frames + nf * PPS_FRAME_SIZE;
            uint32_t rp = pps_rd32(fr);
            if (rp == PPS_HOST_RET) {
                /* ホストの配列の外には書かない（n_ret は配列の大きさ） */
                if (ret != NULL && has_ret >= 1 && n_ret >= 1u) {
                    ret[0] = a;
                    if (has_ret == 2 && n_ret >= 2u) {
                        ret[1] = b2;
                    }
                }
                vm->sp = 0u;
                vm->n_frames = 0u;
                if (task != NULL) {
                    task->state = PPS_TASK_DONE;
                }
                return PPS_OK;
            }
            if (has_ret != 0) {
                *sp++ = a;
                if (has_ret == 2) {
                    *sp++ = b2;
                }
            }
            ip = code + rp;
            fp = stack + pps_rd16(fr + 4);
            cur = pps_rd16(fr + 6);
        }
        NEXT;

    stop_req:
        vm->stop = 0u;
        st = PPS_E_STOPPED;
    trap:
        if (task != NULL) {
            task->state = PPS_TASK_DONE;
        }
        vm->trap_pc = (uint32_t)(ip - 1 - code);
        vm->sp = 0u;
        vm->n_frames = (uint16_t)nf; /* バックトレース用に深さを残す（spec/debug.md §2） */
        return st;
    }
}

pps_status pps_call(pps_vm *vm, uint16_t func, const uint32_t *args, uint8_t n_args,
                    uint32_t *ret, uint8_t n_ret)
{
    const uint8_t *f;
    uint32_t i, fs;

    if ((vm->state & PPS_ST_LOADED) == 0u || (vm->state & PPS_ST_IN_NATIVE) != 0u ||
        func >= vm->n_funcs) {
        return PPS_E_BADMOD;
    }
    f = pps_func_entry(vm, func);
    if (f[4] != n_args || (n_args != 0u && args == NULL) || (f[10] & 1u) != 0u) {
        return PPS_E_BADMOD;
    }
    vm->sp = 0u;
    vm->n_frames = 0u;
    /* フレーム領域は RAM 領域の末尾から（spec §2）。arena_top <= ram_size は ALLOC と pps_arena_reset が保つ */
    fs = pps_func_frame(f);
    if ((uint32_t)f[5] + f[6] > vm->cfg.stack_cells || fs > vm->cfg.ram_size - vm->arena_top) {
        vm->trap_pc = pps_rd32(f);
        return PPS_E_STACK;
    }
    if (fs != 0u) {
        memset(vm->cfg.ram + (vm->cfg.ram_size - fs), 0, fs);
    }
    for (i = 0; i < n_args; i++) {
        vm->cfg.stack[i] = args[i];
    }
    for (; i < f[5]; i++) {
        vm->cfg.stack[i] = 0u;
    }
    pps_push_frame(vm->cfg.frames, PPS_HOST_RET, 0u, func);
    return pps_run(vm, func, ret, n_ret, vm->cfg.ram_size - fs, NULL);
}

pps_status pps_task_init(pps_vm *vm, pps_task *t, uint16_t func, uint32_t *locals, uint16_t cap)
{
    const uint8_t *f;
    uint32_t i;

    if ((vm->state & PPS_ST_LOADED) == 0u || func >= vm->n_funcs || t == NULL) {
        return PPS_E_BADMOD;
    }
    f = pps_func_entry(vm, func);
    if ((f[10] & 1u) == 0u || f[5] > cap || (f[5] != 0u && locals == NULL)) {
        return PPS_E_BADMOD;
    }
    for (i = 0; i < f[5]; i++) {
        locals[i] = 0u;
    }
    t->pc = pps_rd32(f);
    t->locals = locals;
    t->cap = cap;
    t->func = func;
    t->n_locals = f[5];
    t->state = PPS_TASK_READY;
    return PPS_OK;
}

pps_status pps_task_run(pps_vm *vm, pps_task *t)
{
    const uint8_t *f;
    uint32_t i;

    if ((vm->state & PPS_ST_LOADED) == 0u || (vm->state & PPS_ST_IN_NATIVE) != 0u || t == NULL ||
        t->func >= vm->n_funcs || t->state > PPS_TASK_DONE) {
        return PPS_E_BADMOD;
    }
    if (t->state == PPS_TASK_DONE) {
        return PPS_OK;
    }
    f = pps_func_entry(vm, t->func);
    vm->sp = 0u;
    vm->n_frames = 0u;
    if ((uint32_t)f[5] + f[6] > vm->cfg.stack_cells) {
        vm->trap_pc = t->pc;
        t->state = PPS_TASK_DONE;
        return PPS_E_STACK;
    }
    for (i = 0; i < t->n_locals; i++) {
        vm->cfg.stack[i] = t->locals[i];
    }
    pps_push_frame(vm->cfg.frames, PPS_HOST_RET, 0u, t->func);
    return pps_run(vm, t->func, NULL, 0u, vm->cfg.ram_size, t);
}
