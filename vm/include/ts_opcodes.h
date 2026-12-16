/*
 * ts_opcodes.h — バイトコード v0 の opcode 定義（唯一の正）
 *
 * X-macro 形式。VM・逆アセンブラ・検証器・テストはこの表から生成する。
 * PC側コンパイラ（C以外で書く場合）は、このファイルをパースして
 * opcode 表を生成すること（手で二重管理しない）。
 *
 *   X(name, code, operand_kind, pops, pushes)
 *     pops / pushes = -1 : 関数表・ネイティブ表から決まる（CALL / CALLN）
 */
#ifndef TS_OPCODES_H
#define TS_OPCODES_H

#include <stdint.h>

/* オペランドの種類と長さ */
typedef enum {
    TS_OPD_NONE = 0,  /* 0B */
    TS_OPD_U8,        /* 1B */
    TS_OPD_I8,        /* 1B */
    TS_OPD_U16,       /* 2B, LE */
    TS_OPD_I16,       /* 2B, LE */
    TS_OPD_I32,       /* 4B, LE */
    TS_OPD_REL8,      /* 1B, 次の命令の先頭からの相対 */
    TS_OPD_REL16,     /* 2B, 同上 */
    TS_OPD_U8_I8,     /* 2B: INCL idx, delta */
    TS_OPD_SWITCH     /* 可変: u8 n, rel16 default, rel16 x n */
} ts_operand_kind;

#define TS_OPCODES_CORE(X)                         \
    /* 0x00 スタック・定数 */                      \
    X(NOP,      0x00, TS_OPD_NONE,   0, 0)         \
    X(TRAP,     0x01, TS_OPD_U8,     0, 0)         \
    X(DUP,      0x02, TS_OPD_NONE,   1, 2)         \
    X(DROP,     0x03, TS_OPD_NONE,   1, 0)         \
    X(SWAP,     0x04, TS_OPD_NONE,   2, 2)         \
    X(PUSH_0,   0x08, TS_OPD_NONE,   0, 1)         \
    X(PUSH_1,   0x09, TS_OPD_NONE,   0, 1)         \
    X(PUSH_I8,  0x0A, TS_OPD_I8,     0, 1)         \
    X(PUSH_I16, 0x0B, TS_OPD_I16,    0, 1)         \
    X(PUSH_I32, 0x0C, TS_OPD_I32,    0, 1)         \
    X(PUSH_ROM, 0x0D, TS_OPD_U16,    0, 1)         \
    /* 0x10 ローカル・グローバル */                \
    X(LDL,      0x10, TS_OPD_U8,     0, 1)         \
    X(STL,      0x11, TS_OPD_U8,     1, 0)         \
    X(TEEL,     0x12, TS_OPD_U8,     1, 1)         \
    X(LDL0,     0x13, TS_OPD_NONE,   0, 1)         \
    X(LDL1,     0x14, TS_OPD_NONE,   0, 1)         \
    X(LDL2,     0x15, TS_OPD_NONE,   0, 1)         \
    X(LDL3,     0x16, TS_OPD_NONE,   0, 1)         \
    X(INCL,     0x17, TS_OPD_U8_I8,  0, 0)         \
    X(LDG,      0x18, TS_OPD_U16,    0, 1)         \
    X(STG,      0x19, TS_OPD_U16,    1, 0)         \
    X(GADDR,    0x1A, TS_OPD_U16,    0, 1)         \
    /* 0x20 整数演算（32bit, wrap） */             \
    X(ADD,      0x20, TS_OPD_NONE,   2, 1)         \
    X(SUB,      0x21, TS_OPD_NONE,   2, 1)         \
    X(MUL,      0x22, TS_OPD_NONE,   2, 1)         \
    X(DIV_S,    0x23, TS_OPD_NONE,   2, 1)         \
    X(DIV_U,    0x24, TS_OPD_NONE,   2, 1)         \
    X(REM_S,    0x25, TS_OPD_NONE,   2, 1)         \
    X(REM_U,    0x26, TS_OPD_NONE,   2, 1)         \
    X(NEG,      0x27, TS_OPD_NONE,   1, 1)         \
    X(AND,      0x28, TS_OPD_NONE,   2, 1)         \
    X(OR,       0x29, TS_OPD_NONE,   2, 1)         \
    X(XOR,      0x2A, TS_OPD_NONE,   2, 1)         \
    X(BNOT,     0x2B, TS_OPD_NONE,   1, 1)         \
    X(SHL,      0x2C, TS_OPD_NONE,   2, 1)         \
    X(SHR_S,    0x2D, TS_OPD_NONE,   2, 1)         \
    X(SHR_U,    0x2E, TS_OPD_NONE,   2, 1)         \
    X(ADDI8,    0x2F, TS_OPD_I8,     1, 1)         \
    /* 0x30 比較・変換（結果は 0/1） */            \
    X(EQ,       0x30, TS_OPD_NONE,   2, 1)         \
    X(NE,       0x31, TS_OPD_NONE,   2, 1)         \
    X(LT_S,     0x32, TS_OPD_NONE,   2, 1)         \
    X(LE_S,     0x33, TS_OPD_NONE,   2, 1)         \
    X(GT_S,     0x34, TS_OPD_NONE,   2, 1)         \
    X(GE_S,     0x35, TS_OPD_NONE,   2, 1)         \
    X(LT_U,     0x36, TS_OPD_NONE,   2, 1)         \
    X(LE_U,     0x37, TS_OPD_NONE,   2, 1)         \
    X(GT_U,     0x38, TS_OPD_NONE,   2, 1)         \
    X(GE_U,     0x39, TS_OPD_NONE,   2, 1)         \
    X(EQZ,      0x3A, TS_OPD_NONE,   1, 1)         \
    X(SEXT8,    0x3C, TS_OPD_NONE,   1, 1)         \
    X(ZEXT8,    0x3D, TS_OPD_NONE,   1, 1)         \
    X(SEXT16,   0x3E, TS_OPD_NONE,   1, 1)         \
    X(ZEXT16,   0x3F, TS_OPD_NONE,   1, 1)         \
    /* 0x40 制御 */                                \
    X(JMP,      0x40, TS_OPD_REL16,  0, 0)         \
    X(JZ,       0x41, TS_OPD_REL16,  1, 0)         \
    X(JNZ,      0x42, TS_OPD_REL16,  1, 0)         \
    X(JMP_S,    0x43, TS_OPD_REL8,   0, 0)         \
    X(JZ_S,     0x44, TS_OPD_REL8,   1, 0)         \
    X(JNZ_S,    0x45, TS_OPD_REL8,   1, 0)         \
    X(TSWITCH,  0x46, TS_OPD_SWITCH, 1, 0)         \
    X(CALL,     0x48, TS_OPD_U16,   -1, -1)        \
    X(CALLN,    0x49, TS_OPD_U8,    -1, -1)        \
    X(RET,      0x4A, TS_OPD_NONE,   0, 0)         \
    X(RET1,     0x4B, TS_OPD_NONE,   1, 0)         \
    /* 0x50 メモリ（ref + off, 毎回範囲検査） */   \
    X(LD8_U,    0x50, TS_OPD_U8,     1, 1)         \
    X(LD8_S,    0x51, TS_OPD_U8,     1, 1)         \
    X(LD16_U,   0x52, TS_OPD_U8,     1, 1)         \
    X(LD16_S,   0x53, TS_OPD_U8,     1, 1)         \
    X(LD32,     0x54, TS_OPD_U8,     1, 1)         \
    X(ST8,      0x55, TS_OPD_U8,     2, 0)         \
    X(ST16,     0x56, TS_OPD_U8,     2, 0)         \
    X(ST32,     0x57, TS_OPD_U8,     2, 0)         \
    X(IDX,      0x58, TS_OPD_U16,    2, 1)         \
    X(BCHK,     0x59, TS_OPD_U16,    1, 1)         \
    X(ALLOC,    0x5A, TS_OPD_U16,    0, 1)         \
    X(MCOPY,    0x5B, TS_OPD_U16,    2, 0)

/* TS_ENABLE_F32 が有効なビルドでのみ実行可能 */
#define TS_OPCODES_F32(X)                          \
    X(FADD,     0x60, TS_OPD_NONE,   2, 1)         \
    X(FSUB,     0x61, TS_OPD_NONE,   2, 1)         \
    X(FMUL,     0x62, TS_OPD_NONE,   2, 1)         \
    X(FDIV,     0x63, TS_OPD_NONE,   2, 1)         \
    X(FNEG,     0x64, TS_OPD_NONE,   1, 1)         \
    X(FEQ,      0x65, TS_OPD_NONE,   2, 1)         \
    X(FLT,      0x66, TS_OPD_NONE,   2, 1)         \
    X(FLE,      0x67, TS_OPD_NONE,   2, 1)         \
    X(I2F,      0x68, TS_OPD_NONE,   1, 1)         \
    X(F2I,      0x69, TS_OPD_NONE,   1, 1)

#define TS_OPCODES_ALL(X) TS_OPCODES_CORE(X) TS_OPCODES_F32(X)

/* 0x70 SUSPEND は予約。v0 では未定義命令としてロード時に拒否する。 */

typedef enum {
#define TS_X_ENUM(name, code, opd, pops, pushes) TS_OP_##name = code,
    TS_OPCODES_ALL(TS_X_ENUM)
#undef TS_X_ENUM
    TS_OP__END
} ts_opcode;

/* トラップコード */
typedef enum {
    TS_OK = 0,
    TS_E_TRAP,      /* TRAP 命令（オペランドは別途 vm->trap_arg に入る） */
    TS_E_DIV0,
    TS_E_MEM,       /* ref 範囲外 / ROM への書き込み */
    TS_E_BOUNDS,    /* BCHK 失敗 */
    TS_E_OOM,       /* アリーナ不足 */
    TS_E_STACK,     /* CALL 時のスタック不足 */
    TS_E_BADMOD     /* ロード時検証の失敗 */
} ts_status;

/* オペランド長（TS_OPD_SWITCH は可変なので 0 を返す。呼び出し側で特別扱い） */
static inline uint8_t ts_operand_len(ts_operand_kind k)
{
    switch (k) {
    case TS_OPD_U8: case TS_OPD_I8: case TS_OPD_REL8:   return 1;
    case TS_OPD_U16: case TS_OPD_I16: case TS_OPD_REL16:
    case TS_OPD_U8_I8:                                  return 2;
    case TS_OPD_I32:                                    return 4;
    default:                                            return 0;
    }
}

#endif /* TS_OPCODES_H */
