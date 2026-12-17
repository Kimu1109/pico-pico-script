# pico-pico-script 設計書 v0

マイコン向けの、Luaより軽い（Flash・RAM・実行速度で勝る）組み込みスクリプト言語です。
言語名は pico-pico-script です。C の接頭辞は `pps_`/`PPS_`、ソースの拡張子は `.pico`、モジュールは `.ppb`（magic `"PPB0"`）、アセンブリは `.ppsa` です（§9）。

- バイトコードの詳細仕様：[`spec/bytecode.md`](../spec/bytecode.md)
- opcode 定義（唯一の正）：[`vm/include/pps_opcodes.h`](../vm/include/pps_opcodes.h)

## 1. 目標と非目標

### 目標

| 項目 | 目標値 | 測定条件 |
| --- | --- | --- |
| VM の Flash 使用量 | 16KB 以下（検証器込み、f32 なし） | Cortex-M33、`arm-none-eabi-gcc -Os` |
| VM の固定 RAM | `pps_vm` 構造体 128B 以下＋ホストが渡すバッファのみ | 同上 |
| 実行中の動的確保 | なし（VM 内で `malloc` を使わない） | — |
| 停止時間 | GC なし。1命令の実行時間は `MCOPY` と `ALLOC`（サイズに比例）以外は定数 | — |
| 安全性 | 検証を通ったモジュールは、どう動いてもホストのメモリを壊さない | 検証器とローダをファジングで確認 |
| 主なターゲット | RP2350（Pico 2 W, NuttX）。Cortex-M0+ でも動くこと | — |

### 非目標（v0 ではやらない）

- デバイス上でのコンパイル、`eval`、REPL
- 動的型、ハッシュテーブル、クロージャ、GC
- 64bit 整数、文字列の連結や加工（文字列リテラルはネイティブ関数に渡すだけ）
- ポインタ型とヒープ確保（`ALLOC` 命令は VM に実装するが、v0 コンパイラは出力しない）
- 例外処理、コルーチン（`SUSPEND` は予約のみ）

## 2. 全体構成

```
 PC                                          マイコン
┌──────────────────────────────┐            ┌─────────────────────────────┐
│ ppsc（コンパイラ）              │  .ppb      │ ホストのファームウェア         │
│  lexer → parser → typecheck   │ ────────▶ │  pps_load()  ─ 検証・__init     │
│  → codegen → .ppb             │ (Flash に  │  pps_call()  ─ インタプリタ     │
│ ppsasm（アセンブラ, テスト用）   │  書き込む)  │  ネイティブ関数（GPIO など）   │
│ ppsdis（逆アセンブラ）          │            └─────────────────────────────┘
└──────────────────────────────┘
```

- **コンパイラ（`ppsc`）**はPCで動きます。ソース（`.pico`）からモジュール（`.ppb`）を出力します。
- **VM** は依存なしの C99 です。`vm/port/posix` でPC上のテストを、`vm/port/nuttx` で実機を動かします。
- **アセンブラ（`ppsasm`）**は、コンパイラが完成する前から VM をテストするための道具です。テキストのアセンブリから `.ppb` を作ります。
- ソースの拡張子は `.pico` にします（`.pps` は PowerPoint のスライドショーと衝突するため）。

## 3. ディレクトリ構成

```
pico-pico-script/
├── CLAUDE.md                 # Claude Code 向けの作業ルール
├── docs/
│   └── DESIGN.md             # この文書
├── spec/
│   ├── bytecode.md           # バイトコード仕様（唯一の正）
│   └── grammar.ebnf          # 文法（§4 から起こす）
├── vm/                       # デバイス側。C99、標準ライブラリは <stdint.h> <stddef.h> <string.h> のみ
│   ├── include/
│   │   ├── pps_opcodes.h      # opcode 定義（X-macro、唯一の正）
│   │   ├── pps_vm.h           # 公開 API（§6）
│   │   ├── pps_bind.h         # バインド用の変換ヘルパー（C99、§6.1）
│   │   └── pps_bind.hpp       # C++ のバインド（C++17、ヘッダのみ、§6.1）
│   ├── src/
│   │   ├── interp.c          # ディスパッチループ
│   │   ├── loader.c          # ヘッダ解析・ネイティブ解決・__init 実行
│   │   ├── verify.c          # ロード時検証（PPS_TRUSTED_BYTECODE で無効化）
│   │   └── mem.c             # ref の範囲検査・アリーナ
│   ├── port/
│   │   ├── posix/            # PC 上のテスト用ホスト（pps_run コマンド）
│   │   └── nuttx/            # NuttX アプリとしてのポート（NSH のコマンド pps、README.md）
│   └── CMakeLists.txt
├── Cargo.toml                # Rust の workspace（tools と compiler）
├── compiler/                 # PC 側。Rust（Cargo クレート ppsc、§9。詳細は compiler/README.md）
│   └── src/
│       ├── lexer.rs
│       ├── parser.rs         # AST を作る（文法は spec/grammar.ebnf）
│       ├── compile.rs        # 名前解決・型付け・レイアウト計算・コード生成・モジュールの組み立て
│       ├── types.rs          # 型と定数畳み込み
│       ├── emit.rs           # 命令列・ラベル・ジャンプの短縮（max_stack と .ppb の書き出しは tools と共有）
│       └── bin/              # ppsctest（テストランナー）、ppsbind（C のバインド生成器、§6.1）
├── bind/
│   └── rust/                 # Rust のバインド（クレート pps-native、no_std、§6.1）
├── tools/                    # Rust クレート ppstools（構文は tools/README.md）
│   ├── build.rs              # pps_opcodes.h から opcode 表を生成
│   └── src/
│       ├── lib.rs            # opcode 表・.ppb の読み書き・max_stack 計算（コンパイラと共有）
│       └── bin/              # ppsasm（アセンブラ）、ppsdis（逆アセンブラ）、ppstest（VM テストのランナー）
├── tests/
│   ├── vm/                   # .ppsa（アセンブリ）→ 実行結果
│   ├── compiler/             # .pico → 期待する逆アセンブル結果（ゴールデン）
│   ├── e2e/                  # .pico → コンパイル → posix VM で実行 → 期待出力
│   └── fuzz/                 # ローダ・検証器のファジング
└── bench/                    # VM の大きさの記録（P4）と Lua との比較（P5）
```

## 4. 言語仕様 v0

### 4.1 字句

- 識別子：`[A-Za-z_][A-Za-z0-9_]*`
- コメント：`// 行末まで`、`/* ... */`（入れ子なし）
- 整数リテラル：`123`、`0x7F`、`0b1010`。`_` で区切れる（`1_000_000`）
- 浮動小数リテラル：`1.0`、`2.5e-3`（f32 有効時のみ。整数部と小数部の両方が必須）
- 文字列リテラル：`"..."`。エスケープは `\n \t \r \\ \" \0 \xHH`
- 予約語：`const var fn struct extern export if else while loop break continue return true false as`
- **文の区切り**は改行です（`;` も使えます）。ただし `(` `[` の内側の改行と、二項演算子・`,`・`=` 系の代入演算子で終わる行の後の改行は無視します。これで `x = a` の次の行が `-b` で始まっても、別の文として扱われます。

### 4.2 型

| 型 | サイズ（メモリ上） | 備考 |
| --- | --- | --- |
| `bool` | 1B | 値は0か1 |
| `i8` `u8` | 1B | |
| `i16` `u16` | 2B | |
| `i32` `u32` | 4B | |
| `f32` | 4B | `PPS_ENABLE_F32` 有効時のみ |
| `str` | 4B（ROM ref） | 文字列リテラルの型。ネイティブ関数の引数にだけ使える |
| `[T; N]` | size(T)×N | N はコンパイル時定数。N >= 1 |
| `struct S` | 下記 | |

- **暗黙の型変換はありません**。変換は `as` で明示します（`x as u8` は切り詰め、`b as i32` は拡張）。`bool` との相互変換は `as` でも不可で、比較で作ります。
  - **f32 → 整数**は、`F2I` で i32 に飽和変換（範囲外は i32 の最小・最大値、NaN は0）してから、狭い型へは切り詰めます。したがって `f as u32` も i32 の範囲で飽和します。**u32 → f32** は値どおりに変換します（2^31 以上も正しく丸める）。
- **整数リテラル**は文脈の型になります。文脈がなければ `i32` です。型の範囲外ならコンパイルエラーです。
  - 型を省略した整数の `const`（`const N = 10`）も、リテラルと同じく型の付いていない定数で、使う場所の型になります。
  - 型の付いていない定数どうしの式は精度を落とさずに計算し、最後に文脈の型の範囲に収まるかを確かめます（`var x: u8 = 200 + 100` はエラー）。型の付いた値どうしの演算は、実行時と同じくその型の幅でラップします。
- **構造体レイアウト**：フィールドは宣言順に並べ、各フィールドを自分のサイズの境界（1/2/4、配列・構造体は要素の最大境界）に揃えます。構造体全体の境界は最大のフィールド境界で、サイズはその倍数に切り上げます。
- **配列と構造体**は v0 では**グローバル変数にしか置けません**。ローカル変数、引数、戻り値にはできません。
  - 同じ型の配列・構造体のグローバル変数どうしは、丸ごと代入できます（`a = b`、`sensors[0] = sensors[1]`。`MCOPY` を使う）。

### 4.3 宣言（トップレベル）

```
const LED: u8 = 25                 // コンパイル時定数。使用箇所に埋め込む（型は省略可）
var count: i32                     // グローバル変数（0 で初期化）
var limit: i32 = LED as i32 * 4    // 初期化式は関数0（__init）で実行
struct Sensor { pin: u8, last: i16 }
var sensors: [Sensor; 4]

extern fn gpio_write(pin: u8, on: bool)      // ネイティブ関数。引数は最大8、戻り値は0か1
extern fn millis() -> u32
export fn on_tick() { ... }                  // ホストから pps_find_export("on_tick") で呼べる
fn helper(a: i32, b: i32) -> i32 { ... }     // 内部関数
```

- 名前はモジュール内で一意です。宣言の順序は自由です（前方参照可）。
- `const` の初期化式は、整数・bool・f32 の定数式に限ります（他の `const` は参照できます）。
- 引数とローカル変数の合計は最大255、引数は最大255です。
- 再帰呼び出しは許可します（深さは実行時の `PPS_E_STACK` で制限されます）。

### 4.4 文

```
var x: i32 = 0            // ローカル変数（型か初期化式のどちらかが必須。初期化なしは0）
x = expr
x += expr                 // += -= *= /= %= &= |= ^= <<= >>=
sensors[i].last = v       // 配列要素・フィールドへの代入
f(a, b)                   // 呼び出し（戻り値は捨てる）
if cond { } else if cond { } else { }
while cond { }
loop { }                  // 無限ループ。break で抜ける
break
continue
return / return expr
```

- 条件式は `bool` 型でなければなりません（整数を条件にするのはエラー）。
- ブロックは `{ }` で、新しいスコープを作ります。内側での同名の再宣言（シャドーイング）はエラーにします。ローカル変数と引数は、トップレベルの名前（グローバル変数・定数・関数・構造体）とも同じ名前にできません。
- 値を返す関数で、すべての経路が `return` で終わらない場合はコンパイルエラーです。

### 4.5 式と演算子（優先順位の高い順）

| 優先 | 演算子 | 結合 | 備考 |
| --- | --- | --- | --- |
| 1 | `f(...)` `a[i]` `s.f` | 左 | 配列添字は `BCHK` で検査（定数で範囲内と分かれば省略可） |
| 2 | 単項 `-` `!` `~` | 右 | `!` は bool のみ、`~` は整数のみ |
| 3 | `as` | 左 | |
| 4 | `*` `/` `%` | 左 | |
| 5 | `+` `-` | 左 | |
| 6 | `<<` `>>` | 左 | 右辺は左辺と同じ型。`>>` は符号付き型なら算術シフト |
| 7 | `&` | 左 | |
| 8 | `^` | 左 | |
| 9 | `\|` | 左 | |
| 10 | `==` `!=` `<` `<=` `>` `>=` | なし | `a < b < c` はエラー |
| 11 | `&&` | 左 | 短絡評価 |
| 12 | `\|\|` | 左 | 短絡評価 |

- 二項演算の両辺は同じ型でなければなりません。結果も同じ型です（比較は `bool`）。
- 狭い整数型（`i8` `u8` `i16` `u16`）の演算結果は、その型の幅でラップします。コンパイラは演算の後に `SEXT*`/`ZEXT*` を出力し、spec/bytecode.md §1 の「狭い整数型の不変条件」を保ちます。
- 符号付き・符号なしの命令（`DIV_S`/`DIV_U` など）は型で選びます。
- `f32` の `>` `>=` `!=` は、`SWAP`＋`FLT`/`FLE` や `FEQ`＋`EQZ` で作ります。
- 評価順は左から右です。

### 4.6 メモリ配置（コンパイラが決めるもの）

- **グローバル**：スカラーのグローバル（`bool`・整数・`f32`）は、宣言順にセル番号0から1つずつ割り当て、`LDG`/`STG` でアクセスします。メモリ上は1セル（4B）を使い、値はスタック上と同じ形（拡張済み）で格納します。集約型（配列・構造体）はその後ろに4バイト境界で並べ、`GADDR` と `LD*`/`ST*` でアクセスします。
- **ローカル**：引数がローカル0から、その後に宣言順でローカル変数を割り当てます。スコープを抜けたローカルの番号は再利用してかまいません。
- **隠れローカル**：コンパイラは、ローカル変数を添字にした配列の要素の番地（`a[i]` の `GADDR`・`BCHK`・`IDX` の結果）を、名前のないローカルに残して使い回してよい（同じ番地を2回以上使うときだけ）。添字のローカルに書くか、分岐が合流してどれかの経路で使えないとき、ループの先頭に戻るときは使わない。範囲外の添字は最初の読み書きで `PPS_E_BOUNDS` になるので、トラップの起きる文は変わりません。隠れローカルもローカルの最大数（255）に数え、足りなければ使い回しません。
- **フィールドアクセス**：基準アドレス＋オフセットが255以下なら `LD*`/`ST*` の u8 オフセットに入れ、超える場合は `GADDR` に足し込みます。
- **文字列リテラル**：同じ内容は定数プールで1つにまとめます。

## 5. コンパイラ設計

1. **字句解析**：位置情報（ファイル・行・列）付きのトークン列を作ります。
2. **構文解析**：再帰下降で AST を作ります（式は優先順位クライミング）。
3. **意味解析**：トップレベルの名前を集めてから本体を解析します（前方参照のため）。名前解決、型付け、`const` の評価、構造体レイアウトの計算、グローバルの配置を行います。
4. **コード生成**：AST を直接たどってスタックコードを出力します。ジャンプは仮のラベルで出力し、最後に解決します。`rel8` で届くものは `*_S` 版にします（届かなければ `rel16`、サイズが変わるので収束するまで繰り返す）。スーパー命令（`LDL0`〜`LDL3`、`PUSH_0`/`PUSH_1`、`INCL`、`ADDI8`、比較＋分岐 `BR_*`、`LDF32`）はこの段階で選びます。`BR_*` は rel8 しかないので、届かなければ比較命令＋`JNZ` にします。
5. **max_stack の計算**：生成したコードを検証器と同じ規則で抽象実行して求めます。
6. **モジュール出力**：spec/bytecode.md §6 の形式で書き出します。`--disasm` オプションで逆アセンブル結果も出せるようにします。

入力ファイルは複数指定できます（`ppsc main.pico gpio.pico -o out.ppb`）。すべてのファイルの宣言を1つのモジュールの名前空間にまとめて扱い（宣言の順序はファイルの指定順）、`import` 文は設けません。`extern fn` の宣言ファイル（§6.1）を複数のスクリプトで共有するためです。

エラーメッセージは `file:line:col: error: ...` の形式とし、最初のエラーで止めてかまいません（v0）。

v0 ではコード上の最適化（共通部分式の除去など）はしません。定数畳み込みと `BCHK` の省略（添字が定数の場合）だけを行います。

## 6. VM の C API（`vm/include/pps_vm.h`）

ホストが静的にメモリを確保できるよう、`pps_vm` 構造体の定義はヘッダで公開します。

```c
typedef struct pps_vm pps_vm;

/* ネイティブ関数。args は n_args 個、戻り値があれば *ret に書く。
   PPS_OK 以外を返すと VM はそのコードでトラップする。 */
typedef pps_status (*pps_native_fn)(pps_vm *vm, const uint32_t *args, uint32_t *ret);

typedef struct {
    const char  *name;       /* 表示・デバッグ用。VM は使わないので NULL でよい（生成した表は NULL） */
    uint32_t     name_hash;  /* FNV-1a 32bit */
    uint8_t      n_args;
    uint8_t      n_ret;
    uint16_t     sig;        /* 型シグネチャ（spec/bytecode.md §6）。0 なら照合しない */
    pps_native_fn fn;
} pps_native_def;            /* 32bit ターゲットで 16B（sig は既存のすき間に入る） */

typedef struct {
    uint32_t     *stack;        uint16_t stack_cells;   /* 値スタック */
    uint8_t      *frames;       uint16_t max_frames;    /* 呼び出しスタック（8B × max_frames） */
    uint8_t      *ram;          uint32_t ram_size;      /* グローバル＋アリーナ */
    const pps_native_def *natives; uint16_t n_natives;   /* ホストが提供する関数 */
    pps_native_fn *native_slots; uint16_t max_slots;     /* モジュール内番号→関数の対応表（RAM） */
    uint8_t      *verify_buf;   uint32_t verify_buf_size; /* 検証用の作業領域（TRUSTED なら NULL 可） */
    uint8_t       natives_sorted; /* 1 なら natives は name_hash の昇順（ロード時に二分探索）。§6.1 */
} pps_config;

pps_status   pps_vm_init(pps_vm *vm, const pps_config *cfg);
pps_status   pps_load(pps_vm *vm, const uint8_t *module, uint32_t size); /* 検証→ネイティブ解決→RAM を0埋め→__init 実行 */
int32_t     pps_find_export(const pps_vm *vm, const char *name);      /* 見つからなければ -1 */
pps_status   pps_call(pps_vm *vm, uint16_t func, const uint32_t *args, uint8_t n_args, uint32_t *ret);
void        pps_arena_reset(pps_vm *vm);
uint32_t    pps_trap_pc(const pps_vm *vm);   /* 直近のトラップ位置（コード領域内のオフセット） */
uint8_t     pps_trap_arg(const pps_vm *vm);  /* TRAP 命令のオペランド */
const char *pps_rom_str(const pps_vm *vm, uint32_t ref, uint16_t *len); /* str 引数の取得。不正なら NULL */
uint32_t    pps_fnv1a(const char *s);
```

- `natives_sorted` が 1 のとき、`pps_vm_init` は表が name_hash の狭義の昇順になっていることを確かめ（O(n)）、なっていなければ `PPS_E_BADMOD` を返します。0 のときは今までどおり線形探索です。

- `pps_call` は、`n_args` が関数表と一致しない場合に `PPS_E_BADMOD` を返します。
- `pps_call` はネイティブ関数の中から再入しないものとします（v0 では検出してエラーにする）。
- モジュールのバイト列は、`pps_vm` が使っている間は有効でなければなりません（XIP でそのまま読むため）。

### 6.1 ネイティブ関数のバインド

C・C++・Rust の関数をスクリプトから呼べるようにする仕組みです。**VM 側の呼び出し規約（`pps_native_fn`）は変えず、
その形のラッパー（サンク）を人が書かずに、言語ごとにコンパイル時に自動生成します。**

- **関数ポインタを型を偽ってキャストして直接呼ぶ方式は採りません。** 型の違う関数ポインタ経由の呼び出しは C の未定義動作だからです（§7）。
- サンクは元の関数と同じ翻訳単位に生成するので、コンパイラが元の関数をサンクの中に展開できます。呼び出しの費用は `CALLN` の間接呼び出し1回と型変換だけで、型変換はほぼ命令を使いません（スタック上の狭い整数型は拡張済みで、ネイティブの戻り値の再拡張はスクリプト側のコンパイラが行うため）。
- 1関数あたりの費用の目安：Flash は登録表 16B＋サンク（数〜20B 程度。元の関数が展開されれば実質それだけ）。RAM はモジュールが使う関数1つにつき 4B（`native_slots`）だけで、生成した表は Flash 上の定数です。
- 名前ハッシュと型シグネチャ（`sig`）はコンパイル時に計算します。`name` は NULL にし、文字列を Flash に置きません。
- 生成した登録表は name_hash の昇順に並べ、`natives_sorted = 1` でロード時の探索を二分探索にします。
- 型の取り違え（スクリプト側の `extern fn f(x: u8)` とホスト側の `f(int32_t)` など）は、ネイティブ表の `sig` の照合でロード時に `PPS_E_BADMOD` として検出します（spec/bytecode.md §6 手順2）。

#### 引数・戻り値の型の対応

| スクリプトの型 | C | C++ | Rust | サンクでの変換 |
| --- | --- | --- | --- | --- |
| `bool` | `bool` | `bool` | `bool` | `args[i] != 0` |
| `i8` `i16` `i32` | `int8_t` `int16_t` `int32_t` | 同左 | `i8` `i16` `i32` | 拡張済みの値を符号付きに（実装定義の変換を避けるヘルパーを使う） |
| `u8` `u16` `u32` | `uint8_t` `uint16_t` `uint32_t` | 同左 | `u8` `u16` `u32` | そのまま切り詰め |
| `f32` | `float` | `float` | `f32` | ビット列を `memcpy` / `from_bits` |
| `str`（引数のみ） | `const char *` | `const char *` | `PpsStr`（`&[u8]` を返す） | `pps_rom_str` で取り出す。不正な ref なら `PPS_E_MEM` を返す。NUL 終端つき |

戻り値は `void` か上の型のどれか1つ（`str` を除く）です。サンクが `PPS_OK` 以外を返す手段として、関数が
`pps_status` を返す形（戻り値なし）も使えます。C++・Rust のオブジェクトは、生のポインタをスクリプトに渡さず、
ホスト側の表を引く整数のハンドル（`u32`）で扱います。

#### C++：ヘッダ `vm/include/pps_bind.hpp`（C++17、ヘッダのみ）

関数の型からテンプレートでサンクを作り、name_hash と sig を `constexpr` で計算します。道具は要りません。

```cpp
#include "pps_bind.hpp"
static constexpr auto natives = pps::sorted({     // constexpr で name_hash 順に並べる
    PPS_BIND(gpio_write),                          // void gpio_write(uint8_t, bool)
    PPS_BIND(millis),                              // uint32_t millis()
    PPS_BIND_AS("led_set", Led::set),              // 静的メンバ関数・キャプチャなしラムダも可
});
// cfg.natives = natives.data(); cfg.n_natives = natives.size(); cfg.natives_sorted = 1;
```

#### Rust：クレート `pps-native`（`bind/rust/`、`no_std`）

`macro_rules!` で `extern "C"` のサンクと、Flash に置く `static` の登録表を作ります。ハッシュと sig は `const fn` で計算し、表は並べ替え済みにします。
VM の型（`pps_vm`・`pps_native_def` など）は `#[repr(C)]` で写したものをこのクレートが持ちます。

```rust
pps_native::natives! {
    pub static NATIVES = [
        gpio_write(pin: u8, on: bool)  => hal::gpio_write,
        millis() -> u32                => hal::millis,
    ];
}
```

#### C：生成器 `ppsbind`（PC 側、Rust。`compiler/` のパーサを使う）

C のプリプロセッサでは文字列のハッシュを定数にできないので、スクリプト用の `extern fn` 宣言ファイルを入力にして
グルーコードを生成します。宣言ファイルはスクリプトのコンパイルにもそのまま使います（§5 の複数入力）。

```
// gpio.pico
// ppsbind-include: "hal_gpio.h"
extern fn gpio_write(pin: u8, on: bool)   // ppsbind: hal_gpio_set
extern fn millis() -> u32
```

`ppsbind gpio.pico -o gpio_bind.c --table gpio_natives` で、サンク（`static` 関数）と、並べ替え済みの
`const pps_native_def gpio_natives[]` および個数の定数を出力します。`// ppsbind: NAME` で C 側の関数名を変えられます（省略時は同じ名前）。
戻り値のない関数を `pps_status` を返す C の関数に結ぶときは `// ppsbind: -> pps_status`（名前と併せて `// ppsbind: NAME -> pps_status`）と書きます。
C のサンクの型変換には、共通のヘッダ `vm/include/pps_bind.h`（C99、`static inline` の変換ヘルパー）を使います。C++ ヘッダもこれを使います。

#### 入れないもの（v1 候補、§9）

- スライス型 `[u8]`（ネイティブの引数に配列を ref＋長さで渡す）と、範囲検査つきの `pps_mem(vm, ref, len)`
- 番号固定モード（ホストとモジュールでネイティブ番号を揃え、`native_slots` とロード時の探索をなくす）

## 7. 実装上の制約（VM）

- C99。`-std=c99 -Wall -Wextra -Wpedantic -Werror` で警告なしにビルドできること。
- `malloc`、`printf`、浮動小数の libm 関数を VM 本体で使わないこと（f32 演算は C の `float` 演算子のみ）。
- 符号付き整数のオーバーフロー、範囲外シフト、非整列アクセス、厳密別名規則違反を書かないこと。整数演算は `uint32_t` で行い、メモリの読み書きはバイト単位で組み立てます。
- ディスパッチは、GCC/Clang では computed goto（`PPS_USE_COMPUTED_GOTO`）、それ以外では `switch` を使います。両方をテストします。
- opcode の番号、名前、オペランドの種類は、`pps_opcodes.h` の X-macro から生成します。手で書いた表をほかに作らないこと。
- ビルドフラグ：`PPS_ENABLE_F32`、`PPS_TRUSTED_BYTECODE`、`PPS_USE_COMPUTED_GOTO`。

## 8. 実装フェーズと完了条件

| フェーズ | 内容 | 完了条件 |
| --- | --- | --- |
| P0 | リポジトリの骨格、CMake、`pps_vm.h`、posix ポート | `cmake --build` と `ctest` が空のテストで通る |
| P1 | インタプリタとローダ（TRUSTED モード）、`ppsasm`、`ppsdis` | 全 opcode について、`tests/vm/` に正常系とトラップ系のテストがある。f32 あり／なし、computed goto あり／なしの4構成で通る |
| P2 | 検証器 | spec/bytecode.md §6 の検証項目ごとに、拒否されるべきモジュールのテストがある。ローダと検証器を libFuzzer（または AFL++）で30分以上回してクラッシュなし。ASan と UBSan を有効にして全テストが通る |
| P3 | コンパイラ | §4 の全構文に `tests/compiler/` のゴールデンテストと `tests/e2e/` の実行テストがある。型エラーの代表例（20個以上）がエラーになるテストがある |
| P3b | ネイティブ関数のバインド（§6.1）と複数入力（§5） | C（`ppsbind`）・C++（`pps_bind.hpp`）・Rust（`pps-native`）のそれぞれでバインドした関数を、e2e テストから呼ぶテストがある（全型の引数・戻り値を含む）。sig の不一致がロード時に `PPS_E_BADMOD` になる VM テストと、`natives_sorted` で並んでいない表が `pps_vm_init` で拒否されるテストがある。複数入力のコンパイルのテストがある。バインド1関数あたりの Flash 使用量を ARM 向けビルドで測り、`bind/README.md` に記録 |
| P4 | NuttX ポート（RP2350） | 実機で e2e テストの一部が動く。VM の Flash・RAM 使用量を測り、§1 の目標と比べた結果を `bench/README.md` に記録 |
| P5 | Lua との比較 | 同じ処理（ループ、構造体配列の更新、ネイティブ呼び出し）のコードサイズ・実行時間・RAM を Lua 5.4 と比べて記録 |
| P6 | 高速化 | RP2350 の実機で、P5 の 3 つの処理（loop・structs・native）の実行時間がどれも Lua 5.4（LUA_32BITS）以下。VM の Flash の増分を `bench/README.md` に記録（§1 の目標は満たしたまま） |

P6 は2段階で進め、段階ごとに実機で測ります（測り方と結果は `bench/README.md`）。P5 で、遅い理由が命令の数（レジスタ型の Lua の約2倍）と、`-Os` で振り分けが1か所にまとめられることだと分かったためです。

1. **段階1（仕様を変えない）**：コンパイラが `while` の条件を末尾に置く（1周のジャンプを1回に）、`&&`・`||`・`!`・`x == 0` を値にせず直接ジャンプにする、要素の番地を隠れローカルで使い回す（§4.6）。NuttX ポートは `interp.c` だけを `-O2` でビルドする（振り分けを各命令に複製。§1 の Flash の目標の測定条件 `-Os` は変えない）。
2. **段階2（opcode を足す）**：比較＋分岐の融合命令（`BR_EQ` など10個、rel8、0x80〜0x89）と、ローカルが持つ番地からの読み出し `LDF32 idx, off`（0x90）。仕様は spec/bytecode.md §4。即値付きの演算（`MULI8` など）は、段階2の結果を見てから決める。

P6 は段階2で完了条件を満たしました（2026-12-17、Pico 2 W。loop は Lua の 0.98 倍、structs 0.65 倍、native 0.32 倍の時間。VM の Flash は §1 の条件で +377 B。詳細は `bench/README.md`）。P6 はここで終え、即値付きの演算（E）は入れません（loop の差を広げる必要が出たときの候補として残します）。

テスト用のネイティブ関数として、posix ポートは `print_i32(v: i32)`、`print_u32(v: u32)`、`print_str(s: str)`、`assert(c: bool)`、`test_add(a: i32, b: i32) -> i32`（戻り値のあるネイティブ呼び出しのテスト用）を提供します。e2e テストは、`.pico` ファイル先頭の `// expect:` 行と標準出力を比べます。

## 9. 未決事項

決定済み：

1. **コンパイラの実装言語は Rust**（`compiler/` に Cargo クレート `ppsc` として置く）。enum とパターンマッチで AST と型検査を書きやすく、単一バイナリで配布できるため。

2. **言語名は pico-pico-script**。C の接頭辞 `pps_`/`PPS_`、ソース `.pico`、モジュール `.ppb`（magic `"PPB0"`）、アセンブリ `.ppsa`、コマンド `ppsc`/`ppsasm`/`ppsdis`/`pps_run`。

3. **ネイティブ関数のバインドは §6.1 の方式**（言語ごとにサンクをコンパイル時に生成、表は Flash、sig の照合、二分探索）。

実装中に決めればよいもの（v1 候補）：

- ネイティブの引数のスライス型 `[u8]` と `pps_mem`（§6.1）
- ネイティブ番号の固定モード（§6.1）

- 間接呼び出し `CALLI`（コールバック・イベント表に必要）
- コルーチン `SUSPEND`（コンパイラが状態機械に変換し、状態は寿命の長いアリーナに置く）
- 比較＋分岐の融合命令：P5 で出現頻度を測り、P6 の段階2で入れることにした（§8）
- ローカル変数の構造体・配列（値スタックを RAM 領域の一部にして `LADDR` を追加）
- ポインタ型 `&T` と `new T`（`ALLOC` を使う）
- 64KB 制限（`PUSH_ROM`・`GADDR`・globals_size・rom_size が u16）の解除
- i64（タイムスタンプ用）
- 外部から受け取るバイトコードの署名検証
