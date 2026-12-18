# pico-pico-script 設計書 v0

マイコン向けの、Luaより軽い（Flash・RAM・実行速度で勝る）組み込みスクリプト言語です。
言語名は pico-pico-script です。C の接頭辞は `pps_`/`PPS_`、ソースの拡張子は `.pico`、モジュールは `.ppb`（magic `"PPB0"`）、アセンブリは `.ppsa` です（§9）。

- バイトコードの詳細仕様：[`spec/bytecode.md`](../spec/bytecode.md)
- デバッグ情報（`.ppd`）とバックトレース：[`spec/debug.md`](../spec/debug.md)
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
- 64bit 整数、ヒープを使う文字列の連結（文字列は読み出し専用のバイト列。§4.8）
- ポインタ型とヒープ確保（`ALLOC` 命令は VM に実装するが、コンパイラは出力しない）。v1 の参照（§4.7）はグローバルと ROM しか指さず、ヒープは使わない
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
├── README.md                 # 入口（特徴・はじめかた・資料の一覧）
├── CLAUDE.md                 # Claude Code 向けの作業ルール
├── docs/
│   ├── DESIGN.md             # この文書
│   ├── language.md           # 言語ガイド（例はテストでコンパイルする）
│   └── porting.md            # ポートの作り方
├── spec/
│   ├── bytecode.md           # バイトコード仕様（唯一の正）
│   ├── debug.md              # デバッグ情報 .ppd とバックトレース（P9）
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
│   │   ├── nuttx/            # NuttX アプリとしてのポート（NSH のコマンド pps、README.md）
│   │   └── template/         # 新しいポートの雛形（docs/porting.md）
│   └── CMakeLists.txt
├── Cargo.toml                # Rust の workspace（tools・compiler・bind・web/ppsc-wasm）
├── compiler/                 # PC 側。Rust（Cargo クレート ppsc、§9。詳細は compiler/README.md）
│   └── src/
│       ├── lexer.rs
│       ├── parser.rs         # AST を作る（文法は spec/grammar.ebnf）
│       ├── compile.rs        # 名前解決・型付け・レイアウト計算・コード生成・モジュールの組み立て
│       ├── types.rs          # 型と定数畳み込み
│       ├── emit.rs           # 命令列・ラベル・ジャンプの短縮（max_stack と .ppb の書き出しは tools と共有）
│       ├── cli/              # ppsc・ppsbind・pps の処理（バイナリは薄い入口、§5.1）
│       ├── project.rs        # // with: の読み方（§5.1）
│       ├── lsp.rs            # 言語サーバー pps lsp（§5.1）
│       ├── json.rs           # 言語サーバー用の小さな JSON
│       └── bin/              # pps（まとめたコマンド、§5.1）、ppsctest（テストランナー）、ppsbind（C のバインド生成器、§6.1）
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
├── web/                      # プレイグラウンド（§5.2、P11。詳細は web/README.md）
│   ├── ppsc-wasm/            # コンパイラの wasm（クレート ppsc-wasm）
│   ├── vm/                   # VM のブラウザ用ポート（host.c、board.pico、libc なしの最小の関数）
│   ├── playground/           # ページ（HTML・JS・CSS、外部のライブラリなし）
│   └── test/                 # Node のテスト
└── bench/                    # VM の大きさの記録（P4）と Lua との比較（P5）
```

## 4. 言語仕様 v0

§4.1〜§4.6 は実装済みの v0 です。v1 で足す機能は §4.7 にまとめました（P7 で実装。§8）。文字列は §4.8（P12）です。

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
| `str` | 8B（ref と長さ） | `&[u8]` の別名。文字列リテラルの型（P12 から。§4.8） |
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

### 4.7 v1 で足す機能（P7 で実装）

2026-12-17 に範囲と案を決めました。実装が済んだら §4.1〜§4.6 に組み込みます。見送ったもの（コルーチン、文字列の操作、ポインタとアリーナからの確保、i64、64KB などの制限の緩和、if 式、ラベル付きの break）は非目標のままです。

#### 字句

- 予約語に `match` `enum` `for` `in` `mut` を足します。記号に `=>` `..` `..=`、単項の `&`（参照を作る）と `*`（参照の先を丸ごと読み書きする）を足します。
- 組み込みの名前 `min` `max` `abs` `assert` `trap` は予約し、トップレベルの名前・ローカル変数の名前には使えません。
- **文字リテラル** `'a'`、`'\n'`、`'\x41'`：型の付いていない整数定数（0〜255）です。エスケープは文字列と同じで、ASCII 以外の文字はエラーです。

#### 配列・構造体のリテラルと、ROM に置く定数の表

```
[e1, e2, e3]            // 配列リテラル。要素の数は型の N と同じでなければならない
[e; N]                  // N 個とも e（N は定数）
P { x: 1, y: 2 }        // 構造体リテラル。すべてのフィールドを、どの順でもよいので1回ずつ書く（省略はエラー）
```

型は文脈（`var`・`const` の型、代入先、引数）から決まり、文脈がなければエラーです。使える場所：

| 場所 | 例 | 意味 |
| --- | --- | --- |
| 集約型の `const` | `const SIN: [i16; 4] = [0, 70, 100, 70]` | **ROM（定数プール）に置く**。要素はすべて定数式。読み出し専用 |
| 集約型のグローバル `var` の初期値 | `var ps: [P; 2] = [P { x: 1, y: 2, vx: 0, vy: 0 }; 2]` | `__init` で書き込む（要素がすべて定数なら ROM の像から `MCOPY`、そうでなければ要素ごと） |
| 集約型の場所への代入 | `ps[i] = P { x: 0, y: 0, vx: v, vy: 0 }` | 要素・フィールドごとに書く（要素がすべて定数でスカラーが5個以上なら、ROM に名前のない像を置いて `MCOPY`。結果は同じ） |
| `&` の後（定数のリテラルだけ） | `i2c_write(0x3C, &[0x00, 0xAF])` | ROM に名前のない定数を置き、その読み出し専用の参照になる |

- 集約型の `const` は型を省略できません。読み方はグローバルの配列と同じで（`SIN[i]`、`TBL[i].f`、添字は `BCHK` で検査）、代入はコンパイルエラーです。
- ROM の表は RAM のグローバルに丸ごとコピーできます（`g = SIN`。`MCOPY` の読み出し元は ROM でもよい）。
- ROM の中の集約型の定数は4バイト境界に置き、同じ内容はまとめてかまいません。P12 から `str` とスライスも集約型のフィールド・要素にできます（§4.8）。

#### 参照

| 型 | 中身 | セル数 | 書き込み |
| --- | --- | ---: | --- |
| `&[T; N]`、`&S` | ref | 1 | できない |
| `&mut [T; N]`、`&mut S` | ref | 1 | できる |
| `&[T]`（スライス） | ref と長さ | 2 | できない |
| `&mut [T]` | ref と長さ | 2 | できる |

```
fn sum(a: &[i32]) -> i32 {
    var s = 0
    for i in 0..a.len { s += a[i] }
    return s
}
fn step(p: &mut P) { p.x += p.vx }

sum(&buf)                 // &[i32; 8] → &[i32] は自動で変換する
step(&mut ps[2])
var q = &mut ps[i]
q.y = 0
var r: &[i16] = &SIN      // ROM の表
ps[0] = *q                // * で参照の先を丸ごとコピーする
*q = ps[1]
```

- 参照が指せるのは**集約型（配列・構造体）だけ**です（スカラーのグローバルはセルで、配列の要素の `u8` などと形が違うため）。
- 参照を作れるのは、グローバル変数・集約型の `const`・定数のリテラル・別の参照の中身だけです。どれもプログラムが終わるまで消えないので、**参照が無効になることはありません**。
- `&mut` は RAM のグローバル（またはそこを指す `&mut` の中身）からだけ作れ、ROM から作るとコンパイルエラーです。VM の側でも ROM への書き込みは `PPS_E_MEM` です。
- 置ける場所：引数、ローカル変数、戻り値、スカラーのグローバル変数。1 セルの参照（`&T`・`&mut T`）は構造体のフィールドと配列の要素には置けず、初期値が必須です（「何も指さない」値はない）。スライスは P12 からフィールド・要素・ROM の表・戻り値（2 セル、`RET2`）にも置け、初期値なしは空です（§4.8）。
- 自動の変換は `&[T; N]` → `&[T]`、`&mut X` → `&X`、`&mut [T; N]` → `&mut [T]` だけです。
- `r[i]`・`r.f` は参照の先を読み書きします。`*r` は集約型の丸ごとの代入の、代入元と代入先にだけ書けます。参照どうしの比較はできません。
- 添字の検査：`&[T; N]` は `BCHK N`、スライスは実行時の長さと比べる `BCHKV`（spec/bytecode.md に足す。§8 P7）。
- ref はただの u32 なので、ホストが `pps_call` で任意の値を渡せますが、VM はすべての読み書きで範囲を検査するので、§1 の安全性は変わりません。

#### `match`

```
match cmd {
    0 => stop()
    1, 2 => { speed = 10; start() }
    3..=9 => slow(cmd)
    else => trap(1)
}
```

- 対象は整数・`bool`・`enum` の式（f32 は不可）で、1回だけ評価します。パターンは定数（`enum` の値を含む）、`,` で区切った複数の定数、整数の範囲 `a..=b`（両端を含む）です。
- 腕の本体は、同じ行の文1つかブロックです。次の腕へは流れ落ちません。`else` を省略してどの腕にも当たらなければ何もしません。パターンが重なるとエラーです。
- `enum` を対象にして `else` を省略した場合、すべての値を書いていなければエラーです（`as` で作った定義外の値は、どの腕にも当たらない）。
- 文です（値を返す式ではない）。値が密なら `TSWITCH`、まばらなら `BR_EQ` などの連なりにします。

#### `enum`

```
enum State: u8 { Idle, Run, Stop = 10, Error }   // Idle=0, Run=1, Stop=10, Error=11
var st: State = State.Idle
var n = st as i32
st = 3 as State          // 値は検査しない
```

- 中身の型は整数型で、省略すると `u8` です。値が収まらなければエラーです。値を省略すると直前の値 + 1（最初は 0）で、明示するときは定数式です。同じ値があってもかまいません。
- できること：`==`・`!=`、`match`、`as` で整数と相互に変換、変数・フィールド・配列の要素・引数・戻り値・ネイティブ関数の引数（sig は中身の型の型コード）。算術・大小の比較・整数との暗黙の変換はできません。

#### `for`

```
for i in 0..n { }        // 0, 1, ..., n-1
for i in 1..=10 { }      // 1, 2, ..., 10
```

- 両端は同じ整数型（型の付いていない定数は相手の型、両方とも型がなければ `i32`）。終わりの値はループの前に1回だけ評価します。
- `i` はループの中だけのローカル変数で、ループの中で代入できません。始まり >= 終わり（`..=` なら >）なら回りません。終わりが型の最大値（`0..=255` の `u8`）でもラップせずに止まります。
- `continue` は次の値へ、`break` はループを抜けます。1 ずつ増える形だけです。

#### 組み込み

- `a.len`：`[T; N]`・`&[T; N]` では型の付いていない定数 N、スライスでは実行時の値（`i32`）。
- `min(a, b)`・`max(a, b)`：両辺は同じ整数型か `f32`、結果も同じ型。f32 で片方が NaN ならもう片方を返します。
- `abs(a)`：符号付き整数か `f32`。`abs(i32 の最小値)` はラップして最小値のまま。符号なし整数はエラーです。
- `trap(n)`：`TRAP n`（n は 0〜255 の定数）。この後は到達しないものとして扱います。
- `assert(c)`：`c` が偽なら `TRAP 0`（trap の 0 は assert のために空けておく）。posix・NuttX ポートのテスト用ネイティブ関数 `assert` は消し（posix の VM テストが使う分は `check` に名前を変える）、e2e テストは組み込みの `assert` を使います。

#### ネイティブ関数にスライスを渡す

```
extern fn i2c_write(addr: u8, data: &[u8]) -> bool
extern fn uart_read(buf: &mut [u8]) -> i32
```

- `extern fn` の引数に `&[T]`・`&mut [T]`（T は `bool`・整数・`f32`・`enum`）を使えます。ref と要素数の2セルで渡します。戻り値にはできません。
- ネイティブ関数の引数の上限 8 は**セルの数**で数えます。
- sig の型コード：`&[T]` は 0x40 + T の型コード、`&mut [T]` は 0x80 + T の型コード（`&[u8]` は 0x43）。
- ホストは §6.2 の `pps_mem_ro`・`pps_mem_rw` で中身を読み書きします（バイト数は要素数 × 要素のサイズ）。RAM のデータはリトルエンディアンで整列していないので、`u8` 以外は `memcpy` で読みます。3言語のバインド（§6.1）は、スライスを C では「ポインタと長さ」、C++ では span に近い型、Rust では `&[T]`・`&mut [T]` として渡します。Rust の `&[T]` は整列した値を要るので、2・4 バイトの要素はリトルエンディアンのターゲットだけで使え、要素が整列していなければサンクが `PPS_E_MEM` を返します（コンパイラは要素をその型の境界に置くので、`cfg.ram` とモジュールを 4 バイト境界に置けば整列します。posix・NuttX のポートはそうしている）。

#### 関数の値

```
fn idle(ev: u8) { }
fn run(ev: u8) { if ev == 2 { st = 0 } }
const HANDLERS: [fn(u8); 2] = [idle, run]   // ROM の表
var st: i32
var on_tick: fn(u8) = idle

export fn step(ev: u8) {
    HANDLERS[st](ev)                         // 式の値を呼ぶ
    on_tick(ev)
    if on_tick == idle { on_tick = run }
}
```

- 型 `fn(T1, T2) -> R`（`-> R` は省略できる）。引数・戻り値に使える型は、スクリプトの関数の引数・戻り値と同じです。
  型が同じとは、引数の型の並びと戻り値の型がすべて同じことです（自動の変換はしない）。
- 値は関数の番号です。スクリプトの関数の名前を、呼ばずに書くとその値になります（定数式。`const` や ROM の表にも書ける）。
  `extern fn` は値にできません。
- 置ける場所：ローカル・グローバル・引数・戻り値・構造体のフィールド・配列の要素・集約型の `const`。RAM・ROM の中では 2 バイト（u16）です。
  できることは代入、`==`・`!=`、呼び出しだけです（`as` での変換、算術はできない）。
- 0 は「何も指さない」値です。初期値を書かないグローバル・フィールド・要素とローカルは 0 で始まります。
  0 や範囲外の番号、型（引数・戻り値の数）の合わない関数を呼ぶと `PPS_E_BOUNDS` で止まります（ホストが `export var` などに
  任意の値を書けるため、VM が実行時に確かめる）。
- 呼び出しは命令 `CALLI n_args, n_ret`（spec/bytecode.md）。n_args はセルの数です。

#### 標準のネイティブ関数

P12 で §4.8 の形に置き換えました（ポートが用意するのは `write_str`・`millis` の2つ。`print_i32`・`print_u32`・`print_str` はなくした）。
宣言は `std/std.pico` にあり、スクリプトと一緒にコンパイラに渡します（`ppsc main.pico std/std.pico -o prog.ppb`）。

- f32 の数学関数は、f32 のポートだけが任意に用意する標準とします（宣言ファイルは作らない）。f32 の出力 `write_f32` は `std/std_f32.pico`。GPIO などはポートごとの宣言ファイルに置きます。
- import 文は設けません。宣言ファイルは ppsc の入力に並べます（§5）。

#### `export var`

```
export var speed: i32 = 100
export var samples: [i16; 32]
```

- ホストから名前で引いて読み書きできるグローバルです（§6.2 の `pps_find_global`）。型は `i32`・`u32`・`f32`・`bool`・`enum`（中身が `i32`・`u32`）と集約型です。狭い整数型のスカラーはできません（セルの拡張済みの形をホストが崩しやすいため）。
- ホストが `bool` を書くときは 0 か 1 にします。

### 4.8 文字列（P12 で実装済み）

2026-12-18 に案を決め、同じ日に実装しました（§9 の 11、§8 の P12）。互換を壊す変更を含みます（`str` の形、`print_*` の廃止、モジュールの version 2）。§4.1〜§4.7 の古い記述は、この節を指すように直しました。値の形は 64KB の制限に依存しないので、後で制限を外しても変わりません（§9）。

#### `str` は読み出し専用のバイト列（`&[u8]` の別名）

- `str` は `&[u8]` と**同じ型**です（ref と長さの 2 セル）。違うのは名前だけで、`print` はどちらも文字として出します。中身は UTF-8 のバイト列として扱い、文字単位の処理はしません。
- 文字列リテラルの値は、ROM の本体の ref と長さです。`"abc".len` は型の付いていない定数 3 です。
- ROM の文字列は**本体のバイト列だけ**を置きます（長さの欄と NUL はなくす。境界も揃えない）。同じ内容はまとめ、ある文字列が別の文字列の一部なら、その部分を指してかまいません（`"ON"` を `"TURN ON"` の後ろ 2 バイトで表すなど）。
- `const NAME = "pico"`（型は `str`）のように、`str` の `const` を書けます。使う場所に ref と長さを埋め込みます。

#### スライスと `str` を置ける場所（§4.7「参照」を広げる）

| 場所 | 例 | 備考 |
| --- | --- | --- |
| 構造体のフィールド・配列の要素 | `struct Item { name: str, id: u8 }` | 8 B（ref u32、長さ u32 の順）、4 バイト境界 |
| 集約型の `const`（ROM の表） | `const MENU: [str; 3] = ["Start", "Config", "Exit"]` | 要素は文字列リテラルか、`const` の配列・ROM の表の範囲 |
| 戻り値 | `fn name(s: State) -> str`、`fn line() -> &[u8]` | 2 セルで返す（`RET2`、下記） |
| 初期値なしの変数 | `var s: str` | 空（ref 0、長さ 0）。0 で埋めたグローバル・フィールド・要素も空 |

- 1 セルの参照（`&[T; N]`・`&S` とその `&mut`）は、今までどおりフィールド・要素にはできず、初期値も必須です（空にあたる値がないため）。
- スライスの指す先はプログラムが終わるまで消えないので（§4.7）、フィールドや戻り値にしても無効になりません。`&mut [T]` のフィールドも作れます。

#### 範囲で取り出す

```
var line: [u8; 64]
var n = uart_read(&mut line)        // 受け取ったバイト数
var cmd: str = line[0..n]           // コピーしない
var arg = cmd[4..]                  // 4 バイト目から最後まで
var head = cmd[..3]
```

- `x[a..b]`・`x[a..]`・`x[..b]`：x は配列（グローバル・ROM の表）、`&[T; N]`、スライス、`str`。結果は `&[T]`（要素 `a` から `b - 1`）。`&mut x[a..b]` は `&mut [T]` になります（x が書き込める場所のとき）。
- `a`・`b` は `i32` です（型の付いていない定数も可）。`0 <= a <= b <= x.len` でなければ `PPS_E_BOUNDS` です（符号なしの比較で調べる。`BCHKV` を 2 回使い、VM の命令は増やさない）。

#### 比べる・分ける

```
if cmd == "LED ON" { led_set(0, true) }
match cmd[..3] {
    "LED" => led(cmd[4..])
    "GET", "PUT" => io(cmd)
    else => println("unknown: ", cmd)
}
```

- `==`・`!=` は `str`（`&[u8]`・`&mut [u8]` を含む）どうしで使えます。長さが同じで中身のバイトがすべて同じなら等しい。ほかの要素型のスライスと、大小の比較はできません。比較はコンパイラがモジュールに1つだけ置く隠れた関数で行います（使うときだけ）。
- `match` の対象に `str` を使えます。パターンは文字列リテラル（`,` で複数）と `else` です。同じ文字列が2回出るとエラーです。

#### 出力：`print`・`println` と `f"..."`

```
println("hello")
print("x=", x, " ok=", ok)
println(f"temp={t} max={m}")        // print("temp=", t, " max=", m) の後に改行
```

- `print(...)`・`println(...)` は組み込みです（名前は予約。`print` の引数は1個以上、`println` は0個以上で、最後に `"\n"` を出す）。値ごとに次を呼ぶ並びにコンパイルし、バッファは使いません。

| 引数の型 | 呼ぶもの |
| --- | --- |
| `str`（`&[u8]`・`&mut [u8]`） | `write_str` |
| 符号付き整数、中身が符号付きの `enum` | `write_i32` |
| 符号なし整数、中身が符号なしの `enum` | `write_u32` |
| `bool` | `write_str("true")`・`write_str("false")` |
| `f32` | `write_f32`（宣言がなければコンパイルエラー） |

- 呼ぶ関数は名前で探します（`std/std.pico` を一緒に渡す）。見つからなければ、どの宣言が要るかを示すエラーにします。
- `f"..."` は `print`・`println` の引数にだけ書けます（値にはならない）。`{式}` で値を埋め込み、`{{`・`}}` で `{`・`}` を書きます。`{ }` の中に文字列リテラルと改行は書けません。書式の指定（桁数・16 進など）はありません。

#### 標準のネイティブ関数を変える（§4.7「標準のネイティブ関数」と §9 の 7 を置き換える）

```
// std/std.pico
extern fn write_str(s: str)          // 改行しない。出力先はポートが決める
extern fn millis() -> u32
fn write_i32(v: i32) { ... }         // pico-pico-script で書く（10 進にして write_str）
fn write_u32(v: u32) { ... }
```

- **ポートが用意するのは `write_str` と `millis` の2つ**です。f32 のポートは、任意で `extern fn write_f32(v: f32)` を用意します（宣言は `std/std_f32.pico`）。
- `print_i32`・`print_u32`・`print_str` はなくします。スクリプトは `println` を使います。
- コンパイラは**使われない関数をモジュールに入れません**（エクスポート・`__init`・関数の値として使われるものから呼ばれる関数だけを残す）。`std.pico` の関数を使わないスクリプトは大きくなりません。

#### ネイティブ関数に渡す形

- `str` と `&[u8]` は同じ sig の型コード 0x43（ref と長さの2セル）です。`str` の型コード 9 はなくします。
- 3言語のバインド（§6.1）は、宣言で `str` と書いた引数を、C では `const char *s, uint32_t len`、C++ では `std::string_view`、Rust では `&[u8]` として渡します（`&[u8]` と書いた引数は今までどおり）。**NUL 終端はありません。**
- ネイティブ関数の戻り値は1セルのままです（`str`・スライスは返せない）。

#### VM とモジュール形式の変更（P12 の最初に spec/bytecode.md と `pps_opcodes.h` を同じコミットで直す）

- モジュールの version を 1 → 2 にします（VM は 2 だけを受け付ける）。
- 関数表の `n_ret` は 2 まで（`CALLI` の n_ret も 2 まで）。
- opcode `RET2`（0x4D、`( a b -- )`）：2 セルを返す。検証では、`RET2` の時点で深さ 2、n_ret = 2 の関数にだけ使える。コア 89 → 90 個。
- ROM の文字列の形を「本体のバイト列だけ」にする（上記）。
- C の API の `pps_rom_str` をなくします（`str` の引数も `pps_mem_ro` で読む。§6.2）。`pps_bind.h` の `pps_arg_str` は、ref と長さから読むものに置き換えます。
- 結果：VM の Flash は §1 の条件で 4,705 B（P9 から −20 B。`RET2` で増え、`pps_rom_str` で減った。`bench/README.md`）。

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

### 5.1 ツールチェーン（P10）

PC の道具を1つのコマンド `pps`（Rust、クレート `ppsc` のバイナリ）にまとめます。今の `ppsc`・`ppsasm`・`ppsdis`・`ppsbind` は残し、
`pps` の各サブコマンドはそれらと同じ処理を呼びます（オプションも同じ）。Rust のクレートは外部の依存を持たないままにします（JSON も自前で読み書きする）。

| サブコマンド | 内容 |
| --- | --- |
| `pps build <in.pico>... [-o out.ppb] [-g] [--disasm]` | コンパイル（`ppsc` と同じ）。`-o` を省くと、最初の入力の拡張子を `.ppb` にしたファイル |
| `pps check <in.pico>...` | 型検査だけ（何も書かない） |
| `pps run <in.pico>... [--export NAME] [-- オプション...]` | `-g` でコンパイルして（一時ディレクトリに書く）、C の VM のホスト `pps_run` で export fn NAME（既定 `main`）を呼ぶ。`.ppb` を1つ渡せばそのまま実行。`--` の後ろは `pps_run` のオプション（`--set` など）。終了コードは `pps_run` のもの |
| `pps dis`・`pps asm`・`pps bind` | `ppsdis`・`ppsasm`・`ppsbind` と同じ |
| `pps lsp` | 言語サーバー（LSP、標準入出力） |

- **一緒にコンパイルするファイル**：`pps build`・`check`・`run` と言語サーバーは、最初の入力の行頭のコメント `// with: パス`
  （そのファイルからの相対パス、複数行可。e2e テストと同じ書き方）を読み、そのファイルを入力の後ろに足します。`ppsc` は読みません。
- **`pps_run` の探し方**：環境変数 `PPS_RUN`、`pps` と同じディレクトリ、カレントディレクトリの `build/vm/pps_run`、`PATH` の順。
  見つからなければ、CMake でビルドするよう伝えて終わります（VM を `pps` に組み込まない）。
- **言語サーバー**：文書全体の同期（`TextDocumentSyncKind.Full`）。開いている文書を、上の `// with:` の規則で（ほかの開いている文書から
  `// with:` で参照されていればその文書を起点に）コンパイルし、次を返します。
  - 診断：コンパイラの最初のエラー1件（§5 のとおり、エラーから立ち直る処理は入れない）。エラーがほかのファイルにあり、そのファイルが開いていなければ、1行目に `ファイル:行:列: メッセージ` として出す
  - ホバー：名前の種類と型（変数・定数・関数のシグネチャ・構造体・enum とその値・フィールド）
  - 定義へ移動：名前の宣言の位置（ほかのファイルを含む）
  - 補完：予約語・型・組み込み関数と、トップレベルの名前（構文エラーのときは、最後に解析できたときの名前）。`.` の後は enum の値と、構造体（とその参照）の変数のフィールド
  - ホバー・定義へ移動は、コンパイルがエラーで止まったときは、止まるまでに解析した部分だけ
- **VS Code の拡張**（`editors/vscode/`）：`.pico` の色付け（TextMate 文法）と、`pps lsp` を起動して言語サーバーにつなぐ部分。
  `pps` の場所は設定 `pps.path`（既定は `PATH` の `pps`）。

UF2：CI の NuttX のジョブで picotool（2.3.1、libusb なし）をビルドし、RP2350 向けの UF2（`usbnsh` で `pps bench` 入り、`nsh`）を
成果物 `pps-rp2350-uf2` として残します（`vm/port/nuttx/README.md`）。

### 5.2 プレイグラウンド（P11）

コンパイラと VM を WebAssembly にして、ブラウザだけで pico-pico-script を書いて動かせるページ（`web/`）を作り、
GitHub Pages（https://kimu1109.github.io/pico-pico-script/）に置きます。main に push するたびに CI がビルドして公開します。

- **コンパイラ**：クレート `ppsc-wasm`（`web/ppsc-wasm`、`wasm32-unknown-unknown`、外部の依存なし）。`ppsc` をそのまま使い、
  入力（ファイル名とソースの組）を JSON で受け、`.ppb`・`.ppd`・逆アセンブル・エラー（最初の1件）を JSON で返す。
  スレッドを作らずに今のスレッドでコンパイルするので、wasm のスタックを大きく取る。
- **VM**：`vm/src` をそのまま clang（`--target=wasm32`、libc なし）でビルドし、ブラウザ用のポート `web/vm/host.c` を載せる。
  `memcpy` などはポート側に置く。ネイティブ関数は `web/vm/board.pico` から `ppsbind` で作り、中身は JavaScript から import する。
  バッファは posix ポートと同じ考え方で静的に取る。
- **ボード**（ブラウザの中のネイティブ関数、`web/vm/board.pico`）：標準の2つ（`write_str`・`millis`、`std/std.pico`）と `write_f32`、
  仮想の LED `led_set(n: u8, on: bool)`（8 個）、ボタン `button_read(n: u8) -> bool`（2 個）、`delay_ms(ms: u32)`。
  スクリプトはいつも `std.pico`・`board.pico` と一緒にコンパイルする（P12 から）。
- **実行**：Web Worker の中で動かす。`export fn main` があれば1回呼び、`export fn tick` があれば 10 ms ごとに呼び続ける
  （ボタンの状態は呼ぶ前に更新する）。「停止」で Worker ごと止める（無限ループでもページは固まらない）。
  トラップは、`.ppd` を使ってソースの位置とバックトレースで表示する。
- **画面**：自前の軽いエディタ（textarea に色付けを重ねる。行番号、エラーの行の印。外部のライブラリと CDN は使わない）、
  出力、LED とボタン、逆アセンブル、例（言語ガイドの例など）、URL でのソースの共有。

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
pps_status   pps_call(pps_vm *vm, uint16_t func, const uint32_t *args, uint8_t n_args,
                      uint32_t *ret, uint8_t n_ret);
void        pps_arena_reset(pps_vm *vm);
uint32_t    pps_trap_pc(const pps_vm *vm);   /* 直近のトラップ位置（コード領域内のオフセット） */
uint8_t     pps_trap_arg(const pps_vm *vm);  /* TRAP 命令のオペランド */
uint32_t    pps_fnv1a(const char *s);
```

- `natives_sorted` が 1 のとき、`pps_vm_init` は表が name_hash の狭義の昇順になっていることを確かめ（O(n)）、なっていなければ `PPS_E_BADMOD` を返します。0 のときは今までどおり線形探索です。

- `pps_call` は、`n_args` が関数表と一致しない場合に `PPS_E_BADMOD` を返します。`ret` は `n_ret` 個のセルを受け取る配列で、関数の戻り値（0〜2 セル。2 はスライスと `str`、§4.8）の先頭から `n_ret` 個までを書き、残りは捨てます（P12 で `n_ret` を足した。モジュールが何セル返しても、ホストの配列の外には書かない）。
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
| `str`（引数のみ） | `const char *s, uint32_t len` | `std::string_view`（なければ `pps::str`） | `&[u8]` か `PpsStr` | 2 セル（ref と長さ）。`pps_mem_ro` で取り出し、不正なら `PPS_E_MEM` を返す。NUL 終端はない（§4.8） |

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

#### 入れないもの（§9）

- スライスの引数は v1 で入れます（§4.7・§6.2）
- 番号固定モード（ホストとモジュールでネイティブ番号を揃え、`native_slots` とロード時の探索をなくす）

### 6.2 v1 で足す API（P7 で実装）

```c
/* ref から len バイトを読める位置。範囲外なら NULL。ROM も可（ネイティブ関数のスライス引数） */
const uint8_t *pps_mem_ro(const pps_vm *vm, uint32_t ref, uint32_t len);
/* ref から len バイトを書ける位置。範囲外か ROM なら NULL */
uint8_t       *pps_mem_rw(pps_vm *vm, uint32_t ref, uint32_t len);
/* export var を名前で引く。見つからなければ -1、見つかれば RAM 領域内の位置。*size にバイト数 */
int32_t        pps_find_global(const pps_vm *vm, const char *name, uint16_t *size);
/* RAM 領域内の位置 → ポインタ（範囲外なら NULL）。pps_call の実行中は、ネイティブ関数の中からだけ触ってよい */
uint8_t       *pps_global_ptr(pps_vm *vm, int32_t off, uint16_t size);
```

- `pps_bind.h` に、スライスの引数の取り出しと、整列していない要素の読み書きのヘルパーを足します。

### 6.3 デバッグ（P9）

デバッグ情報とバックトレースの詳細は `spec/debug.md` が正です。

- `ppsc -g` は `.ppb` と同じ名前の `.ppd`（テキスト）に、関数の開始位置と、文ごとの pc → ソースの位置（ファイル・行・列）を書きます。
  `.ppb` は `-g` の有無で変わらず、VM も Flash も関係しません。
- `ppsdis --ppd` はソースの位置と行を逆アセンブルにはさみ、`ppsdis --pc` は pc（マイコンが表示したもの）をソースの位置にします。
  `pps_run` は `.ppb` の隣の `.ppd` を読んで、トラップの位置とバックトレースをソースの位置で表示します。
- VM はトラップしたときに呼び出しスタックの深さを残し、次の API で呼び出し元の pc を返します（`pps_vm` は増えない）：

```c
#define PPS_NO_PC 0xFFFFFFFFu
uint16_t pps_trap_depth(const pps_vm *vm);                     /* 直近のトラップのときに動いていた関数の数 */
uint32_t pps_trap_caller_pc(const pps_vm *vm, uint16_t level); /* level 段上の呼び出し命令の pc（1 から depth-1） */
```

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
| P7 | 言語仕様 v1（§4.7・§6.2） | §4.7 の全機能に `tests/compiler/` のゴールデンと `tests/e2e/` の実行テストがあり、型エラーの代表例（各機能で1つ以上）がある。`BCHKV` と新しいモジュール形式に `tests/vm/` のテスト（拒否されるべきモジュールを含む）がある。スライスの引数を3言語のバインドで受け取る e2e テストがある。`export var` をホストから読み書きするテストがある。VM の Flash・`pps_vm` の大きさを測り、§1 の目標を満たしたまま増分を `bench/README.md` に記録 |
| P8 | 言語仕様 v1 の残り（§4.7 の関数の値と標準のネイティブ関数） | 関数の値にゴールデン・e2e・型エラーのテストがあり、`CALLI` に `tests/vm/` のテスト（0・範囲外・型の合わない番号のトラップ、n_ret > 1 の拒否）がある。`std/std.pico` を使う e2e テストが posix と NuttX（sim）で通る。VM の Flash の増分を `bench/README.md` に記録 |
| P9 | デバッグ情報とバックトレース（§6.3、spec/debug.md） | `ppsc -g` の `.ppd` にゴールデンのテストがあり、`-g` で `.ppb` が変わらないことを確かめる。`ppsdis --ppd`・`--pc` のテストがある。トラップの位置とバックトレース（`CALL`・`CALLI` を通る、3段以上）を `pps_run` で表示する e2e テストがあり、`pps_trap_depth`・`pps_trap_caller_pc` に C のテストがある。NuttX の `pps` がトラップで呼び出し元の pc を表示する。VM の Flash の増分を `bench/README.md` に記録 |
| P10 | ツールチェーン（§5.1） | CI が RP2350 向けの UF2 を成果物として残す。`pps` の各サブコマンドにテストがある（`// with:`、`pps_run` が見つからないときを含む）。言語サーバーの診断・ホバー・定義へ移動・補完に、JSON-RPC のやりとりで確かめるテストがある。VS Code の拡張に、文法が `.pico` の例を色付けできることのテストがあり、CI でパッケージ（`.vsix`）を作る |
| P11 | プレイグラウンド（§5.2） | wasm のコンパイラと VM で、言語ガイドの例と e2e テストの一部をコンパイル・実行して出力を確かめるテスト（Node）がある。トラップのバックトレースがソースの位置で出るテストがある。CI がページをビルドし、main で GitHub Pages に公開する |
| P12 | 文字列（§4.8） | §4.8 の機能（フィールド・ROM の表・戻り値・範囲・`==`・`match`・`print`／`println`・`f"..."`・空の初期値）に `tests/compiler/` のゴールデンと `tests/e2e/` の実行テスト、型エラーのテストがある。`RET2`・n_ret = 2・version 2 に `tests/vm/` のテスト（拒否されるべきモジュールを含む）がある。`str` の引数を3言語のバインドで受け取る e2e がある。使われない関数を入れないことのテストがある。e2e・ベンチ・NuttX・プレイグラウンドを `println` に移す。VM の Flash を測って `bench/README.md` に記録 |

P6 は2段階で進め、段階ごとに実機で測ります（測り方と結果は `bench/README.md`）。P5 で、遅い理由が命令の数（レジスタ型の Lua の約2倍）と、`-Os` で振り分けが1か所にまとめられることだと分かったためです。

1. **段階1（仕様を変えない）**：コンパイラが `while` の条件を末尾に置く（1周のジャンプを1回に）、`&&`・`||`・`!`・`x == 0` を値にせず直接ジャンプにする、要素の番地を隠れローカルで使い回す（§4.6）。NuttX ポートは `interp.c` だけを `-O2` でビルドする（振り分けを各命令に複製。§1 の Flash の目標の測定条件 `-Os` は変えない）。
2. **段階2（opcode を足す）**：比較＋分岐の融合命令（`BR_EQ` など10個、rel8、0x80〜0x89）と、ローカルが持つ番地からの読み出し `LDF32 idx, off`（0x90）。仕様は spec/bytecode.md §4。即値付きの演算（`MULI8` など）は、段階2の結果を見てから決める。

P6 は段階2で完了条件を満たしました（2026-12-17、Pico 2 W。loop は Lua の 0.98 倍、structs 0.65 倍、native 0.32 倍の時間。VM の Flash は §1 の条件で +377 B。詳細は `bench/README.md`）。P6 はここで終え、即値付きの演算（E）は入れません（loop の差を広げる必要が出たときの候補として残します）。

P7 は次の順で進めます。

1. コンパイラだけで済むもの：文字リテラル、`for`、`.len`、`min`・`max`・`abs`、`assert`・`trap`、`enum`、`match`、リテラルと ROM の表。
2. VM を変えるもの。spec/bytecode.md と `pps_opcodes.h` は、VM の変更と同じコミットで直します：
   - モジュールの version を 0 → 1 にする（VM は 1 だけを受け付ける。v0 との互換は持たない）
   - opcode `BCHKV`（0x5C、`( i n -- i )`、i >= n（符号なし）なら `PPS_E_BOUNDS`）。コア 87 → 88 個
   - ヘッダのオフセット 18（reserved）を `n_gexports` にし、エクスポート表の後ろにグローバルのエクスポート表（1エントリ 8B：name_hash u32、off u16、size u16）を置く。ロード時に off + size <= globals_size を確かめる
   - sig の型コードにスライス（0x40 + T、0x80 + T）を足す。ネイティブの引数の上限はセルで数える
   - §6.2 の API。参照・スライス・`export var` のコンパイラ側と、3言語のバインド
3. e2e テスト、資料、サイズの計測。

Flash の見込みは VM で 200〜300 B 程度の増加、`pps_vm` は 112 B 前後（どちらも §1 の目標の内）。

P7 は完了条件を満たしました（2026-12-17）。VM の Flash は §1 の条件で 4,567 B（+272 B）、`pps_vm` は 108 B（+4 B）です（`bench/README.md`）。テストは、§4.7 の機能ごとのゴールデン（`tests/compiler/builtins`・`enums`・`literals`・`refs`）と e2e、型エラー、`BCHKV`・version 1・グローバルのエクスポート表の VM テスト、3言語のスライスの e2e（`tests/e2e/bind_slice_*`）、`export var` をホスト（pps_run の `--set`・`--get`）から読み書きする e2e（`tests/e2e/export_var.pico`）です。

P8 は完了条件を満たしました（2026-12-17）。VM の Flash は §1 の条件で 4,679 B（+112 B）、`pps_vm` は 108 B（変わらず）です（`bench/README.md`）。テストは、関数の値のゴールデン（`tests/compiler/fnvals`）・e2e（`tests/e2e/fnvals.pico`・`trap_fnval.pico`）・型エラー（`tests/compiler/errors/fn_*`）、`CALLI` の VM テスト（`tests/vm/calli.ppsa`・`calli_bad.ppsa`）、`std/std.pico` を使う e2e（`tests/e2e/std.pico`、posix と NuttX の sim）です。

P9 は完了条件を満たしました（2026-12-17）。VM の Flash は §1 の条件で 4,725 B（+46 B、リンク後は +8 B）、`pps_vm` は 108 B（変わらず）です（`bench/README.md`）。テストは、`.ppd` のゴールデン（`tests/compiler/debug.pico`）、`-g` で `.ppb` が変わらないこと・`ppsdis --ppd`・`--pc`・`pps_run --ppd`（`tests/debug/cli.sh`）、バックトレースの e2e（`tests/e2e/trap_backtrace.pico`、`CALL`・`CALLI` を通って 4 段、2 つのファイル）と VM テスト（`tests/vm/backtrace.ppsa`）、C の API のテスト（`tests/unit/test_api.c`）です。e2e はすべて `.ppd` を書いて実行します。

P10 は完了条件を満たしました（2026-12-17）。VM は変えていません。CI の NuttX のジョブが UF2 を成果物 `pps-rp2350-uf2` に残し、`vscode` のジョブが文法のテストと `.vsix`（成果物 `pico-pico-script-vsix`）を作ります。テストは、`pps` の各サブコマンド（`tests/tools/pps_cli.sh`、CTest の `tools.pps_cli`）、言語サーバーの JSON-RPC のやりとり（`compiler/tests/lsp.rs`：診断・ホバー・定義へ移動・補完、UTF-16 の位置、ほかのファイルのエラー、標準入出力）、文法（`editors/vscode/test/grammar.test.js`：決めたスコープと、言語ガイド・e2e の `.pico` がすべて色付けできること）です。VS Code の上で拡張を動かすテストはありません。

P11 は完了条件を満たしました（2026-12-18）。VM は変えていません（`vm/src` をそのまま wasm にビルド）。大きさは `ppsc.wasm` 約 480 KB、`pps_vm.wasm` 約 14 KB です。テスト（`web/test/playground.test.mjs`、Node）は、board のネイティブだけを使う e2e（`tests/e2e`）の出力・トラップ・位置、言語ガイドの例のコンパイルと実行、ページの例（LED とボタンを含む）、コンパイルエラーの位置、トラップのバックトレースを確かめます。CI の `playground` のジョブがビルドとテストをし、`pages.yml` が main で GitHub Pages に公開します（Settings → Pages → Source を「GitHub Actions」にしておく）。画面（`web/playground`）を自動で動かすテストはありません。

P12 は次の順で進めます。

1. VM とモジュール形式：version 2、`RET2`、n_ret = 2、`pps_call` の `n_ret`。spec/bytecode.md と `pps_opcodes.h` を同じコミットで直し、`ppsasm` で VM テストを書く。
   （済み。VM の Flash は §1 の条件で 4,767 B（+42 B）。ファジングで、2 セルを返すエクスポートがホストの 1 セルの `ret` の外に書く問題が見つかり、`pps_call` に `ret` の大きさ `n_ret` を足した）
2. コンパイラ：`str` を `&[u8]` に、スライスと `str` のフィールド・要素・戻り値・空の初期値、範囲、`==`、`match`、使われない関数を入れない。
   （済み。3 のうち ROM の文字列の形（本体だけ）と `str` の引数の形（2 セル、`pps_rom_str` をなくす）、3言語のバインドもここで済ませた。VM の Flash は §1 の条件で 4,705 B（−62 B）。標準のネイティブ関数はまだ `print_*` のまま（`print_str` は 2 セルの引数）。テストは `tests/compiler/str_values.pico`・`dce.pico` のゴールデン、範囲と `match` の型エラー 18 件、e2e の `strings.pico`・`trap_range*.pico`、バインドの e2e の `str` の引数）
3. 出力：ROM の文字列の形と `str` の引数の形（`pps_rom_str` をなくす）、`print`・`println`・`f"..."`、`std/std.pico`（`write_str`・`millis`・`write_i32`・`write_u32`）、各ポート（posix・NuttX・template・ブラウザ）と3言語のバインド。e2e・ベンチ・埋め込みのテストを `println` に移す。
   （済み。VM は変えていない。`print`・`println` は値ごとの呼び出しの並びで、隣り合う文字列の定数（定数の整数・bool と
   println の改行を含む）は 1 回の `write_str` にまとめる。`write_u32` は上の桁から 1 桁ずつ `write_str` を呼ぶ（バッファも
   グローバル変数も使わない）。ポートの標準は `write_str`・`millis` になり、posix は VM テスト用に `print_*` を残した（§8 の下）。
   プレイグラウンドはいつも `std.pico` と `board.pico` を一緒にコンパイルし、ボードに `write_f32`（`%g` と同じ形）を置いた。
   NuttX には `write_f32` がないので、`std/std_f32.pico` を使う e2e テストは埋め込まない。テストは e2e の `print.pico`・
   `print_f32.pico`・書き直した `std.pico`、ゴールデン `tests/compiler/print.pico`、型エラー 15 件（`fstr_*`・`print_*`）、
   字句解析の単体テスト、VS Code の文法（`f"..."` の `{ }` の中を式として色付けする））
4. 資料（言語ガイド・移植ガイド・bind/README）、VS Code の文法、言語サーバー、プレイグラウンド、サイズの計測。
   （済み。言語ガイドに §10「文字列と出力」と範囲の例、言語サーバーのテスト（`f"..."` の中のホバー・エラーの位置、補完の `println`）、
   `bench/README.md` に P12 の大きさ）

P12 は完了条件を満たしました（2026-12-18）。VM の Flash は §1 の条件で 4,705 B（P9 から −20 B）、`pps_vm` は 108 B（変わらず）です。
使わない関数はモジュールに入らないので、文字列や `print` を使わないスクリプトの大きさは変わりません（ベンチの 3 つは同じ）。
`print` で入る関数は `write_u32` 67 B・`write_i32` 23 B、文字列の比較の `__str_eq` は 35 B です。プレイグラウンドの `ppsc.wasm` は
490,679 B から 562,224 B（+15%）に増えました。テストは上の各段階のとおりで、ctest は 298 件、NuttX の sim の `pps selftest` は 29 件すべて通ります。実機（RP2350）ではまだ確かめていません。

テスト用のネイティブ関数として、posix ポートは標準の2つ（`write_str(s: str)`、`millis() -> u32`。§4.8）と f32 の `write_f32(v: f32)`（`%g`）、VM テスト（`tests/vm/*.ppsa`）用の `print_i32(v: i32)`・`print_u32(v: u32)`・`print_str(s: str)`（1 行ずつ出す。P12 で標準から外し、posix のテスト用にだけ残した）と、`check(c: bool)`（偽ならトラップ。VM テスト用。P7 で `assert` から名前を変え、e2e テストは組み込みの `assert` を使う）、`test_add(a: i32, b: i32) -> i32`（戻り値のあるネイティブ呼び出しのテスト用）を提供します。e2e テストは、`.pico` ファイル先頭の `// expect:` 行と標準出力を比べます。

## 9. 未決事項

決定済み：

1. **コンパイラの実装言語は Rust**（`compiler/` に Cargo クレート `ppsc` として置く）。enum とパターンマッチで AST と型検査を書きやすく、単一バイナリで配布できるため。

2. **言語名は pico-pico-script**。C の接頭辞 `pps_`/`PPS_`、ソース `.pico`、モジュール `.ppb`（magic `"PPB0"`）、アセンブリ `.ppsa`、コマンド `ppsc`/`ppsasm`/`ppsdis`/`pps_run`。

3. **ネイティブ関数のバインドは §6.1 の方式**（言語ごとにサンクをコンパイル時に生成、表は Flash、sig の照合、二分探索）。

4. **言語仕様 v1 の範囲**（2026-12-17）：§4.7 のとおり。参照は `&` と `&mut` を分け、構造体リテラルのフィールドは省略できない。モジュールの version は 1 に上げる。

5. **関数を値として扱う**（2026-12-17）：§4.7「関数の値」のとおり v1 に入れる。命令 `CALLI`（P8）。

6. **import は設けない**（2026-12-17）：今の方式（複数のファイルを1つの名前空間に並べる）のまま。

7. **標準のネイティブ関数**（2026-12-17、P12 で 11 に置き換えた）：`print_i32`・`print_u32`・`print_str`・`millis() -> u32` を `std/std.pico` に宣言し、どのポートでも用意する。数学関数は f32 のポートだけの任意の標準、GPIO などはポートごとの宣言ファイル。

8. **デバッグ情報**（2026-12-17）：`.ppb` とは別のテキストのファイル `.ppd`（文ごとの行と列）。トラップしたときのバックトレースを、呼び出しスタックの深さを残す方法で取れるようにする（§6.3、P9）。

9. **ツールチェーン**（2026-12-17）：§5.1 のとおり。PC の道具を `pps` にまとめ、Rust のクレートは外部の依存を持たない。`pps run` は `pps_run` を呼ぶ（VM を組み込まない）。言語サーバーの診断はエラー1件のまま（複数のエラーは後で決める）。CI で UF2 を成果物にする（P10）。

10. **プレイグラウンド**（2026-12-18）：§5.2 のとおり。GitHub Pages に自動で公開する。エディタは自前（外部のライブラリなし）。ボードは標準の4つと仮想の LED・ボタン・`delay_ms`（P11）。

11. **文字列**（2026-12-18）：§4.8 のとおり（P12）。`str` は `&[u8]` の別名で ref と長さの2セル（64KB の制限に依存しない形）。スライスと `str` をフィールド・要素・戻り値に置ける（`RET2`）。範囲・`==`・`match`・`print`／`println`／`f"..."`。互換を壊す：`print_*` をなくし、ポートの標準は `write_str`・`millis` の2つにする（7 を置き換える）。ネイティブ関数の `str` は NUL 終端なしの「ポインタと長さ」。モジュールの version 2。

後で決めるもの（v1 では見送る）：

次の 5 つは §10 に案（未承認）をまとめた：ローカル変数の構造体・配列（A）、64KB 制限の解除（B）、実機への転送（C）、文字列の組み立て・if 式・ラベル付きの break（D）、複数のエラー（E）。

- ネイティブ番号の固定モード（§6.1）
- コルーチン `SUSPEND`（コンパイラが状態機械に変換し、状態は寿命の長いアリーナに置く）
- ローカル変数の構造体・配列（値スタックを RAM 領域の一部にして `LADDR` を追加）
- ポインタと `new T`（`ALLOC` を使う）
- 決まった大きさのバッファへの文字列の組み立て（数値の書式を含む）、if 式、ラベル付きの break
- 64KB 制限（`PUSH_ROM`・`GADDR`・globals_size・rom_size が u16）の解除（RP2350 の RAM を大きなバッファに使うため。§4.8 の値の形はこれに依存しない）
- i64（タイムスタンプ用）
- 外部から受け取るバイトコードの署名検証
- コンパイラが複数のエラーを出す（エラーから立ち直る処理。言語サーバーの診断も増える）
- 実機への転送（`pps upload`：USB シリアルで NSH に `.ppb` を送る）

済んだもの：比較＋分岐の融合命令は P5 で出現頻度を測り、P6 の段階2で入れた（§8）。

## 10. 次の候補（P13〜P16、未承認の案）

2026-12-18 に、§9 の「後で決めるもの」から次の 5 つ（A〜E）を選び、案をまとめました。**どれもまだユーザーの了承を得ていません。**
実装を始める前に、各案の「確認すること」をユーザーに聞き、決まったら §9 の「決定済み」に移して、§4・§8 と spec/bytecode.md に組み込みます。
案の中の「おすすめ」は、まとめたときの提案です。

おすすめの順：**P13 = A＋B**（どちらも RAM の使い方とモジュール形式を変えるので、version を 3 に上げるのを 1 回で済ませる）、
**P14 = C**、**P15 = D**、**P16 = E**。D と E は VM を変えないので、ほかと並べて進めてもかまいません。

| 案 | 内容 | 変えるもの | version |
| --- | --- | --- | --- |
| A | ローカル変数の配列・構造体 | 言語・VM（`LADDR`、関数表）・コンパイラ | 3 |
| B | 64KB の制限をなくす | モジュール形式・C の API・コンパイラ | 3 |
| C | 実機への転送（`pps upload`）と NuttX のファイルシステム | `pps`・NuttX のアプリと設定 | — |
| D | 文字列の組み立て・if 式・ラベル付きの break | 言語・コンパイラ・`std.pico` | — |
| E | コンパイラが複数のエラーを出す | コンパイラ・言語サーバー・プレイグラウンド | — |

### 10.1 A：ローカル変数の配列・構造体

今は配列・構造体の変数をグローバルにしか置けません（`docs/language.md` §15）。プレイグラウンドの多倍長の例（円周率・e）でも、
作業用の配列をすべてグローバルにしました。関数の中で `var buf: [u8; 64]`・`var p = P { x: 1, y: 2 }` と書けるようにします。

**置き場所（おすすめ）：RAM 領域の後ろから伸びる「フレーム領域」**

```
RAM 領域： | グローバル | アリーナ →        ← フレーム領域 |
           0                                          ram_size
```

- 関数ごとに、集約型のローカルのバイト数 `frame_size` を関数表に持たせます。`CALL`（`CALLI`・`pps_call` も）で、
  フレーム領域の先頭 `mtop` を `frame_size` だけ下げ、その範囲を 0 で埋めます。`RET*` で `funcs[f].frame_size` だけ戻します
  （関数の番号は呼び出しスタックのフレームにあるので、フレームの形 8 B は変えない）。
- `mtop - frame_size < arena_top` なら `PPS_E_STACK`、`ALLOC` で `arena_top + size > mtop` なら `PPS_E_OOM` です。
  `pps_call` の入口で `mtop = ram_size` にします（`pps_vm` に `mtop` の 4 B が増える。§1 の 128 B 以下は保てる）。
- 新しい opcode **`LADDR u16 off`（0x1B、`( -- ref )`）**：ref = `mtop` + off（今の関数のフレームの中）。検証で off < frame_size を確かめます。
  ref は RAM 領域の普通の位置なので、`LD*`・`ST*`・`IDX`・`MCOPY`・`pps_mem_rw` はそのまま使えます。
- 関数表のエントリは 8 B に空きがないので、**12 B にします**（code_off u32、n_args u8、n_locals u8、max_stack u8、n_ret u8、
  frame_size u16、reserved u16）。version 3。
- 再帰でも呼び出しごとに別の領域になります。値スタック（`LDL` など）の速さは変わりません。
- §9 の元の案（値スタックを RAM 領域の一部にする）と比べると、値スタックと ref の意味を変えずに済み、`LDL` も遅くなりません。

**言語**

- `var a: [T; N]`（0 で埋める）、`var p: S`、`var p = S { ... }`、`var a = [e1, e2]`（型が決まるとき）、`var a: [T; N] = [...]` を
  ローカルに書けます。丸ごとの代入（`a = b`、`MCOPY`）、要素・フィールドの読み書き、`&a`・`&mut a`・範囲 `a[i..j]` も使えます。
- 引数として配列・構造体を値で渡す機能は入れません（今までどおり参照で渡す）。戻り値も同じです。

**参照が無効にならないための規則（要確認）**

今は「参照はグローバルか ROM しか指さないので無効にならない」（§4.7、`docs/language.md` §9）と約束しています。
ローカルを指す参照が関数の外に出ると、その約束が壊れます。案は次の 3 つです。

1. **おすすめ：コンパイラが「ローカル由来」を追う**。
   - `&ローカル`・`ローカル[i..j]` と、それを入れたローカル変数の値を「ローカル由来」とします。
   - ローカル由来の値は、引数として渡すこと、同じ関数のローカル変数に入れることだけができます。グローバル・フィールド・要素に入れたり、
     戻り値にしたりするとコンパイルエラーです。
   - 引数で受けた参照・スライスは、ローカル由来かもしれないものとして扱います。そのため、グローバル・フィールド・要素には入れられません
     （**互換を壊す**。今は `var g: &[u8]` に引数を入れられる）。
   - 戻り値にするのはかまいません。呼び出し側では、引数にローカル由来の値が 1 つでもあれば、戻り値もローカル由来とします
     （Rust の寿命の省略と同じ考え方）。
2. 型に印を付ける（`&'static` のようなもの）。表せることは多いが、言語が重くなる。
3. ローカルの集約型からは参照を作れないことにする。いちばん簡単だが、`uart_read(&mut buf)` のようにネイティブ関数にローカルのバッファを
   渡せず、効き目が小さい。

**確認すること**

- 置き場所はフレーム領域でよいか（§9 の元の案ではなく）。
- 参照の規則は 1〜3 のどれか。1 なら、引数の参照をグローバルに入れられなくなる互換の破れを受け入れるか。
- 構造体リテラル・配列リテラルの一時的な値（`f(&P { x: 1, y: 2 })`）もフレーム領域に置くか（おすすめ：置く）。

**見込み**：VM の Flash は +60〜100 B（`LADDR`、`CALL`・`RET` での `mtop` の上げ下げ、検証）、`pps_vm` は +4 B。

### 10.2 B：64KB の制限をなくす

§9 のとおり、`globals_size`・`rom_size`（ヘッダ）、`PUSH_ROM`・`GADDR` のオペランド、グローバルのエクスポート表の off・size が u16 なので、
グローバルと ROM はどちらも 64KB までです。Pico 2 W で Lua に 200KB を割り当てても足りないことがあった、という使い方に応えるため、これをなくします。
§4.8 の値の形（ref と長さの 2 セル、u32）は変えません。

**案（おすすめ）：opcode を増やさない**

- **ヘッダを 32 B にします**（version 3）：

  | オフセット | 型 | フィールド |
  | --- | --- | --- |
  | 0 | u8[4] | magic `"PPB0"` |
  | 4 | u16 | version（3） |
  | 6 | u16 | flags |
  | 8 | u16 | n_funcs |
  | 10 | u16 | n_natives |
  | 12 | u16 | n_exports |
  | 14 | u16 | n_gexports |
  | 16 | u32 | globals_size |
  | 20 | u32 | rom_size |
  | 24 | u32 | code_size |
  | 28 | u32 | reserved（0） |

- **64KB より先の番地は `PUSH_I32` で積みます**。ROM の ref は `0x80000000 | off`、RAM の ref は off そのものなので、
  `PUSH_ROM`・`GADDR` は 64KB までの短い形として残し、その先はコンパイラが `PUSH_I32` を出します（範囲は実行時の ref の検査で確かめる）。
- `LDG`・`STG` の u16 はセル番号なので 256KB まで届きます。スカラーのグローバルは先頭に並ぶので足ります。
- `IDX u16 size`・`BCHK u16 len`・`MCOPY u16 size` に入らない大きさは、コンパイラが `MUL`＋`ADD`、`PUSH_I32`＋`BCHKV`、
  何回かの `MCOPY`（またはループ）にします。
- グローバルのエクスポート表のエントリを 12 B（name_hash u32、off u32、size u32）にします。
- C の API：`pps_find_global(..., uint32_t *size)`・`pps_global_ptr(vm, off, uint32_t size)`（u16 → u32。互換を壊す）。
  `pps_config.ram_size` はすでに u32 です。ポート（posix・NuttX・template・ブラウザ `web/vm/`）と 3 言語のバインドを合わせます。
- 言語：配列の要素数 N の上限を 2^31 − 1 にします（型の大きさは u32 で計算し、溢れたらコンパイルエラー）。
- A のフレーム領域の `frame_size` は u16 のまま（1 つの関数のローカルの集約型は 64KB まで）にします。
- NuttX のポートの RAM 領域の大きさは、今の Kconfig の `CONFIG_PPS_RAM_SIZE`（既定 8192）で 64KB より大きくできるようにします（上限の検査を合わせる）。

**確認すること**

- `PUSH_ROM`・`GADDR` を広げず `PUSH_I32` で済ませる案でよいか（ほかの案：オペランドを u32 にした `PUSH_ROM_W`・`GADDR_W` を足す。速さは同じで opcode が 2 つ増える）。
- C の API の u16 → u32 の互換の破れを受け入れるか。
- A と同じ version 3 にまとめるか。

**見込み**：VM の Flash は +10〜30 B（ヘッダの読み取りが広くなる）。`pps_vm` は変わらない。

### 10.3 C：実機への転送（`pps upload`）と NuttX のファイルシステム

今は実機でスクリプトを変えるたびに UF2 を作り直しています。また、2026-12-18 の実機の確認（`bench/results/2026-12-18-rp2350-p12.md`）では、
UF2 に書き込めるファイルシステムがなく、`pps FILE` を確かめられませんでした。

**NuttX の側**

- `pps recv` コマンドを NuttX のアプリに足します。標準入力から、長さと CRC32 の付いた base64 の行を受け取ります。
  - `pps recv -`：RAM のバッファ（`CONFIG_PPS_RECV_SIZE`、既定 16KB）に受けて、そのまま実行する。ファイルシステムは要らない
  - `pps recv PATH`：ファイルに書く（後で `pps PATH` で実行）
- 実機向けの設定（`usbnsh`）で tmpfs を有効にし、`/tmp` にマウントします（RAM の上なので電源を切ると消える）。

**PC の側**：`pps upload <in.pico|in.ppb>... [--port PORT] [--run [EXPORT]] [--save PATH]`

- `.pico` なら `-g` でコンパイルし、シリアルポート（Linux の既定は `/dev/ttyACM0`）を開いて、NSH に `pps recv` を送り、続けて本体を送ります。
- `--run` なら、実行した出力を `nsh> ` が出るまで画面に流します。トラップの pc は、手元の `.ppd` でソースの位置とバックトレースにして表示します
  （マイコンにデバッグ情報を置かずに済む）。
- Rust のクレートは外部の依存を持たない方針なので、シリアルポートは普通のファイルとして開き、raw モードには `stty` を呼びます（Linux・macOS）。

**確認すること**

- 転送の方式は自前の `pps recv`（base64＋CRC32）でよいか（ほかの案：NuttX の zmodem（`sz`・`rz`）。PC に lrzsz が要る）。
- 対応する PC の OS（おすすめ：Linux と macOS。Windows は後で）。
- 電源を切っても残るファイルシステム（Flash の上の littlefs など）も入れるか（おすすめ：今回は tmpfs だけ）。
- `pps recv` のバッファの既定の大きさ。

**テスト**：プロトコルを NuttX の sim（標準入出力がコンソール）で確かめ、PC の側はパイプでつないだ偽の機器を相手にテストします。VM は変えません。

### 10.4 D：文字列の組み立て・if 式・ラベル付きの break

どれもコンパイラ（と `std.pico`）だけで実現でき、VM は変えません。

**決まった大きさのバッファへの文字列の組み立て**

```
var buf: [u8; 32]
var s = format(&mut buf, "T=", t, " C")     // 書いた部分を str で返す
var s2 = format(&mut buf, f"{x:04x} {y:5}")
```

- 組み込み `format(buf: &mut [u8], ...) -> str`：引数は `print` と同じ（`f"..."` も）。バッファに書き、書いた部分のスライスを返します。
  入りきらない分は**切り捨てる**（おすすめ。ほかの案：トラップ）。
- `std.pico` に、バッファと位置を受け取る `fmt_str`・`fmt_i32`・`fmt_u32` を pico-pico-script で書きます（使うときだけ入る）。
  f32 は、ポートが任意で用意するネイティブ関数 `fmt_f32` に任せます。
- **書式の指定**を `f"..."` の `{式:指定}` に足し、`print` でも `format` でも使えるようにします：幅（`{x:5}`）、0 で埋める（`{x:05}`）、
  16 進（`{x:x}`・`{x:X}`）、2 進（`{x:b}`）。f32 の小数の桁数（`{f:.2}`）は `write_f32`・`fmt_f32` に桁数を渡す形にするかどうか、要確認。

**if 式**

```
var speed = if fast { 10 } else { 2 }
led_set(0, if n > 0 { true } else { false })
```

- `if 条件 { 式 } else { 式 }`：波かっこの中は式 1 つだけ（おすすめ。文の並びの最後を値にする形は入れない）。`else` は必須で、
  `else if` を続けられます。両方の枝の型が同じでなければなりません。
- 文の先頭に書いた `if` は今までどおり if 文です。

**ラベル付きの break・continue**

```
outer: for y in 0..H {
    for x in 0..W {
        if map[y][x] == 0 { break outer }
    }
}
```

- `名前:` を `while`・`for`・`loop` の前に書き、`break 名前`・`continue 名前` で外側のループを抜けます（おすすめ。文字リテラルの `'` とぶつかる
  `'outer` の形は使わない）。文の先頭の `名前 :` はほかの構文と重なりません（変数の宣言は `var` で始まるため）。

**確認すること**：組み込みの名前（`format`）、入りきらないときの扱い、書式の指定の範囲（f32 の桁数を含む）、if 式の波かっこの中を式 1 つに限るか、ラベルの書き方。

### 10.5 E：コンパイラが複数のエラーを出す

今は最初のエラーで止まり（§5）、言語サーバーの診断も 1 件です（§5.1）。

- **構文解析**：エラーが起きたら、次の文の区切り（改行・`;`）、閉じ波かっこ、トップレベルの予約語（`fn`・`var`・`const`・`struct`・`enum`・
  `extern`・`export`）まで読み飛ばして続けます。
- **意味解析**：エラーの式に「エラー型」を付け、それを使う式ではエラーを重ねて出さないようにします。関数の本体ごとに続けます。
- 出す数の上限は既定 20 件（`--max-errors N`）。終了コードは今までどおり 1 です。
- 言語サーバーは、すべての診断をファイルごとに返します（開いているほかの文書にも返す）。プレイグラウンドは複数のエラーの行に印を付けます
  （`ppsc-wasm` の JSON のエラーを配列にする）。
- 続けて解析できる範囲が広がるので、ホバー・定義へ移動・補完も、エラーの後ろの部分で効くようになります。
- テスト：`tests/compiler/errors/` は今までどおり最初のエラーを確かめ、複数のエラー（とエラーを重ねないこと）のテストを足します。

**確認すること**：上限の既定値、エラーの後の警告やコード生成をどこまで続けるか（おすすめ：エラーが 1 つでもあれば `.ppb` は書かない）。

### 10.6 フェーズの完了条件の案

| フェーズ | 内容 | 完了条件（案） |
| --- | --- | --- |
| P13 | A＋B（version 3） | ローカルの配列・構造体（再帰・参照・範囲・リテラル）にゴールデン・e2e・型エラー（参照が外に出る例を含む）のテストがある。`LADDR`・12 B の関数表・32 B のヘッダ・フレーム領域の溢れ（`PPS_E_STACK`）・アリーナとの衝突に `tests/vm/` のテスト（拒否されるべきモジュールを含む）がある。64KB を超えるグローバル・ROM の表を読み書きする e2e がある（posix）。C の API の変更をポート・3 言語のバインド・`web/vm/` に入れる。プレイグラウンドの多倍長の例を、ローカルの配列を使う形に直す。VM の Flash と `pps_vm` を測って `bench/README.md` に記録（§1 の目標の内） |
| P14 | C | `pps recv` を NuttX の sim で確かめるテストと、`pps upload` を偽の機器で確かめるテストがある。実機の設定で tmpfs が使え、`pps FILE` を実機で確かめる手順を `vm/port/nuttx/README.md` に書く |
| P15 | D | `format`・書式の指定・if 式・ラベル付きの break にゴールデン・e2e・型エラーのテストがある。言語ガイド・VS Code の文法・プレイグラウンドを合わせる |
| P16 | E | 複数のエラーのテスト（コマンド・言語サーバー・プレイグラウンド）がある。エラーを重ねて出さないことのテストがある |

§9 の「後で決めるもの」のうち、ほかのもの（ネイティブ番号の固定モード、コルーチン、ポインタと `new T`、i64、署名検証）は、この節に入れていません。
