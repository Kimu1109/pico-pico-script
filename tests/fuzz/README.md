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

## コーパス

`corpus/` は、`tests/vm/*.ppsa` から作ったモジュールを種にファジングし、`-merge=1` で小さくしたものです。
`ctest` の `fuzz.replay` が、libFuzzer なしでこれを全部再生します（gcc を含むどの構成でも回帰テストになる）。
クラッシュが見つかったら、その入力を `corpus/` に加えてから直してください。
モジュールの version を上げたときは、コーパスのヘッダの version も書き換えます（P12 で 1 → 2）。
P13（version 3）はヘッダと関数表の形が変わったので、`tests/vm/*.ppsa` と `tests/e2e`・`tests/compiler` の `.pico` から作った
モジュールを種に加えてファジングし、`-merge=1` でコーパスを作り直しました。

## 結果の記録

| 日付 | 時間 | 実行回数 | 結果 |
| --- | --- | --- | --- |
| 2026-12-16 | 35分（3並列、x86-64、clang 18、ASan＋UBSan） | 約 5,740 万回 | クラッシュ・タイムアウト・OOM なし。カバレッジ 2282（corpus 912） |
| 2026-12-19 | 9分（3並列、x86-64、clang 18、ASan＋UBSan、version 3） | 約 3,400 万回 | クラッシュ・タイムアウト・OOM なし。カバレッジ 1532（corpus 1097、merge 後 805） |
