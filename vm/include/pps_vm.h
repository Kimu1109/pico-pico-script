/*
 * pps_vm.h — pico-pico-script VM の公開 API（docs/DESIGN.md §6）
 *
 * ホストが静的にメモリを確保できるよう、pps_vm 構造体の定義を公開している。
 * ただし pps_vm のメンバはすべて VM 内部の状態であり、ホストは直接読み書き
 * しないこと（レイアウトは予告なく変わる）。
 *
 * VM 本体は C99、標準ヘッダは <stdint.h> <stddef.h> <string.h> のみを使う。
 */
#ifndef PPS_VM_H
#define PPS_VM_H

#include <stddef.h>
#include <stdint.h>

#include "pps_opcodes.h" /* pps_status, pps_opcode */

#ifdef __cplusplus
extern "C" {
#endif

typedef struct pps_vm pps_vm;

/* ネイティブ関数。args は n_args 個、戻り値があれば *ret に書く。
   PPS_OK 以外を返すと VM はそのコードでトラップする。 */
typedef pps_status (*pps_native_fn)(pps_vm *vm, const uint32_t *args, uint32_t *ret);

typedef struct {
    const char  *name;       /* 表示・デバッグ用。VM は使わないので NULL でよい */
    uint32_t     name_hash;  /* FNV-1a 32bit（pps_fnv1a(name)） */
    uint8_t      n_args;     /* 0〜8 */
    uint8_t      n_ret;      /* 0 か 1 */
    uint16_t     sig;        /* 型シグネチャ（spec/bytecode.md §6）。0 なら照合しない */
    pps_native_fn fn;
} pps_native_def;

typedef struct {
    uint32_t     *stack;        uint16_t stack_cells;     /* 値スタック */
    uint8_t      *frames;       uint16_t max_frames;      /* 呼び出しスタック（PPS_FRAME_SIZE × max_frames バイト） */
    uint8_t      *ram;          uint32_t ram_size;        /* グローバル＋アリーナ＋フレーム領域 */
    const pps_native_def *natives; uint16_t n_natives;     /* ホストが提供する関数 */
    pps_native_fn *native_slots; uint16_t max_slots;       /* モジュール内番号→関数の対応表（RAM） */
    uint8_t      *verify_buf;   uint32_t verify_buf_size; /* 検証用の作業領域（TRUSTED なら NULL 可） */
    uint8_t       natives_sorted; /* 1 なら natives は name_hash の狭義の昇順（ロード時に二分探索） */
} pps_config;

/* 呼び出しスタック 1 フレームのバイト数（戻り pc u32、fp u16、関数番号 u16） */
#define PPS_FRAME_SIZE 8u

/* ROM 参照を示す ref の bit31 */
#define PPS_REF_ROM 0x80000000u

/*
 * VM の状態。サイズ目標は 32bit ターゲットで 128B 以下（DESIGN.md §1）。
 * ホストはメンバに触れないこと。
 */
struct pps_vm {
    pps_config      cfg;          /* pps_vm_init で渡された設定のコピー */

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
    uint16_t       n_gexports;   /* グローバルのエクスポート表（エクスポート表の直後）の数 */
    uint16_t       n_mod_natives;
    uint32_t       globals_size;
    uint32_t       rom_size;

    /* 実行状態 */
    uint16_t       sp;           /* 値スタックの使用セル数 */
    uint16_t       n_frames;     /* 直近のトラップのときの呼び出しの深さ（トラップしていなければ 0） */
    uint8_t        state;        /* PPS_ST_* のビット和 */
    uint8_t        trap_arg;     /* 直近の TRAP 命令のオペランド */
    volatile uint8_t stop;       /* pps_request_stop が立てる印（1 バイト。ほかの値の間のすき間に入り、pps_vm は大きくならない） */
    uint32_t       arena_top;    /* アリーナの次の確保位置（RAM 領域内のオフセット） */
    uint32_t       trap_pc;      /* 直近のトラップ位置（コード領域内のオフセット） */
};

/* pps_vm.state のビット */
#define PPS_ST_LOADED    0x01u    /* モジュールのロードに成功した */
#define PPS_ST_IN_NATIVE 0x02u    /* ネイティブ関数の実行中（pps_call の再入検出用） */

/* 設定を検査して VM を初期化する。必須のバッファがない場合などは PPS_E_BADMOD。 */
pps_status   pps_vm_init(pps_vm *vm, const pps_config *cfg);

/* 検証→ネイティブ解決→RAM を0埋め→__init 実行。
   module は pps_vm が使っている間、有効でなければならない（XIP でそのまま読む）。 */
pps_status   pps_load(pps_vm *vm, const uint8_t *module, uint32_t size);

/* エクスポート名から関数番号を引く。見つからなければ -1。 */
int32_t     pps_find_export(const pps_vm *vm, const char *name);

/* スクリプト関数を呼ぶ。n_args が関数表と一致しなければ PPS_E_BADMOD。
   ret は n_ret 個のセルを受け取る配列。関数の戻り値（0〜2 セル）のうち、先頭から n_ret 個までを書き、
   残りは捨てる（ret が NULL か n_ret が 0 なら書かない）。
   ネイティブ関数の中からの再入は v0 ではエラー（PPS_E_BADMOD）。 */
pps_status   pps_call(pps_vm *vm, uint16_t func, const uint32_t *args, uint8_t n_args,
                      uint32_t *ret, uint8_t n_ret);

/* アリーナを一括解放する。 */
void        pps_arena_reset(pps_vm *vm);

uint32_t    pps_trap_pc(const pps_vm *vm);   /* 直近のトラップ位置（コード領域内のオフセット） */
uint8_t     pps_trap_arg(const pps_vm *vm);  /* TRAP 命令のオペランド */
/* バックトレース（spec/debug.md §2）。次の pps_call・pps_load まで有効 */
#define PPS_NO_PC 0xFFFFFFFFu
uint16_t    pps_trap_depth(const pps_vm *vm);                     /* 直近のトラップのときに動いていた関数の数 */
uint32_t    pps_trap_caller_pc(const pps_vm *vm, uint16_t level); /* level 段上の CALL/CALLI の pc。範囲外は PPS_NO_PC */

/* ref から len バイトを読める位置。範囲外なら NULL。ROM も可（ネイティブ関数のスライス・str の引数） */
const uint8_t *pps_mem_ro(const pps_vm *vm, uint32_t ref, uint32_t len);

/* ref から len バイトを書ける位置。範囲外か ROM なら NULL */
uint8_t       *pps_mem_rw(pps_vm *vm, uint32_t ref, uint32_t len);

/* export var を名前で引く。見つからなければ -1、見つかれば RAM 領域内の位置。size が NULL でなければ *size にバイト数 */
int32_t        pps_find_global(const pps_vm *vm, const char *name, uint32_t *size);

/* RAM 領域内の位置 → ポインタ（範囲外なら NULL）。pps_call の実行中は、ネイティブ関数の中からだけ触ってよい */
uint8_t       *pps_global_ptr(pps_vm *vm, int32_t off, uint32_t size);

/*
 * 止める要求（DESIGN.md §10.10）。実行中のスクリプトを、次の「後ろへの分岐」か CALL・CALLI で
 * PPS_E_STOPPED のトラップとして止める。pps_call の実行中の外から（割り込み・シグナルハンドラ・
 * ほかのタスクから）呼んでよい。印は 1 バイトの volatile で、ロックはしない（呼び出し側が
 * 割り込み安全な関数だけを使うなら、ハンドラから呼べる）。pps_call の外で出した要求は残り、
 * 次の pps_call の最初の確かめる地点で止まる。止まったとき・pps_vm_init・pps_load で消える。
 * ネイティブ関数の中では止まらない。待つネイティブ関数は pps_stop_requested を見て早めに戻ること。
 */
void        pps_request_stop(pps_vm *vm);
int         pps_stop_requested(const pps_vm *vm);  /* 要求が出ていて、まだ止まっていなければ 1 */

/* FNV-1a 32bit（offset basis 2166136261、prime 16777619） */
uint32_t    pps_fnv1a(const char *s);

/* ---- タスク（DESIGN.md §10.13 の 6）：`task` 宣言の関数を、yield ごとに切り替えて動かす ----
 * 値スタック・呼び出しスタックはタスクで共有する（yield の時点で値スタックは空）。タスクが持つのは、
 * 再開の位置とローカル変数だけで、ローカルの置き場（n_locals セル以上）はホストが静的に渡す。 */
#define PPS_TASK_READY   0u  /* 起動した。まだ走っていない */
#define PPS_TASK_YIELDED 1u  /* yield で止まっている */
#define PPS_TASK_DONE    2u  /* 戻った、またはトラップで止まった（もう走らない） */

typedef struct {
    uint32_t  pc;        /* 再開の位置（コード領域内のオフセット） */
    uint32_t *locals;    /* ローカル変数の置き場（ホストが渡す） */
    uint16_t  cap;       /* locals のセル数 */
    uint16_t  func;
    uint8_t   state;     /* PPS_TASK_* */
    uint8_t   n_locals;
} pps_task;

/* func（task の関数）を起動できる状態にする。func が task でなければ、cap が足りなければ PPS_E_BADMOD */
pps_status  pps_task_init(pps_vm *vm, pps_task *t, uint16_t func, uint32_t *locals, uint16_t cap);
/* 次の yield か戻りまで進める。PPS_OK のとき t->state で、止まったか終わったかが分かる。
 * トラップなら pps_call と同じコードを返し（pps_trap_pc などが使える）、t->state は DONE になる */
pps_status  pps_task_run(pps_vm *vm, pps_task *t);

#ifdef __cplusplus
}
#endif

#endif /* PPS_VM_H */
