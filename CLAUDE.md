# CLAUDE.md

マイコン向けの軽量スクリプト言語 pico-pico-script のリポジトリです。PCでコンパイルし、マイコン上の小さなスタックVMで実行します。

## 最初に読むもの

1. `docs/DESIGN.md` — 目標、言語仕様、API、実装フェーズ
2. `spec/bytecode.md` — バイトコードとモジュール形式の仕様（デバッグ情報 `.ppd` とバックトレースは `spec/debug.md`）
3. `vm/include/pps_opcodes.h` — opcode 定義（X-macro）

利用者向けの資料は `README.md`（入口）、`docs/tutorial.md`（チュートリアル。サンプルは `examples/`、ctest の `examples.*` が `// expect:` を確かめる）、`docs/language.md`（言語ガイド）、`docs/porting.md`（ポートの作り方、雛形は `vm/port/template/`）です。言語やAPIを変えたら、これらも直してください（`cargo test -p ppsc --test docs` がガイドの例をコンパイルします）。

## 守ること

- **仕様が正です。** 実装の都合で仕様と違う動作にしたくなったら、先に `spec/bytecode.md` か `docs/DESIGN.md` を直す変更を提案し、ユーザーの了承を得てからコードを書いてください。
- **opcode を増やす・番号を変えるときは**、`pps_opcodes.h` と `spec/bytecode.md` を同じコミットで直してください。opcode の表を手で別に書かないこと（逆アセンブラやコンパイラの表も X-macro から生成する）。
- **VM（`vm/`）の制約**：C99、`malloc`/`printf` 禁止、未定義動作を書かない、`-Wall -Wextra -Wpedantic -Werror` で通すこと（詳細は DESIGN.md §7）。
- **DESIGN.md §9 の未決事項**は、勝手に決めずにユーザーに確認してください。DESIGN.md §10 の案のうち A〜J と L（P13〜P28）は了承済み・実装済みで、K（§10.12）も了承済み・実装済みです。M（§10.14）は了承済みで、構造体の `Vec`・`Map` は実装済みです。新しい案を足すときは同じ形でまとめ、始める前に「確認すること」をユーザーに聞いてください。コンパイラの実装言語（Rust）と言語名（pico-pico-script）は決定済みです。
- **フェーズ順に進めてください**（DESIGN.md §8）。各フェーズの完了条件を満たしてから次へ進みます。VM のテストは、コンパイラを待たずに `ppsasm` で書いたアセンブリで行います。
- テストを通すために仕様の意味を変えたり、テストを削ったりしないこと。仕様が間違っていると思ったら、そう報告してください。
- Flash・RAM の使用量は目標値（DESIGN.md §1）に影響するので、大きな変更の後は posix ビルドのサイズ（`size` コマンド）を確認し、増え方が大きければ報告してください。

## ディレクトリ

```
vm/          VM（C99）。include/ が公開ヘッダ、src/ が本体、port/ が posix・nuttx・template のポートと、数学のネイティブのグルー（math）、hal・event の共通部品
compiler/    コンパイラ ppsc とバインド生成 ppsbind、まとめコマンド pps（Rust）
tools/       アセンブラ ppsasm、逆アセンブラ ppsdis、テスト用ツール（Rust）
bind/        ネイティブ関数のバインド（C++ ヘッダ、Rust の pps-native）とサイズ計測
std/         標準のライブラリ（std・std_f32・math*・str・bits・crc・time・io・gpio・i2c・spi・uart・adc・pwm・hal・event・collections の各 .pico）
spec/        バイトコード・デバッグ情報・文法の仕様
examples/    サンプル（ctest の examples.* が PC で動かす）
docs/        設計書・言語ガイド・チュートリアル・移植の手引き
tests/       VM・コンパイラ・e2e・バインド・ファジング・数学のテスト
editors/     VS Code の拡張（editors/vscode）
web/         プレイグラウンド（wasm のコンパイラと VM、ページ）。詳しくは web/README.md
bench/       Flash・RAM・速さの計測と Lua との比較
```

## `pps` と `pps_run` の補足

- 必要なもの：C コンパイラ、CMake、Rust（cargo）。`pps` は `cargo install --path compiler` で入れるか `cargo run -q -p ppsc --bin pps -- ...`。
- `pps run` は PC 用ホスト `pps_run`（CMake のビルドで `build/vm/pps_run`）を呼ぶ。探す順は `$PPS_RUN`、`pps` と同じディレクトリ、`./build/vm/`、`PATH`。`-g` でコンパイルし、`export fn main` を 1 回呼ぶ。
- `pps_run` のネイティブ関数：`write_str`・`millis`・`delay_ms`・`micros`・`write_f32`・`fmt_f32`、入力 `read_byte`（標準入力）、ボードの入出力（偽の機器）、テスト用のもの。
- `print`・`println`・`format` を使うスクリプトは `// with: ../std/std.pico` が要る（自動では入らない）。`// with:` はそのファイルからの相対パス。
- `pps check` はエラーを既定で 20 個まで出す（`--max-errors N`）。エラーがなければ、使われない変数・到達しない文の警告（`warning:`）を標準エラーに出す（`compiler/src/lint.rs`、終了コードは変わらない）。`pps run x.pico --task a --task b` でタスクを動かせる。`pps upload x.pico --run` は USB シリアルで実機（NuttX の NSH）へ送って実行する（`vm/port/nuttx/README.md`）。

## 状態

DESIGN.md §8 のフェーズは P0〜P30 まで済み（P29 は案 K：署名つきのモジュール `.ppbs` と `std/time.pico` の `Time64`。P30 は案 N：NuttX の `pps multi` で複数のスクリプトを同時に動かす）。案 L（§10.13。Lua から置き換えるときに足りない機能）は P23〜P28（ジェネリクス・Vec と Map・文字列・Result と `?`・状態を持つコールバック・スタックなしのタスク `task`/`yield`）まで実装済み。NuttX の `pps` コマンドの task 対応は未実装。残りの案と「後で決めるもの」は DESIGN.md §9・§10 を見ること。
実機（Pico 2 W）で確かめたのは、セルフテスト・`pps upload`・GPIO・UART1 を開く・ADC（2026-12-20）と、NSH の Ctrl-C での停止・`pps multi`（2026-12-22）（`bench/README.md`）。
Windows での `pps upload`、PC の `pps upload` からの Ctrl-C、SPI・UART・I2C の配線の確認、PWM の波形は未確認。

## コマンド

VM（C）とそのテスト。`ctest` は Rust のツールも cargo でビルドし、`tests/vm/*.ppsa` を実行します：

```sh
cmake -S . -B build -DPPS_ENABLE_F32=ON
cmake --build build
ctest --test-dir build --output-on-failure
```

CMake のオプション：`PPS_ENABLE_F32`（既定 ON）、`PPS_USE_COMPUTED_GOTO`（既定 ON、GCC/Clang のみ）、`PPS_TRUSTED_BYTECODE`（既定 OFF）、`PPS_SANITIZE`（ASan＋UBSan、既定 OFF）、`PPS_BUILD_TOOLS`（Rust のツールと VM テスト、既定 ON）、`PPS_BIND_TESTS`（C・C++・Rust でバインドしたテスト用ネイティブ `tests/bind/` を pps_run に入れる。C++ コンパイラが要る。既定 ON）。

Rust（ルートの Cargo workspace：`tools/`、`compiler/`、`bind/rust/`、`tests/bind/rust/`）：

```sh
cargo build && cargo test
cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings   # CI の rust-lint（設定は rustfmt.toml）
cargo run -q -p ppsc --bin pps -- build|check|fmt|run|upload|dis|asm|bind|lsp ...   # まとめたコマンド（DESIGN.md §5.1、// with: を読む）
cargo run -q -p ppstools --bin ppsasm -- in.ppsa -o out.ppb
cargo run -q -p ppstools --bin ppsdis -- out.ppb [--pc PC]   # 隣に .ppd があればソースの行も
cargo run -q -p ppsc -- prog.pico [more.pico...] -o prog.ppb [--disasm] [-g] [--max-errors N]   # -g：デバッグ情報 prog.ppd（spec/debug.md）
cargo run -q -p ppsc --bin ppsbind -- decl.pico -o bind.c --table NAME [--header bind.h]
cargo run -q -p ppsc --bin pps -- lsp   # 言語サーバー（テストは compiler/tests/lsp.rs）
sh bind/size/measure.sh   # バインドの Flash 使用量（ARM、要 rustup target add thumbv8m.main-none-eabi）
```

NuttX ポート（`vm/port/nuttx`、NSH のコマンド `pps`）と大きさの計測。使い方は `vm/port/nuttx/README.md`、結果は `bench/README.md`：

```sh
sh vm/port/nuttx/build.sh sim               # NuttX の sim でビルドし、NSH から pps selftest と pps upload（pps recv）を確かめる
sh vm/port/nuttx/build.sh rp2350 [usbnsh]   # RP2350（Pico 2）向け。picotool があれば UF2 も作る
sh bench/measure_vm.sh                      # VM の Flash・RAM（arm-none-eabi-gcc -Os、DESIGN.md §1 の条件）
sh bench/measure_lua.sh                     # Lua 5.4 との比較（P5）：PC での時間・RAM と ARM での Flash
PPS_BENCH=1 sh vm/port/nuttx/build.sh rp2350 usbnsh   # 実機で Lua と比べる pps bench 入り
```

`bench/workloads/`（Lua との比較の処理）を変えたら、`cargo run -q -p ppsc --bin ppsctest -- bench-embed -o bench/bench_data.c bench/workloads/*.pico` で作り直してください（`ctest` の `bench.data_up_to_date` が検査します）。

`tests/e2e/` を変えたら、NuttX ポートに埋め込んだテスト `vm/port/nuttx/pps_tests.c` を `ppsctest embed` で作り直してください（`ctest` の `nuttx.tests_up_to_date` が検査します。手順は同 README）。

プレイグラウンド（ブラウザ版、`web/`、DESIGN.md §5.2）は `sh web/build.sh` で `web/dist/` に作り（要 `rustup target add wasm32-unknown-unknown`、clang、wasm-ld）、`node web/test/playground.test.mjs` でテストします。`main` への push で `.github/workflows/pages.yml` が GitHub Pages に公開します。VM の C API や `std.pico` の宣言を変えたら `web/vm/` も合わせてください。

VS Code の拡張は `editors/vscode/`（`npm ci && npm test` で文法のテスト、`npm run package` で `.vsix`）。言語の構文を変えたら文法 `syntaxes/pico.tmLanguage.json` も直してください。

ネイティブ関数のバインド（C の `ppsbind`・C++ の `vm/include/pps_bind.hpp`・Rust の `bind/rust/`＝`pps-native`）の使い方とサイズは `bind/README.md` にあります。

アセンブリの構文と VM テストの書き方は `tools/README.md`、コンパイラのテスト（`tests/compiler/` のゴールデン、`tests/compiler/errors/` の型エラー、`tests/e2e/` の実行テスト）と、意味の変わらない実装の詳細は `compiler/README.md` にあります（意味に関わる細かい規則は DESIGN.md §4.11、文法は `spec/grammar.ebnf`）。ゴールデンの期待値は `PPS_BLESS=1 cargo test -p ppsc --test compiler_tests` で書き直せますが、差分を必ず読んで正しいことを確かめてください。

待つ・時間・入力は標準の `delay_ms`・`micros`（`std/std.pico`）と任意の `std/io.pico`（ネイティブ `read_byte`＋pico の `read_line`）です。e2e の `// stdin:` 行は pps_run の標準入力と NuttX のセルフテストに流し込みます。ボードの入出力は周辺機器ごとの共通の宣言 `std/gpio.pico`・`i2c`・`spi`・`uart`・`adc`・`pwm`（エラーの名前は `std/hal.pico`）で、C の関数の形は `vm/port/hal/pps_hal.h`。posix の pps_run は偽の機器（`vm/port/posix/hal_fake.c`、e2e の `// requires: hal`）、NuttX は Kconfig の `PPS_HAL`（`pps_hal_nuttx.c`、`build.sh` に `PPS_HAL=1`）、プレイグラウンドは GPIO だけです。宣言を変えたら `ppsbind` で `vm/port/hal/pps_hal_bind.c` と NuttX の `pps_natives_hal*.c` を作り直してください（`hal.bind_up_to_date`・`nuttx.natives_up_to_date`。実機の手順は `vm/port/nuttx/README.md`）。

割り込み・イベント（`std/event.pico`、DESIGN.md §6.5・§10.11）は、ポート共通の部品 `vm/port/event/` と、posix の `vm/port/posix/events.c`（`pps_run`、偽の機器）、NuttX の `pps_events_nuttx.c`（Kconfig の `PPS_EVENT`、`build.sh` に `PPS_EVENT=1`）、プレイグラウンドの `web_event_*` です。宣言を変えたら `ppsbind` で `vm/port/event/pps_event_bind.c` と NuttX の `pps_natives_hal_event*.c` を作り直してください（`event.bind_up_to_date`・`nuttx.natives_event_up_to_date`）。

数学のライブラリは `std/math.pico`（整数・乱数・分類）と、f32 の関数の `std/math_f32.pico`（pico）か `std/math_libm.pico`（C の libm を呼ぶネイティブ。グルーは `vm/port/math/pps_math_libm.c`）です（DESIGN.md §4.8）。`ctest` の `math.libm`・`math.libm_native`（`tests/math/math_cmp.c`）が C の libm と ulp で比べます（f32 のビルドだけ）。精度と速さの表は `build/tests/math_cmp <math_test.ppb> --report --bench` で出せます（`bench/README.md`）。`std/math_libm.pico` を変えたら `ppsbind` で `vm/port/math/pps_math_libm.c` と NuttX の `pps_natives_math.c` を作り直してください（`math.libm_bind_up_to_date`・`nuttx.natives_up_to_date` が検査します。手順は `vm/port/nuttx/README.md`）。

ファジング（clang と libFuzzer が必要。詳しくは `tests/fuzz/README.md`）：

```sh
cmake -S . -B build-fuzz -DCMAKE_C_COMPILER=clang -DPPS_FUZZ=ON
cmake --build build-fuzz --target fuzz_load
build-fuzz/tests/fuzz_load -max_total_time=60 tests/fuzz/corpus
```

コンパイラと言語サーバーのファジングは `compiler/fuzz`（cargo-fuzz、nightly が必要。ルートの workspace には入れていない）：

```sh
sh compiler/fuzz/seed.sh && cargo +nightly fuzz run --fuzz-dir compiler/fuzz -O compile -- -max_total_time=60
```

CI（`.github/workflows/ci.yml`）は、gcc/clang × f32 あり／なし × computed goto あり／なしの8構成と、最適化ビルド、サニタイザ、TRUSTED、ファジング（VM 5分、コンパイラ 3 ターゲット各 1 分）、Rust、バインドのサイズ計測（ARM）、Rust の整形と clippy、NuttX（sim での selftest と pps bench、RP2350 向けのビルド）、Lua との比較（measure_lua.sh）、VS Code の拡張（文法のテストと .vsix）、プレイグラウンド（wasm のビルドと Node のテスト）を回します。RP2350 の UF2 と .vsix は成果物として残ります。長いファジングは `.github/workflows/fuzz-nightly.yml` が毎日回します（手動でも始められる）。
