# compiler — ppsc（pico-pico-script コンパイラ）

Cargo クレート `ppsc` です。`.pico` を `.ppb` にコンパイルします（docs/DESIGN.md §4・§5）。
opcode 表・`.ppb` の書き出し・max_stack の計算・逆アセンブラは `ppstools`（`tools/`）のものを使います。

```sh
cargo run -q -p ppsc -- prog.pico -o prog.ppb            # コンパイル
cargo run -q -p ppsc -- prog.pico --disasm               # 逆アセンブル結果を表示（-o と併用可）
cargo run -q -p ppsc -- main.pico gpio.pico -o prog.ppb  # 複数入力（宣言を指定順につなげて1つのモジュールに、§5）
cargo run -q -p ppsc -- prog.pico -o prog.ppb -g         # デバッグ情報 prog.ppd も書く（spec/debug.md。.ppb は変わらない）
build/vm/pps_run prog.ppb                                # 実行（export fn main を呼ぶ）
cargo run -q -p ppsc --bin ppsbind -- gpio.pico -o gpio_bind.c --table gpio_natives [--header gpio_bind.h]
                                                         # extern fn の宣言から C のバインドを生成（bind/README.md）
```

エラーは `file:line:col: error: ...` の形で、続けて解析して既定で 20 個まで出します（`--max-errors N`。DESIGN.md §5）。エラーがあれば `.ppb`・`.ppd` は書きません。

ネイティブ表には、宣言の型から計算した型シグネチャ `sig`（spec/bytecode.md §6）を入れます。

## 構成

| ファイル | 内容 |
| --- | --- |
| `src/lexer.rs` | 字句解析。改行を文の区切りとして出す（`(` `[` の中と、演算子で終わる行の後は捨てる） |
| `src/parser.rs` | 再帰下降の構文解析（式は優先順位クライミング）。文法は `spec/grammar.ebnf` |
| `src/compile.rs` | 名前の収集・構造体レイアウト・定数の評価・グローバルの配置・型検査・コード生成・モジュールの組み立て |
| `src/types.rs` | 型と、VM と同じ規則の定数畳み込み |
| `src/emit.rs` | 命令列・仮ラベル・到達可能性・ジャンプの短縮（rel8 で届けば `*_S`、収束するまで繰り返す） |
| `src/bind.rs`, `src/bin/ppsbind.rs` | C のバインドの生成器 ppsbind（DESIGN.md §6.1、使い方は `bind/README.md`） |
| `src/testing.rs`, `src/bin/ppsctest.rs` | テストランナー（下記） |

コード生成は文ごとに「式を型付きの木にする（このとき定数を畳み込む）→ スタックコードを出す」の順で行います。
`return`・`break` などの後ろの到達しないコードは出しません。関数の末尾に到達できるかどうかで、
値を返す関数の return 漏れ（§4.4）と、戻り値のない関数の末尾に `RET` を足すかを決めます。

## 最適化（DESIGN.md §8 の P6）

コードの意味（トラップの起きる文、評価順）は変えずに、実行する命令を減らします。

- **`while` の条件を末尾に置く**：`JMP 条件; 先頭: 本体; 条件: 真なら先頭へ`。1周のジャンプが1回になります。
  `continue` は条件へ飛びます。`while true` と `loop` は条件を出しません。
- **条件を値にしない**：`if`・`while` の条件の `&&`・`||`・`!` は、0/1 を積まずに直接ジャンプにします（短絡評価はそのまま）。
  整数・bool の `x == 0`・`x != 0` は `EQZ` を使わずに `JZ`・`JNZ` にします。f32 は `-0.0` があるのでしません。
- **要素の番地を使い回す**（DESIGN.md §4.6）：ローカル変数を添字にした最初の要素（`a[i]`、`a[i].f`、`a[i][j]` の `a[i]` まで）の番地を
  `TEEL` で名前のないローカルに残し、次からは `LDL` で読みます。添字のローカルに書いたとき（代入・`INCL`・`var` の初期化）、
  スコープを抜けたとき、ループの先頭（後ろ向きのジャンプの先）では捨て、前向きのジャンプの合流点ではすべての経路で使えるものだけを残します。
  1回しか使わない番地に `TEEL` を足さないよう、関数を2回生成します（1回目で使われた番地を調べ、2回目はそれだけを残す）。
- **比較＋分岐**（P6 段階2）：条件の整数・bool の比較（`==` `!=` `<` `<=` `>` `>=`）は、比較命令と `JZ`・`JNZ` ではなく `BR_*` にします。
  偽で飛ぶときは逆の条件（`<` なら `BR_GE_*`）にします。`BR_*` は rel8 しかないので、届かなければ比較命令＋`JNZ` に戻します。
  f32 の比較は NaN があるので逆の条件にできず、今までどおりです。
- **のぞき穴の最適化**（2026-12-20、`src/emit.rs`）：間にラベルのない隣り合う命令だけを見ます。
  `STL n; LDL n` → `TEEL n`。`ADDI8 a; ADDI8 b` → `ADDI8 a+b`（0 なら消す）。何もしない演算（`PUSH_0` ＋ `ADD`・`SUB`・`OR`・`XOR`・
  シフト、`PUSH_1` ＋ `MUL`・`DIV_*`、`PUSH_I8 -1` ＋ `AND`）を消す。符号なしの `x / 2^k` → `SHR_U`、`x % 2^k` → `AND`。
  関数の入口（最初のラベル・ジャンプより前）の `PUSH_0; STL n` は、n が引数でなく、まだ書いていなければ出しません（ローカルは 0 で始まる）。
  入れ替えられる二項演算（`+` `*` `&` `|` `^` `==` `!=`）は、左が定数なら右に回して `ADDI8` などを使えるようにします。
- **使われない宣言を入れない**（DESIGN.md §4.6）：1 回目のコンパイルで、関数ごとに名前を引いたグローバル変数・`const` を集め、
  使われないもの（グローバル変数は `export var` でなく初期化式に副作用のないものだけ）を 2 回目に外します（使われない関数と同じ仕組み）。
- **`LDF32`**（P6 段階2）：`LDL idx` の直後の `LD32 off` は `LDF32 idx, off` にまとめます（間にラベルがないときだけ）。
  使い回した要素の番地からフィールドを読むところ（`ps[i].vx`）がこの形になります。トラップの位置は `LDF32` になります。

## テスト

| 場所 | 内容 | ランナー |
| --- | --- | --- |
| `tests/compiler/NAME.pico` + `NAME.dis` | ゴールデン：`--disasm` の出力と比べる | `ppsctest golden FILE`（`PPS_BLESS=1` で期待値を書き直す） |
| `tests/compiler/errors/NAME.pico` | 型エラー：最初のエラーが `// error: LINE:COL: MESSAGE` と一致すること（上限 1 でも 20 でも同じこと） | `ppsctest error FILE` |
| `tests/compiler/multi/NAME.pico` | 複数のエラー（DESIGN.md §5）：集めたエラーが `// error:` 行（1 行以上）と順も数も一致すること。`// max-errors: N` で上限を変える | `ppsctest errors FILE` |
| `tests/e2e/NAME.pico` | コンパイルして `pps_run` で実行し、`// expect:` 行と標準出力を比べる | `ppsctest e2e --pps-run PATH --work DIR FILE` |

e2e の指示：`// expect: TEXT`（標準出力の1行）、`// trap: NAME`（そのトラップで止まること。`BOUNDS` `DIV0` など）、
`// load: NAME`（ロードでそのエラーになること。sig の不一致の `BADMOD` など）、
`// entry: NAME`（呼ぶエクスポート。省略時は `main`）、`// requires: f32` / `!f32` / `bind`、
`// args: ...`（pps_run に渡すオプション。`--set NAME=V` は __init の後・呼ぶ前に export var の先頭 4 バイトに書き、
`--get NAME` は呼んだ後に export var のバイトを `NAME: 01 02 ...` と表示する）、
`// where: TEXT`（トラップしたときに pps_run が表示する位置とバックトレースの行。`at 関数 (ファイル:行:列)`・
`called from …` を順に）。e2e は `.ppd` も書くので、pps_run はソースの位置で表示します。
ゴールデンに `// debug: ppd` と書くと、デバッグ情報も `NAME.ppd` と比べます（`tests/compiler/debug.pico`）。
`bind` は C・C++・Rust でバインドしたテスト用のネイティブ（`tests/bind/`）が pps_run に入っていること
（CMake の `PPS_BIND_TESTS`、既定 ON）。

どのテストでも `// with: FILE` で入力ファイルを足せます（複数入力。パスはテストのファイルからの相対）。
`tests/*/inc/` に置いたファイルはテストとして登録されません。型エラーの位置が2つめ以降のファイルにあるときは
`// error: FILE:LINE:COL: MESSAGE` と書きます（FILE は `// with:` に書いたとおり）。

`ctest` はこの4種類をファイルごとに `compiler.golden.*`・`compiler.error.*`・`compiler.errors.*`・`e2e.*` として登録します。
`cargo test` でもゴールデンと型エラー・複数のエラーを回し、さらに全テストのソースを切り詰めたり1文字壊したりしたものを
コンパイルして、パニックしないことを確かめます（`tests/no_panic.rs`）。

## 実装の詳細（意味の変わらないもの）

仕様に書かれていなかった点のうち、書いたプログラムの意味に関わるもの（`as` と型の付いていない定数、入れ子の上限、
評価の回数と順、関数の番号など）は DESIGN.md §4.11 に移しました。ここには、コードの選び方など、意味の変わらない実装の詳細を残します。

- 狭い整数型を返すネイティブ関数の戻り値は、`SEXT*`/`ZEXT*` で拡張し直します（§4.11）。
- 条件が定数の `if` は通らない側のコードを出さず、`while true` も条件の判定を出しません。
- `for i in a..b` の終わり `b` は、定数でなければ入る前に評価して名前のないローカルに置きます。
  `a..=b` で `b` が定数かつ型の最大値でなければ `a..b+1` と同じコードにします。
- `min`・`max`・`abs` は、2 回読む引数が定数やローカル変数でなければ一時ローカルに置きます。
- `match` のコード：パターンが 3 つ以上で、値の幅（最大 − 最小 + 1）が 255 以下、`TSWITCH` の表の方が比較の連なり
  より小さくなる見込みのとき `TSWITCH`、それ以外は比較＋分岐の連なりです。範囲 `a..=b` は `(x - a) <= (b - a)`
  （符号なし）の 1 回の比較にします。
- 初期値のリテラルの要素がすべて定数なら ROM の像から `MCOPY` します（0 だけなら何も書きません。RAM は 0 で始まるため）。
  そうでなければ要素ごとに書き、0 の定数の要素は書きません。代入のリテラルは要素ごとにすべて書きます（要素がすべて定数でスカラーが 5 個以上なら ROM の像から `MCOPY`）。
  代入先の番地の添字は一時ローカルに置きます。
- ROM の表は 4 バイト境界に置き、内容が同じ表は 1 つにまとめます。
- 定数の添字でもスライスの添字は `BCHKV` で検査します。
- スライスの値は ref・長さの順に 2 セル積みます（ローカル・グローバルも 2 つ続けて使います）。
- 関数の値の呼び出しは、引数を積んだ後に関数の値を積んで `CALLI` します。
- `export var` の `.gexport` のオフセットは、スカラーならセル番号 × 4、集約型なら RAM の中の位置です。
- `ppsbind` の C 側の名前：サンクは `ppsb_TABLE_NAME`（`static`）、表は `TABLE` と `TABLE_count` です。
  宣言の1行目の末尾の `// ppsbind: CNAME` で呼ぶ C の関数名を変え、`// ppsbind: -> pps_status`
  （`// ppsbind: CNAME -> pps_status` も可）で、戻り値のない関数を `pps_status` を返す C の関数に結びます。
