# ファジング

`fuzz_load.c` は、入力をモジュールとして `pps_load` し、検証を通ったら全関数を引数0で呼びます。
DESIGN.md §1 の「検証を通ったモジュールは、どう動いてもホストのメモリを壊さない」を、
ASan・UBSan で確かめるためのものです。

- VM は `PPS_STEP_LIMIT=100000` 付きでビルドします。1 回の `pps_call` で 10 万命令を超えると
  `PPS_E_TRAP` で止まるので、無限ループするモジュールでもファザは止まりません（通常のビルドには入りません）。
- ネイティブ関数として、posix ポートと同じ名前のもの（`print_i32` など）と、引数8個の `sum8`、
  `pps_call` の再入が拒否されることを確かめる `reenter` などを登録しています。

## 実行

clang と libFuzzer が必要です（Ubuntu では `libclang-rt-18-dev`）。

```sh
cmake -S . -B build-fuzz -DCMAKE_C_COMPILER=clang -DPPS_FUZZ=ON -DPPS_BUILD_TOOLS=OFF
cmake --build build-fuzz --target fuzz_load
mkdir -p /tmp/fz && cp tests/fuzz/corpus/* /tmp/fz/
build-fuzz/tests/fuzz_load -fork=3 -max_total_time=1800 /tmp/fz
```

## 夜間の実行

`.github/workflows/fuzz-nightly.yml` が毎日 03:00（JST）に、VM の `fuzz_load` とコンパイラの 3 ターゲットを 1 つあたり 30 分回します（Actions の画面から手で始めることもでき、秒数を変えられます）。見つけた入力はキャッシュに残して次の晩に続け、落ちた入力は成果物（artifact）に残ります。

## コーパス

`corpus/` は、`tests/vm/*.ppsa` から作ったモジュールを種にファジングし、`-merge=1` で小さくしたものです。
`ctest` の `fuzz.replay` が、libFuzzer なしでこれを全部再生します（gcc を含むどの構成でも回帰テストになる）。
クラッシュが見つかったら、その入力を `corpus/` に加えてから直してください。
モジュールの version を上げたときは、コーパスのヘッダの version も書き換えます（P12 で 1 → 2）。
P13（version 3）はヘッダと関数表の形が変わったので、`tests/vm/*.ppsa` と `tests/e2e`・`tests/compiler` の `.pico` から作った
モジュールを種に加えてファジングし、`-merge=1` でコーパスを作り直しました。

## コンパイラ（compiler/fuzz）

コンパイラと言語サーバーは cargo-fuzz（libFuzzer）で確かめます。nightly の Rust と cargo-fuzz が必要です。
`compiler/fuzz` はルートの workspace に入れていません（`cargo test` には影響しません）。

| ターゲット | 入力 | 確かめること |
| --- | --- | --- |
| `compile` | 1 つのソース | パニックしない。エラーを集める（上限 20）ときも最初のエラーは上限 1 と同じ。コンパイルできたら下の性質 |
| `compile_multi` | NUL で区切った 4 つまでのファイル＋`std/std.pico` | パニックしない。コンパイルできたら下の性質 |
| `lsp` | 言語サーバーで開く文書 | ホバー・定義・補完・参照・名前の変更・シグネチャ・アウトラインの要求（各行の位置）でパニックせず、応答が 1 つずつ返る |

コンパイルできたモジュールの性質：バイト列に書いて読み直すと同じになる、各関数が検証の規則（spec/bytecode.md §6 手順5・6）を通り
max_stack が一致する、逆アセンブルがパニックしない、デバッグ情報（spec/debug.md）を書いて読み直せる。

```sh
rustup toolchain install nightly --profile minimal && cargo install cargo-fuzz --locked
sh compiler/fuzz/seed.sh   # 種：tests/compiler・tests/e2e・examples・std の .pico を compiler/fuzz/corpus/<ターゲット>/ に写す
cargo +nightly fuzz run --fuzz-dir compiler/fuzz -O compile -- -max_total_time=600 -max_len=8192
```

見つかった入力は `compiler/fuzz/artifacts/<ターゲット>/` に残ります。直したら、その入力を `tests/compiler/errors/` か
`tests/e2e/` のテストにしてください（`compiler/tests/no_panic.rs` が両方の `.pico` を壊して試すので、回帰の種にもなります）。
CI の `compiler-fuzz` は各ターゲットを 1 分ずつ回します。

## 結果の記録

| 日付 | 時間 | 実行回数 | 結果 |
| --- | --- | --- | --- |
| 2026-12-16 | 35分（3並列、x86-64、clang 18、ASan＋UBSan） | 約 5,740 万回 | クラッシュ・タイムアウト・OOM なし。カバレッジ 2282（corpus 912） |
| 2026-12-19 | 9分（3並列、x86-64、clang 18、ASan＋UBSan、version 3） | 約 3,400 万回 | クラッシュ・タイムアウト・OOM なし。カバレッジ 1532（corpus 1097、merge 後 805） |
| 2026-12-20 | コンパイラ（compiler/fuzz）：compile・compile_multi・lsp を各 90 秒（x86-64、nightly） | 約 2 万・2,500・1 万 4 千回 | パニックなし |

## 署名の検証（`fuzz_signed.c`）

`vm/port/sign`（署名つきの入れ物 `.ppbs` と Ed25519 の検証、DESIGN.md §10.12）のファジング対象です。VM は使いません。
入力を `pps_signed_open` に渡し、さらに先頭 32 B を公開鍵・次の 64 B を署名・残りを本文として `pps_sign_verify` に渡して、
ASan・UBSan で範囲外の読みや未定義動作が出ないことを確かめます。種は `corpus_signed/`（正しい入れ物、1 バイト変えたもの、途中で切れたもの、
`pps_sign_verify` の形に並べた RFC 8032 のベクタ）で、`ctest` の `fuzz.replay_signed` が全部再生します。

```sh
cmake -S . -B build-fuzz -DCMAKE_C_COMPILER=clang -DPPS_FUZZ=ON -DPPS_BUILD_TOOLS=OFF
cmake --build build-fuzz --target fuzz_signed
mkdir -p /tmp/fzs && cp tests/fuzz/corpus_signed/* /tmp/fzs/
build-fuzz/tests/fuzz_signed -max_total_time=60 /tmp/fzs
```
