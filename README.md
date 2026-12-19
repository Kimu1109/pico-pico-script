# pico-pico-script

マイコン向けの軽量スクリプト言語です。スクリプト（`.pico`）は PC で Rust のコンパイラ `ppsc` がバイトコード（`.ppb`）にし、
マイコンの上では C99 で書いた小さなスタック VM が実行します。

**ブラウザで試す**：[プレイグラウンド](https://kimu1109.github.io/pico-pico-script/)（インストール不要。仮想の LED とボタンつき）

```pico
// blink.pico（led_set と delay_ms はホストが用意するネイティブ関数）
extern fn led_set(on: bool)
extern fn delay_ms(ms: u32)

var count: u32 = 0

export fn tick() {
    led_set(count % 2 == 0)
    count += 1
    delay_ms(500)
}
```

## 特徴

- **小さい**：VM のコードは Flash 約 4.7 KB（Cortex-M33、`-Os`、f32 なし）、VM 本体の状態（`pps_vm`）は 108 B です。
  スタック・フレーム・グローバル変数の領域は、ホストが静的に渡します。VM は `malloc` も `printf` も使いません。
- **静的型付け、ヒープなし、GC なし**：型の誤りはすべてコンパイル時に見つかります。データはグローバル変数と ROM の表に置きます。
- **文字列**：`str` は場所と長さの組（コピーしない）で、範囲 `s[4..]`・`==`・`match`・`println(f"t={t}")` が使えます。
  出力はバッファを使わず、ポートは `write_str` を1つ用意するだけです。
- **安全**：ロード時にバイトコードを検査します。範囲外の添字・0 での割り算などは**トラップ**になってスクリプトが止まるだけで、
  ホストのメモリは壊れません（検査を省く `PPS_TRUSTED_BYTECODE` もあります）。
- **Flash から直接実行（XIP）**：モジュールを RAM にコピーせずに実行できます。
- **安いネイティブ関数呼び出し**：C・C++・Rust の関数を、表を引くだけの仕組みでつなげます（`bind/README.md`）。
- **デバッグ情報**：`ppsc -g` で別ファイルの `.ppd` を出し、トラップの位置と呼び出し元をソースの行で示せます。
- **道具**：まとめたコマンド `pps`（build・check・run・upload・dis・asm・bind）、言語サーバー `pps lsp` と VS Code の拡張、
  CI が作る RP2350（Pico 2）向けの UF2、ブラウザで動くプレイグラウンド（コンパイラと VM を WebAssembly に）。

Lua 5.4 との比較（`bench/README.md`）：Flash は Lua（32 ビット設定、パーサなし）のリンク後 69,708 B に対して pps は 4,904 B。
RP2350（Pico 2、150 MHz）での実行時間は、pps ÷ Lua でループ 0.998、構造体 0.65、ネイティブ呼び出し 0.32 です。

## はじめかた

必要なもの：C コンパイラ、CMake、Rust（cargo）。

```sh
cmake -S . -B build -DPPS_ENABLE_F32=ON
cmake --build build
ctest --test-dir build --output-on-failure
```

PC の道具は1つのコマンド `pps` にまとまっています（DESIGN.md §5.1）。`cargo install --path compiler` で入れるか、
`cargo run -q -p ppsc --bin pps -- ...` で使います。

```sh
pps run hello.pico            # -g でコンパイルして、C の VM のホスト pps_run で export fn main を呼ぶ
pps build hello.pico -g       # hello.ppb とデバッグ情報 hello.ppd
pps check hello.pico          # 型検査だけ（エラーは見つけた順に 20 個まで。--max-errors N で変える）
pps dis hello.ppb             # 逆アセンブル（隣の .ppd があればソースの行も）
pps upload hello.pico         # USB シリアルで実機（NuttX の NSH）に送って実行（vm/port/nuttx/README.md）
```

一緒にコンパイルするファイルは、スクリプトの行頭に `// with: ../std/std.pico` のように書きます（そのファイルからの相対パス）。
`pps run` は `pps_run` を `$PPS_RUN`、`pps` と同じディレクトリ、`./build/vm/`、`PATH` の順に探します。

## 資料

| 読みたいこと | 資料 |
| --- | --- |
| 言語の書き方（例つき） | [`docs/language.md`](docs/language.md) |
| 新しいマイコン・OS に移す | [`docs/porting.md`](docs/porting.md)、雛形は [`vm/port/template/`](vm/port/template/) |
| 設計・言語仕様（正）・実装フェーズ | [`docs/DESIGN.md`](docs/DESIGN.md) |
| バイトコードとモジュール形式 | [`spec/bytecode.md`](spec/bytecode.md)、文法は [`spec/grammar.ebnf`](spec/grammar.ebnf) |
| デバッグ情報 `.ppd` とバックトレース | [`spec/debug.md`](spec/debug.md) |
| ネイティブ関数のバインド（C・C++・Rust） | [`bind/README.md`](bind/README.md) |
| アセンブラ・逆アセンブラと VM のテスト | [`tools/README.md`](tools/README.md) |
| コンパイラとそのテスト | [`compiler/README.md`](compiler/README.md) |
| NuttX（RP2350 など）で動かす | [`vm/port/nuttx/README.md`](vm/port/nuttx/README.md) |
| VS Code の拡張（色付け・言語サーバー） | [`editors/vscode/README.md`](editors/vscode/README.md) |
| プレイグラウンド（ブラウザ版）のビルド | [`web/README.md`](web/README.md) |
| 大きさと速さの計測結果 | [`bench/README.md`](bench/README.md) |
| ファジング | [`tests/fuzz/README.md`](tests/fuzz/README.md) |

## ディレクトリ

```
vm/          VM（C99）。include/ が公開ヘッダ、src/ が本体、port/ が posix・nuttx・template のポート
compiler/    コンパイラ ppsc とバインド生成 ppsbind（Rust）
tools/       アセンブラ ppsasm、逆アセンブラ ppsdis、テスト用ツール（Rust）
bind/        ネイティブ関数のバインド（C++ ヘッダ、Rust の pps-native）とサイズ計測
std/         標準のライブラリ std.pico（write_str・millis と print の書き出し）、std_f32.pico
spec/        バイトコード・デバッグ情報・文法の仕様
docs/        設計書と開発者向けの資料
tests/       VM・コンパイラ・e2e・バインド・ファジングのテスト
editors/     VS Code の拡張（editors/vscode）
web/         プレイグラウンド（wasm のコンパイラと VM、ページ）
bench/       Flash・RAM・速さの計測と Lua との比較
```

## 状態

DESIGN.md §8 のフェーズ P0〜P11（VM、アセンブラ、コンパイラ、バインド、NuttX ポート、Lua との比較、高速化、
言語仕様 v1、関数値、デバッグ情報、ツールチェーン、プレイグラウンド）まで済んでいます。
