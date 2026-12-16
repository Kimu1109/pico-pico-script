/*
 * ts_vm.h — tinyscript VM の公開 API（docs/DESIGN.md §6）
 *
 * ホストが静的にメモリを確保できるよう、ts_vm 構造体の定義を公開している。
 * ただし ts_vm のメンバはすべて VM 内部の状態であり、ホストは直接読み書き
 * しないこと（レイアウトは予告なく変わる）。
 *
 * VM 本体は C99、標準ヘッダは <stdint.h> <stddef.h> <string.h> のみを使う。
 */
#ifndef TS_VM_H
#define TS_VM_H

#include <stddef.h>
#include <stdint.h>

#include "ts_opcodes.h" /* ts_status, ts_opcode */

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ts_vm ts_vm;

/* ネイティブ関数。args は n_args 個、戻り値があれば *ret に書く。
   TS_OK 以外を返すと VM はそのコードでトラップする。 */
typedef ts_status (*ts_native_fn)(ts_vm *vm, const uint32_t *args, uint32_t *ret);

typedef struct {
    const char  *name;       /* 登録時にハッシュを計算してもよいが、事前計算を推奨 */
    uint32_t     name_hash;  /* FNV-1a 32bit（ts_fnv1a(name)） */
    uint8_t      n_args;     /* 0〜8 */
    uint8_t      n_ret;      /* 0 か 1 */
    ts_native_fn fn;
} ts_native_def;

typedef struct {
    uint32_t     *stack;        uint16_t stack_cells;     /* 値スタック */
    uint8_t      *frames;       uint16_t max_frames;      /* 呼び出しスタック（TS_FRAME_SIZE × max_frames バイト） */
    uint8_t      *ram;          uint32_t ram_size;        /* グローバル＋アリーナ */
    const ts_native_def *natives; uint16_t n_natives;     /* ホストが提供する関数 */
    ts_native_fn *native_slots; uint16_t max_slots;       /* モジュール内番号→関数の対応表（RAM） */
    uint8_t      *verify_buf;   uint32_t verify_buf_size; /* 検証用の作業領域（TRUSTED なら NULL 可） */
} ts_config;

/* 呼び出しスタック 1 フレームのバイト数（戻り pc u32、fp u16、関数番号 u16） */
#define TS_FRAME_SIZE 8u

/* ROM 参照を示す ref の bit31 */
#define TS_REF_ROM 0x80000000u

/*
 * VM の状態。サイズ目標は 32bit ターゲットで 128B 以下（DESIGN.md §1）。
 * ホストはメンバに触れないこと。
 */
struct ts_vm {
    ts_config      cfg;          /* ts_vm_init で渡された設定のコピー */

    /* ロード済みモジュール（Flash 上を XIP で直接読む） */
    const uint8_t *mod;          /* モジュール先頭（NULL なら未ロード） */
    const uint8_t *ntab;         /* ネイティブ表（CALLN が引数・戻り値の数を読む） */
    const uint8_t *exports;      /* エクスポート表 */
    const uint8_t *funcs;        /* 関数表 */
    const uint8_t *rom;          /* 定数プール */
    const uint8_t *code;         /* コード領域 */
    uint32_t       code_size;
    uint16_t       n_funcs;
    uint16_t       n_exports;
    uint16_t       n_mod_natives;
    uint16_t       globals_size;
    uint16_t       rom_size;

    /* 実行状態 */
    uint16_t       sp;           /* 値スタックの使用セル数 */
    uint16_t       n_frames;     /* 呼び出しスタックの使用フレーム数 */
    uint8_t        state;        /* TS_ST_* のビット和 */
    uint8_t        trap_arg;     /* 直近の TRAP 命令のオペランド */
    uint32_t       arena_top;    /* アリーナの次の確保位置（RAM 領域内のオフセット） */
    uint32_t       trap_pc;      /* 直近のトラップ位置（コード領域内のオフセット） */
};

/* ts_vm.state のビット */
#define TS_ST_LOADED    0x01u    /* モジュールのロードに成功した */
#define TS_ST_IN_NATIVE 0x02u    /* ネイティブ関数の実行中（ts_call の再入検出用） */

/* 設定を検査して VM を初期化する。必須のバッファがない場合などは TS_E_BADMOD。 */
ts_status   ts_vm_init(ts_vm *vm, const ts_config *cfg);

/* 検証→ネイティブ解決→RAM を0埋め→__init 実行。
   module は ts_vm が使っている間、有効でなければならない（XIP でそのまま読む）。 */
ts_status   ts_load(ts_vm *vm, const uint8_t *module, uint32_t size);

/* エクスポート名から関数番号を引く。見つからなければ -1。 */
int32_t     ts_find_export(const ts_vm *vm, const char *name);

/* スクリプト関数を呼ぶ。n_args が関数表と一致しなければ TS_E_BADMOD。
   ネイティブ関数の中からの再入は v0 ではエラー（TS_E_BADMOD）。 */
ts_status   ts_call(ts_vm *vm, uint16_t func, const uint32_t *args, uint8_t n_args, uint32_t *ret);

/* アリーナを一括解放する。 */
void        ts_arena_reset(ts_vm *vm);

uint32_t    ts_trap_pc(const ts_vm *vm);   /* 直近のトラップ位置（コード領域内のオフセット） */
uint8_t     ts_trap_arg(const ts_vm *vm);  /* TRAP 命令のオペランド */

/* str 引数の取得。不正なら NULL。*len に長さ（NUL を含まない）を書く。 */
const char *ts_rom_str(const ts_vm *vm, uint32_t ref, uint16_t *len);

/* FNV-1a 32bit（offset basis 2166136261、prime 16777619） */
uint32_t    ts_fnv1a(const char *s);

#ifdef __cplusplus
}
#endif

#endif /* TS_VM_H */
