/*
 * pps_opcodes.h — バイトコード v0 の opcode 定義（唯一の正）
 *
 * X-macro 形式。VM・逆アセンブラ・検証器・テストはこの表から生成する。
 * PC側コンパイラ（C以外で書く場合）は、このファイルをパースして
 * opcode 表を生成すること（手で二重管理しない）。
 *
 *   X(name, code, operand_kind, pops, pushes)
 *     pops / pushes = -1 : 関数表・ネイティブ表・オペランドから決まる（CALL / CALLN / CALLI）
 */
#ifndef PPS_OPCODES_H
#define PPS_OPCODES_H

#include <stdint.h>

/* オペランドの種類と長さ */
typedef enum {
    PPS_OPD_NONE = 0,  /* 0B */
    PPS_OPD_U8,        /* 1B */
    PPS_OPD_I8,        /* 1B */
    PPS_OPD_U16,       /* 2B, LE */
    PPS_OPD_I16,       /* 2B, LE */
    PPS_OPD_I32,       /* 4B, LE */
    PPS_OPD_REL8,      /* 1B, 次の命令の先頭からの相対 */
    PPS_OPD_REL16,     /* 2B, 同上 */
    PPS_OPD_U8_I8,     /* 2B: INCL idx, delta */
    PPS_OPD_SWITCH,    /* 可変: u8 n, rel16 default, rel16 x n */
    PPS_OPD_U8_U8      /* 2B: LDF32 idx, off / CALLI n_args, n_ret */
} pps_operand_kind;

#define PPS_OPCODES_CORE(X)                         \
    /* 0x00 スタック・定数 */                      \
    X(NOP,      0x00, PPS_OPD_NONE,   0, 0)         \
    X(TRAP,     0x01, PPS_OPD_U8,     0, 0)         \
    X(DUP,      0x02, PPS_OPD_NONE,   1, 2)         \
    X(DROP,     0x03, PPS_OPD_NONE,   1, 0)         \
    X(SWAP,     0x04, PPS_OPD_NONE,   2, 2)         \
    X(PUSH_0,   0x08, PPS_OPD_NONE,   0, 1)         \
    X(PUSH_1,   0x09, PPS_OPD_NONE,   0, 1)         \
    X(PUSH_I8,  0x0A, PPS_OPD_I8,     0, 1)         \
    X(PUSH_I16, 0x0B, PPS_OPD_I16,    0, 1)         \
    X(PUSH_I32, 0x0C, PPS_OPD_I32,    0, 1)         \
    X(PUSH_ROM, 0x0D, PPS_OPD_U16,    0, 1)         \
    /* 0x10 ローカル・グローバル */                \
    X(LDL,      0x10, PPS_OPD_U8,     0, 1)         \
    X(STL,      0x11, PPS_OPD_U8,     1, 0)         \
    X(TEEL,     0x12, PPS_OPD_U8,     1, 1)         \
    X(LDL0,     0x13, PPS_OPD_NONE,   0, 1)         \
    X(LDL1,     0x14, PPS_OPD_NONE,   0, 1)         \
    X(LDL2,     0x15, PPS_OPD_NONE,   0, 1)         \
    X(LDL3,     0x16, PPS_OPD_NONE,   0, 1)         \
    X(INCL,     0x17, PPS_OPD_U8_I8,  0, 0)         \
    X(LDG,      0x18, PPS_OPD_U16,    0, 1)         \
    X(STG,      0x19, PPS_OPD_U16,    1, 0)         \
    X(GADDR,    0x1A, PPS_OPD_U16,    0, 1)         \
    X(LADDR,    0x1B, PPS_OPD_U16,    0, 1)         \
    /* 0x20 整数演算（32bit, wrap） */             \
    X(ADD,      0x20, PPS_OPD_NONE,   2, 1)         \
    X(SUB,      0x21, PPS_OPD_NONE,   2, 1)         \
    X(MUL,      0x22, PPS_OPD_NONE,   2, 1)         \
    X(DIV_S,    0x23, PPS_OPD_NONE,   2, 1)         \
    X(DIV_U,    0x24, PPS_OPD_NONE,   2, 1)         \
    X(REM_S,    0x25, PPS_OPD_NONE,   2, 1)         \
    X(REM_U,    0x26, PPS_OPD_NONE,   2, 1)         \
    X(NEG,      0x27, PPS_OPD_NONE,   1, 1)         \
    X(AND,      0x28, PPS_OPD_NONE,   2, 1)         \
    X(OR,       0x29, PPS_OPD_NONE,   2, 1)         \
    X(XOR,      0x2A, PPS_OPD_NONE,   2, 1)         \
    X(BNOT,     0x2B, PPS_OPD_NONE,   1, 1)         \
    X(SHL,      0x2C, PPS_OPD_NONE,   2, 1)         \
    X(SHR_S,    0x2D, PPS_OPD_NONE,   2, 1)         \
    X(SHR_U,    0x2E, PPS_OPD_NONE,   2, 1)         \
    X(ADDI8,    0x2F, PPS_OPD_I8,     1, 1)         \
    /* 0x30 比較・変換（結果は 0/1） */            \
    X(EQ,       0x30, PPS_OPD_NONE,   2, 1)         \
    X(NE,       0x31, PPS_OPD_NONE,   2, 1)         \
    X(LT_S,     0x32, PPS_OPD_NONE,   2, 1)         \
    X(LE_S,     0x33, PPS_OPD_NONE,   2, 1)         \
    X(GT_S,     0x34, PPS_OPD_NONE,   2, 1)         \
    X(GE_S,     0x35, PPS_OPD_NONE,   2, 1)         \
    X(LT_U,     0x36, PPS_OPD_NONE,   2, 1)         \
    X(LE_U,     0x37, PPS_OPD_NONE,   2, 1)         \
    X(GT_U,     0x38, PPS_OPD_NONE,   2, 1)         \
    X(GE_U,     0x39, PPS_OPD_NONE,   2, 1)         \
    X(EQZ,      0x3A, PPS_OPD_NONE,   1, 1)         \
    X(SEXT8,    0x3C, PPS_OPD_NONE,   1, 1)         \
    X(ZEXT8,    0x3D, PPS_OPD_NONE,   1, 1)         \
    X(SEXT16,   0x3E, PPS_OPD_NONE,   1, 1)         \
    X(ZEXT16,   0x3F, PPS_OPD_NONE,   1, 1)         \
    /* 0x40 制御 */                                \
    X(JMP,      0x40, PPS_OPD_REL16,  0, 0)         \
    X(JZ,       0x41, PPS_OPD_REL16,  1, 0)         \
    X(JNZ,      0x42, PPS_OPD_REL16,  1, 0)         \
    X(JMP_S,    0x43, PPS_OPD_REL8,   0, 0)         \
    X(JZ_S,     0x44, PPS_OPD_REL8,   1, 0)         \
    X(JNZ_S,    0x45, PPS_OPD_REL8,   1, 0)         \
    X(TSWITCH,  0x46, PPS_OPD_SWITCH, 1, 0)         \
    X(CALL,     0x48, PPS_OPD_U16,   -1, -1)        \
    X(CALLN,    0x49, PPS_OPD_U8,    -1, -1)        \
    X(RET,      0x4A, PPS_OPD_NONE,   0, 0)         \
    X(RET1,     0x4B, PPS_OPD_NONE,   1, 0)         \
    X(CALLI,    0x4C, PPS_OPD_U8_U8, -1, -1)        \
    X(RET2,     0x4D, PPS_OPD_NONE,   2, 0)         \
    /* 0x50 メモリ（ref + off, 毎回範囲検査） */   \
    X(LD8_U,    0x50, PPS_OPD_U8,     1, 1)         \
    X(LD8_S,    0x51, PPS_OPD_U8,     1, 1)         \
    X(LD16_U,   0x52, PPS_OPD_U8,     1, 1)         \
    X(LD16_S,   0x53, PPS_OPD_U8,     1, 1)         \
    X(LD32,     0x54, PPS_OPD_U8,     1, 1)         \
    X(ST8,      0x55, PPS_OPD_U8,     2, 0)         \
    X(ST16,     0x56, PPS_OPD_U8,     2, 0)         \
    X(ST32,     0x57, PPS_OPD_U8,     2, 0)         \
    X(IDX,      0x58, PPS_OPD_U16,    2, 1)         \
    X(BCHK,     0x59, PPS_OPD_U16,    1, 1)         \
    X(ALLOC,    0x5A, PPS_OPD_U16,    0, 1)         \
    X(MCOPY,    0x5B, PPS_OPD_U16,    2, 0)         \
    X(BCHKV,    0x5C, PPS_OPD_NONE,   2, 1)         \
    /* 0x80 比較＋分岐（成り立てば飛ぶ） */        \
    X(BR_EQ,    0x80, PPS_OPD_REL8,   2, 0)         \
    X(BR_NE,    0x81, PPS_OPD_REL8,   2, 0)         \
    X(BR_LT_S,  0x82, PPS_OPD_REL8,   2, 0)         \
    X(BR_LE_S,  0x83, PPS_OPD_REL8,   2, 0)         \
    X(BR_GT_S,  0x84, PPS_OPD_REL8,   2, 0)         \
    X(BR_GE_S,  0x85, PPS_OPD_REL8,   2, 0)         \
    X(BR_LT_U,  0x86, PPS_OPD_REL8,   2, 0)         \
    X(BR_LE_U,  0x87, PPS_OPD_REL8,   2, 0)         \
    X(BR_GT_U,  0x88, PPS_OPD_REL8,   2, 0)         \
    X(BR_GE_U,  0x89, PPS_OPD_REL8,   2, 0)         \
    /* 0x90 ローカルの ref からの読み出し */       \
    X(LDF32,    0x90, PPS_OPD_U8_U8,  0, 1)          \
    /* 0x70 タスクの切り替え（DESIGN.md §10.13 の 6）。task の関数の中だけ、深さ 0 */ \
    X(YIELD,    0x70, PPS_OPD_NONE,   0, 0)

/* PPS_ENABLE_F32 が有効なビルドでのみ実行可能 */
#define PPS_OPCODES_F32(X)                          \
    X(FADD,     0x60, PPS_OPD_NONE,   2, 1)         \
    X(FSUB,     0x61, PPS_OPD_NONE,   2, 1)         \
    X(FMUL,     0x62, PPS_OPD_NONE,   2, 1)         \
    X(FDIV,     0x63, PPS_OPD_NONE,   2, 1)         \
    X(FNEG,     0x64, PPS_OPD_NONE,   1, 1)         \
    X(FEQ,      0x65, PPS_OPD_NONE,   2, 1)         \
    X(FLT,      0x66, PPS_OPD_NONE,   2, 1)         \
    X(FLE,      0x67, PPS_OPD_NONE,   2, 1)         \
    X(I2F,      0x68, PPS_OPD_NONE,   1, 1)         \
    X(F2I,      0x69, PPS_OPD_NONE,   1, 1)

#define PPS_OPCODES_ALL(X) PPS_OPCODES_CORE(X) PPS_OPCODES_F32(X)


typedef enum {
#define PPS_X_ENUM(name, code, opd, pops, pushes) PPS_OP_##name = code,
    PPS_OPCODES_ALL(PPS_X_ENUM)
#undef PPS_X_ENUM
    PPS_OP__END
} pps_opcode;

/* トラップコード */
typedef enum {
    PPS_OK = 0,
    PPS_E_TRAP,      /* TRAP 命令（オペランドは別途 vm->trap_arg に入る） */
    PPS_E_DIV0,
    PPS_E_MEM,       /* ref 範囲外 / ROM への書き込み */
    PPS_E_BOUNDS,    /* BCHK・BCHKV 失敗 */
    PPS_E_OOM,       /* アリーナ不足 */
    PPS_E_STACK,     /* CALL 時のスタック不足 */
    PPS_E_BADMOD,    /* ロード時検証の失敗 */
    PPS_E_STOPPED    /* pps_request_stop による停止（実行時の要求。DESIGN.md §10.10） */
} pps_status;

/* オペランド長（PPS_OPD_SWITCH は可変なので 0 を返す。呼び出し側で特別扱い） */
static inline uint8_t pps_operand_len(pps_operand_kind k)
{
    switch (k) {
    case PPS_OPD_U8: case PPS_OPD_I8: case PPS_OPD_REL8:   return 1;
    case PPS_OPD_U16: case PPS_OPD_I16: case PPS_OPD_REL16:
    case PPS_OPD_U8_I8: case PPS_OPD_U8_U8:              return 2;
    case PPS_OPD_I32:                                    return 4;
    default:                                            return 0;
    }
}

#endif /* PPS_OPCODES_H */
