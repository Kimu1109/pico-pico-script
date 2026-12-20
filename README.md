# pico-pico-script

マイコン向けの軽量スクリプト言語です。スクリプト（`.pico`）は PC で Rust のコンパイラ `ppsc` がバイトコード（`.ppb`）にし、
マイコンの上では C99 で書いた小さなスタック VM が実行します。

**はじめての人は** [チュートリアル](docs/tutorial.md)（PC で試してから Pico 2 で LED・ボタン・シリアルのコマンド・センサー）と [`examples/`](examples/) へ。

**ブラウザで試す**：[プレイグラウンド](https://kimu1109.github.io/pico-pico-script/)（インストール不要。仮想の LED とボタンつき）

```pico
// blink.pico（delay_ms は標準 std/std.pico の関数、gpio_write はボードの入出力の共通の宣言 std/gpio.pico）
// with: std/std.pico
// with: std/gpio.pico
var count: u32 = 0

export fn tick() {
    gpio_write(0, count % 2 == 0)
    count += 1
    delay_ms(500)
}
```

## 特徴

- **小さい**：VM のコードは Flash 約 5.0 KB（4,955 B。Cortex-M33、`-Os`、f32 なし、検証器込み）、VM 本体の状態（`pps_vm`）は 112 B です。
  スタック・フレーム・グローバル変数の領域は、ホストが静的に渡します。VM は `malloc` も `printf` も使いません。
- **静的型付け、ヒープなし、GC なし**：型の誤りはすべてコンパイル時に見つかります（エラーは続けて既定で 20 個まで出す）。
  データはグローバル変数・ローカル変数（配列・構造体も）と ROM の表に置き、グローバルと ROM は 64KB を超えてもかまいません。
- **文字列**：`str` は場所と長さの組（コピーしない）で、範囲 `s[4..]`・`==`・`match`・`println(f"t={t}")` が使えます。
  出力はバッファを使わず、ポートは `write_str` を1つ用意するだけです。決まった大きさのバッファに組み立てる `format` と、
  `{x:04x}`・`{f:.2}` のような書式も使えます。
- **標準のライブラリ**：数学（C の cmath に当たる f32 の関数、libm のネイティブにも差し替えられる）、文字列と数値の変換、ビット・バイト列、
  CRC、時間（`delay_ms`・`micros`・周期の処理）、入力（`read_line`）、ボードの入出力の共通の宣言（GPIO・I2C・SPI・UART・ADC・PWM）。
  どれも使う関数だけがモジュールに入ります（`std/`）。
- **書きやすさ**：`enum`・`match`・`for`・参照とスライス・関数の値・if 式・ラベル付きの `break` があります（`docs/language.md`）。
- **安全**：ロード時にバイトコードを検査します。範囲外の添字・0 での割り算などは**トラップ**になってスクリプトが止まるだけで、
  ホストのメモリは壊れません（検査を省く `PPS_TRUSTED_BYTECODE` もあります）。
- **Flash から直接実行（XIP）**：モジュールを RAM にコピーせずに実行できます。
- **安いネイティブ関数呼び出し**：C・C++・Rust の関数を、表を引くだけの仕組みでつなげます（`bind/README.md`）。
- **デバッグ情報**：`ppsc -g` で別ファイルの `.ppd` を出し、トラップの位置と呼び出し元をソースの行で示せます。
- **道具**：まとめたコマンド `pps`（build・check・run・upload・dis・asm・bind）、言語サーバー `pps lsp` と VS Code の拡張、
  CI が作る RP2350（Pico 2）向けの UF2、ブラウザで動くプレイグラウンド（コンパイラと VM を WebAssembly に）。
  `pps upload` で、UF2 を作り直さずに USB シリアルで実機（NuttX）へスクリプトを送って実行できます。

Lua 5.4 との比較（`bench/README.md`、P12 の時点の計測）：Flash は Lua（32 ビット設定、パーサなし）のリンク後 69,708 B に対して pps は 4,904 B。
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

`pps run` は C の VM で作った PC 用のホスト `pps_run`（上の CMake のビルドで `build/vm/pps_run` にできる）を呼びます。
`pps_run` が用意するネイティブ関数は標準の `write_str`・`millis`・`delay_ms`・`micros`、`write_f32`・`fmt_f32`、
入力の `read_byte`（標準入力から）、ボードの入出力（`std/gpio.pico` など。試験用の偽の機器につながる）とテスト用のものです
（プレイグラウンドには仮想の LED・ボタンと入力欄があります）。

```sh
pps run hello.pico            # -g でコンパイルして、pps_run で export fn main を 1 回呼ぶ
pps build hello.pico -g       # hello.ppb とデバッグ情報 hello.ppd
pps check hello.pico          # 型検査だけ（エラーは見つけた順に 20 個まで。--max-errors N で変える）
pps dis hello.ppb             # 逆アセンブル（隣の .ppd があればソースの行も）
pps upload hello.pico --run   # USB シリアルで実機（NuttX の NSH）に送って実行（Linux・macOS・Windows。vm/port/nuttx/README.md）
```

一緒にコンパイルするファイルは、スクリプトの行頭に `// with: ../std/std.pico` のように書きます（そのファイルからの相対パス）。
`print`・`println`・`format` を使うときは `std/std.pico` が要ります（自動では入りません）。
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
vm/          VM（C99）。include/ が公開ヘッダ、src/ が本体、port/ が posix・nuttx・template のポートと、数学のネイティブのグルー（math）
compiler/    コンパイラ ppsc とバインド生成 ppsbind（Rust）
tools/       アセンブラ ppsasm、逆アセンブラ ppsdis、テスト用ツール（Rust）
bind/        ネイティブ関数のバインド（C++ ヘッダ、Rust の pps-native）とサイズ計測
std/         標準のライブラリ std.pico（write_str・millis・delay_ms・micros と print の書き出し）、std_f32.pico、数学の math.pico・math_f32.pico・math_libm.pico、
             文字列の str.pico、ビットの bits.pico、CRC の crc.pico、時間の time.pico、入力の io.pico、
             ボードの入出力の gpio.pico・i2c.pico・spi.pico・uart.pico・adc.pico・pwm.pico（エラーの名前は hal.pico）
spec/        バイトコード・デバッグ情報・文法の仕様
examples/    サンプル（LED・ボタン・シリアルのコマンド・I2C・ADC・PWM・周期の処理・CRC。ctest の examples.* が PC で動かす）
docs/        設計書・言語ガイド・チュートリアル・移植の手引き
tests/       VM・コンパイラ・e2e・バインド・ファジング・数学（C の libm との比較）のテスト
editors/     VS Code の拡張（editors/vscode）
web/         プレイグラウンド（wasm のコンパイラと VM、ページ）
bench/       Flash・RAM・速さの計測と Lua との比較
```

## 状態

DESIGN.md §8 のフェーズ P0〜P20（VM、アセンブラ、コンパイラ、バインド、NuttX ポート、Lua との比較、高速化、
言語仕様 v1、関数値、デバッグ情報、ツールチェーン、プレイグラウンド、文字列、ローカルの配列・構造体と 64KB の制限の解除、
実機への転送、`format`・書式・if 式・ラベル付きの break、複数のエラー、`pps upload` の Windows 対応、数学のライブラリ、
待つ・時間・入力、ボードの入出力）まで済んでいます。

2026-12-20 に Pico 2 W（RP2350）で、セルフテスト（43 件）・`pps upload`・ボードの入出力の一部（GPIO・UART1 を開く・ADC）を
確かめました（`bench/README.md`）。Windows での `pps upload`、SPI・UART・I2C を配線した確認、PWM の波形はまだです。
後で決めるもの（i64、コルーチン、ポインタと `new T`、ネイティブ番号の固定モード、署名検証など）は
DESIGN.md §9 にあります。
