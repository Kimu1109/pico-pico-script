# pico-pico-script

マイコン向けの軽量スクリプト言語です。  
静的型付け & ヒープなし & GCなし  
事前コンパイル方式の言語で、実行時は事前に変換したバイトコードを小さなスタックVMが実行します。  
主な対象は Raspberry Pi Pico 2 の RP2350 で、NuttX の上で動かします。Cortex-M0+ 向けにもビルドできます。実機で動作を確かめているのは Pico 2 W です。

## はじめての人へ

[チュートリアル](docs/tutorial.md)と [`examples/`](examples/)

## ブラウザで試す

[プレイグラウンド](https://kimu1109.github.io/pico-pico-script/)  
インストール不要で、コンパイラと VM を WebAssembly で動かします。仮想の LED とボタンもあります。

## サンプルプログラム

`examples/blink.pico` と同じ内容です。`delay_ms` は標準の `std/std.pico`、`gpio_write` はボードの入出力の共通の宣言 `std/gpio.pico` にあります。
`// with:` は、そのファイルからの相対パスです。

```pico
// blink.pico
// with: ../std/std.pico
// with: ../std/gpio.pico
var count: u32 = 0

export fn tick() {
    gpio_write(0, count % 2 == 0)
    count += 1
    delay_ms(500)
}
```

## 特徴

### 小さい

VM のコードは Flash 約 5.6 KB、VM 本体の RAM は 112 B です。  
スタック・フレーム・グローバル変数の領域は、VM を組み込む側が静的に渡します。  
VM は `malloc` も `printf` も使いません。

### 静的型付け & ヒープなし & GCなし

型の誤りはすべてコンパイル時に見つけます。  
データはグローバル変数・ローカル変数（配列・構造体も）と ROM の表に置きます。  
そのかわり、`eval`・クロージャ・動的型・例外はありません（失敗は `Result` で返します）。やらないことは `docs/DESIGN.md` §1 にまとめています。

### 書きやすさ

`enum`・`match`・`for`・参照とスライス・関数の値・if 式・ラベル付きの `break` に加えて、ジェネリクス（型の引数）・`Result<T, E>` と `?`・固定長の `Vec`・`Map`・状態を持つコールバック・スタックなしのタスク（`task`・`yield`）があります。詳しくは `docs/language.md` を見てください。

### 文字列

`str` は場所と長さの組です。  
範囲 `s[4..]`・`==`・`match`・`println(f"t={t}")` が使えます。  
決まった大きさのバッファに組み立てる `format` と、`{x:04x}`・`{f:.2}` のような書式も使えます。

### 標準のライブラリ

- 数学ライブラリ : cmath 相当で、C の libm を呼ぶネイティブ版にも差し替えられる
- 文字列と数値の変換・分割・`glob_match`
- ビット・バイト列
- CRC
- 時間 : `delay_ms`・`micros`・周期の処理
- 入力 : `read_line`
- 固定長の `Vec`・`Map` : `std/collections.pico`
- ボードの入出力の共通の宣言 : GPIO・I2C・SPI・UART・ADC・PWM
- 割り込み・タイマーからスクリプトの関数を呼ぶイベント : `std/event.pico`（例は `examples/events.pico`）

どれも使う関数だけがモジュールに入ります（`std/`）。

### 安全

ロード時にバイトコードを検査します。範囲外の添字・0 での割り算などは**トラップ**になってスクリプトが止まるだけで、ホストのメモリは壊れません。検査を省くビルドオプション `PPS_TRUSTED_BYTECODE` もあります。  
ローダと検証器はファジングで確かめています。詳しくは `tests/fuzz/README.md` を見てください。

### 署名の検証

`pps keygen`・`pps sign` で署名つきのモジュール `.ppbs` を作り、機器の側で Ed25519 の署名を確かめられます（任意の部品、`docs/porting.md`、DESIGN.md §6.6）。実機では未確認です。

### 走り続けるスクリプトを止められる

`pps run` や `pps upload --run` で実行中のスクリプトは Ctrl-C で止まります（終了コード 130）。ホストからは `pps_request_stop` を呼びます。

### Flash から直接実行（XIP）

モジュールを RAM にコピーせずに実行できます。

### 安いネイティブ関数呼び出し

C・C++・Rust の関数を、表を引くだけの仕組みでつなげます（`bind/README.md`）。  

### デバッグ情報

`ppsc -g` で別ファイルの `.ppd` を出し、トラップの位置と呼び出し元をソースの行で示せます。  

### 道具

`pps`（build・check・fmt・run・upload・dis・asm・bind）での統合されたCLI  
言語サーバー `pps lsp` と VS Code の拡張、整形 `pps fmt`  
`pps upload` で、書き込み済みの実機（NuttX）に、スクリプトだけを USB シリアルで送って実行できます。UF2 を作り直す必要はありません。  
実機の `pps multi` で、複数のスクリプトを同時に動かせます（既定 4 本まで。`vm/port/nuttx/README.md`）。

### Lua 5.4 との比較

計測の条件と詳しい値は `bench/README.md` にあります。  
測った時点は項目ごとに違います。Flash は 2026-12-22（コミット 35d00ac、P28 の後）、実行時間は 2026-12-17 の実機（コミット 72b5053、P7）、RAM は 2026-12-17 の PC での値です。それより後の変更は、実行時間と RAM には反映していません。  
Flash は Lua（32 ビット設定、パーサなし）のリンク後 69,708 B に対して pps は 5,508 B（リンク後。VM のコードだけでは 5,583 B で、上の約 5.6 KB と同じ測定）。  
RP2350（Pico 2、150 MHz）での実行時間は、pps ÷ Lua で、ループがほぼ同じ 0.998、構造体が 0.65、ネイティブ呼び出しが 0.32 です。  
RAM は PC での計測で、ループ・ネイティブ呼び出しとも pps が約 200 B、Lua が約 5.4 KB です。  
つまり Flash・RAM・ネイティブ呼び出しで pps が勝ち、純粋なループは同程度です。PC の計測では、ループと構造体は Lua のほうが速い結果でした。

### 実機での動作

Pico 2 W では、セルフテスト・`pps upload`・GPIO・UART1 を開く・ADC・NSH の Ctrl-C での停止・`pps multi`（3 本の同時実行）が動くことを確かめています。  
Windows での `pps upload`、SPI・UART・I2C を配線しての動作、PWM の波形、PC の `pps upload` からの Ctrl-C、割り込み・イベント（GPIO の割り込み）、署名の検証、`pps multi` でのトラップやイベントは、まだ実機で確かめていません。Cortex-M0+ はビルドだけで、実機では確かめていません。

## 版と互換性

今の版は 1.0.0 です。変更の一覧は [`CHANGELOG.md`](CHANGELOG.md) にあります。  
1.x の間は、不具合の修正を除いて、次のものを壊しません。

- 言語と標準のライブラリ：今コンパイルできる `.pico` は、同じ意味でコンパイルできます
- モジュールの形式 `.ppb`（version 3）：新しい版の VM は、古い 1.x のコンパイラが作ったモジュールを読めます（逆は保証しません）
- VM の C API（`vm/include/`）とネイティブ関数の呼び出し規約

機能の追加は 1.x の中で行います。

## はじめかた

必要なもの：C コンパイラ、CMake、Rust（cargo）。

```sh
cmake -S . -B build -DPPS_ENABLE_F32=ON
cmake --build build
ctest --test-dir build --output-on-failure
```

PC の道具は1つのコマンド `pps` にまとまっています。  
`cargo install --path compiler` で入れるか、
`cargo run -q -p ppsc --bin pps -- ...` で使います。

`pps run` は、上の CMake のビルドで `build/vm/pps_run` にできる PC 用のホストを呼びます。ボードの入出力は試験用の偽の機器につながるので、PC でも試せます。詳しくは [チュートリアル](docs/tutorial.md) を見てください。

```sh
pps run hello.pico            # -g でコンパイルして、pps_run で export fn main を 1 回呼ぶ
pps build hello.pico -g       # hello.ppb とデバッグ情報 hello.ppd
pps check hello.pico          # 型検査だけ（エラーは見つけた順に 20 個まで。--max-errors N で変える）
pps dis hello.ppb             # 逆アセンブル（隣の .ppd があればソースの行も）
pps upload hello.pico --run   # USB シリアルで実機（NuttX の NSH）に送って実行（Linux・macOS・Windows。vm/port/nuttx/README.md）
```

一緒にコンパイルするファイルは、スクリプトの行頭に `// with: ../std/std.pico` のようにそのファイルからの相対パスで書きます。  
`print`・`println`・`format` を使うときは `std/std.pico` が必要です。

## 資料

| 概略 | URL |
| --- | --- |
| 言語の書き方（例つき） | [`docs/language.md`](docs/language.md) |
| 新しいマイコン・OS に移す | [`docs/porting.md`](docs/porting.md)、雛形は [`vm/port/template/`](vm/port/template/) |
| 設計・言語仕様・実装フェーズ | [`docs/DESIGN.md`](docs/DESIGN.md) |
| バイトコードとモジュール形式 | [`spec/bytecode.md`](spec/bytecode.md)、文法は [`spec/grammar.ebnf`](spec/grammar.ebnf) |
| デバッグ情報 `.ppd` とバックトレース | [`spec/debug.md`](spec/debug.md) |
| ネイティブ関数のバインド（C・C++・Rust） | [`bind/README.md`](bind/README.md) |
| アセンブラ・逆アセンブラと VM のテスト | [`tools/README.md`](tools/README.md) |
| コンパイラとそのテスト | [`compiler/README.md`](compiler/README.md) |
| NuttXで動かす | [`vm/port/nuttx/README.md`](vm/port/nuttx/README.md) |
| VS Code の拡張 | [`editors/vscode/README.md`](editors/vscode/README.md) |
| プレイグラウンドのビルド | [`web/README.md`](web/README.md) |
| 大きさと速さの計測結果 | [`bench/README.md`](bench/README.md) |
| ファジング | [`tests/fuzz/README.md`](tests/fuzz/README.md) |

## ディレクトリ

```
vm/          VM（C99）。include/ が公開ヘッダ、src/ が本体、port/ が posix・nuttx・template のポートと、数学のネイティブのグルー（math）
compiler/    コンパイラ ppsc とバインド生成 ppsbind（Rust）
tools/       アセンブラ ppsasm、逆アセンブラ ppsdis、テスト用ツール（Rust）
bind/        ネイティブ関数のバインド（C++ ヘッダ、Rust の pps-native）とサイズ計測
std/         標準のライブラリ（数学・文字列・ビット・CRC・時間・入力・ボードの入出力・イベント・`Vec`/`Map`）
spec/        バイトコード・デバッグ情報・文法の仕様
examples/    サンプル（PC で動かして出力を確かめています）
docs/        設計書・言語ガイド・チュートリアル・移植の手引き
tests/       VM・コンパイラ・e2e・バインド・ファジング・数学（C の libm との比較）のテスト
editors/     VS Code の拡張（editors/vscode）
web/         プレイグラウンド（wasm のコンパイラと VM、ページ）
bench/       Flash・RAM・速さの計測と Lua との比較
```

## ライセンス

MIT ライセンスです（[LICENSE](LICENSE)）。
