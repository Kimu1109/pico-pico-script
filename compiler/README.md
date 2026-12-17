# compiler — ppsc（pico-pico-script コンパイラ）

Cargo クレート `ppsc` です。`.pico` を `.ppb` にコンパイルします（docs/DESIGN.md §4・§5）。
opcode 表・`.ppb` の書き出し・max_stack の計算・逆アセンブラは `ppstools`（`tools/`）のものを使います。

```sh
cargo run -q -p ppsc -- prog.pico -o prog.ppb            # コンパイル
cargo run -q -p ppsc -- prog.pico --disasm               # 逆アセンブル結果を表示（-o と併用可）
cargo run -q -p ppsc -- main.pico gpio.pico -o prog.ppb  # 複数入力（宣言を指定順につなげて1つのモジュールに、§5）
build/vm/pps_run prog.ppb                                # 実行（export fn main を呼ぶ）
cargo run -q -p ppsc --bin ppsbind -- gpio.pico -o gpio_bind.c --table gpio_natives [--header gpio_bind.h]
                                                         # extern fn の宣言から C のバインドを生成（bind/README.md）
```

エラーは `file:line:col: error: ...` の形で、最初の1つで止まります。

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
- **`LDF32`**（P6 段階2）：`LDL idx` の直後の `LD32 off` は `LDF32 idx, off` にまとめます（間にラベルがないときだけ）。
  使い回した要素の番地からフィールドを読むところ（`ps[i].vx`）がこの形になります。トラップの位置は `LDF32` になります。

## テスト

| 場所 | 内容 | ランナー |
| --- | --- | --- |
| `tests/compiler/NAME.pico` + `NAME.dis` | ゴールデン：`--disasm` の出力と比べる | `ppsctest golden FILE`（`PPS_BLESS=1` で期待値を書き直す） |
| `tests/compiler/errors/NAME.pico` | 型エラー：`// error: LINE:COL: MESSAGE` と一致すること | `ppsctest error FILE` |
| `tests/e2e/NAME.pico` | コンパイルして `pps_run` で実行し、`// expect:` 行と標準出力を比べる | `ppsctest e2e --pps-run PATH --work DIR FILE` |

e2e の指示：`// expect: TEXT`（標準出力の1行）、`// trap: NAME`（そのトラップで止まること。`BOUNDS` `DIV0` など）、
`// load: NAME`（ロードでそのエラーになること。sig の不一致の `BADMOD` など）、
`// entry: NAME`（呼ぶエクスポート。省略時は `main`）、`// requires: f32` / `!f32` / `bind`。
`bind` は C・C++・Rust でバインドしたテスト用のネイティブ（`tests/bind/`）が pps_run に入っていること
（CMake の `PPS_BIND_TESTS`、既定 ON）。

どのテストでも `// with: FILE` で入力ファイルを足せます（複数入力。パスはテストのファイルからの相対）。
`tests/*/inc/` に置いたファイルはテストとして登録されません。型エラーの位置が2つめ以降のファイルにあるときは
`// error: FILE:LINE:COL: MESSAGE` と書きます（FILE は `// with:` に書いたとおり）。

`ctest` はこの3種類をファイルごとに `compiler.golden.*`・`compiler.error.*`・`e2e.*` として登録します。
`cargo test` でもゴールデンと型エラーを回し、さらに全テストのソースを切り詰めたり1文字壊したりしたものを
コンパイルして、パニックしないことを確かめます（`tests/no_panic.rs`）。

## 仕様に書かれていない点の扱い

型の付いていない整数定数、f32 ⇔ 整数の変換、配列・構造体の丸ごとの代入、ローカル変数の名前の制限は DESIGN.md §4 に書きました。
そのほかは次のように実装しています。

- **`as` の左辺が型の付いていない定数**で、変換先の型に収まる場合はその型の定数になります（`0xFFFF_FFFF as u32`）。
  収まらない場合は `i32` として扱ってから変換します（`300 as u8` は 44、`-1 as u32` は 0xFFFFFFFF）。
- 単項 `-` は符号なし整数型にも使えます（ラップ）。
- 狭い整数型を返すネイティブ関数の戻り値は、`SEXT*`/`ZEXT*` で拡張し直します（ホストの実装の誤りで不変条件が崩れないように）。
  `bool` を返すネイティブは 0 か 1 を返す必要があります。
- 呼び出していないネイティブ関数はネイティブ表に入れません（ホストに登録がなくてもロードできる）。
- 条件が定数の `if`（`if DEBUG { ... }`）は、通らない側のコードを出しません（型検査はします）。
  `while true` も条件の判定を出しません。
- グローバルの初期化式は宣言順に `__init` で実行します。型を省略したグローバルを、それより前のグローバルの初期化式から
  参照することはできません（型が決まっていないため）。
- `{ ... }` だけのブロック文を書けます。`else` は `}` の次の行に書いてもかまいません。
- 式・ブロックの入れ子は 256 段まで（二項演算子の連なりも1つ1段と数えます）。
- `for i in a..b` の終わり `b` は、定数でなければ入る前に 1 回だけ評価して名前のないローカルに置きます。
  `a..=b` で `b` が定数かつ型の最大値でなければ `a..b+1` と同じコードにします。ループ変数の型は `a`・`b` の型
  （両方が型の付いていない定数なら `i32`）です。
- `a.len` の `a` の添字の式は評価しません（長さは型で決まるため。`grid[f()].len` で `f` は呼ばれない）。
- `min`・`max`・`abs` は、2 回読む引数が定数やローカル変数でなければ一時ローカルに置きます。
  `trap(n)` の `n` は型の付いた定数（`const C: u8 = 7`）でもかまいません。
- 複数入力で同じファイルを2回指定すると、宣言が重なるので「already declared」のエラーになります。
- `ppsbind` の C 側の名前：サンクは `ppsb_TABLE_NAME`（`static`）、表は `TABLE` と `TABLE_count` です。
  宣言の1行目の末尾の `// ppsbind: CNAME` で呼ぶ C の関数名を変え、`// ppsbind: -> pps_status`
  （`// ppsbind: CNAME -> pps_status` も可）で、戻り値のない関数を `pps_status` を返す C の関数に結びます。
