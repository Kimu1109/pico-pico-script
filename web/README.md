# プレイグラウンド（web/）

ブラウザだけで pico-pico-script を書いて動かせるページです（設計は `docs/DESIGN.md` §5.2）。
公開先：https://kimu1109.github.io/pico-pico-script/ （main に push すると `.github/workflows/pages.yml` が公開）

## ビルドとテスト

要るもの：Rust（`rustup target add wasm32-unknown-unknown`）、clang（wasm32 を出せるもの）、wasm-ld（Debian・Ubuntu ではパッケージ `lld`）、Node（テスト）。

```sh
sh web/build.sh                        # web/dist/ にページ一式（PPS_WEB_OUT で出力先を変えられる）
node web/test/playground.test.mjs      # wasm のコンパイラと VM のテスト
python3 -m http.server -d web/dist     # http://localhost:8000/ で開く（file:// では wasm を読めない）
```

コンパイラの wasm は大きさを優先してビルドします（`opt-level=z`、`codegen-units=1`、シンボルを落とす）。2026-12-20 の時点で `ppsc.wasm` は
約 478 KB（それまでの `opt-level=s` では約 652 KB）、`pps_vm.wasm` は約 15 KB です。

## 中身

| パス | 役割 |
| --- | --- |
| `ppsc-wasm/` | コンパイラの wasm（`ppsc` をそのまま使う）。入出力は JSON（`compile_json`） |
| `vm/host.c` | VM のブラウザ用ポート。静的なバッファ、ロード・関数の検索・呼び出し・トラップの情報を export する |
| `vm/board.pico` | ボードのネイティブ関数の宣言。`ppsbind` でグルーを作り、中身は JavaScript から import する |
| `vm/libc.c`、`vm/include/` | libc なしでビルドするための最小の `memcpy` など |
| `playground/pps.js` | wasm を読み込んで使う小さなライブラリ（コンパイル、VM、`.ppd` でのトラップの表示） |
| `playground/worker.js` | VM を動かす Web Worker（`main` を1回、`tick` を 10 ms ごと。「停止」で Worker ごと止める） |
| `playground/editor.js` | 自前の軽いエディタ（textarea に色付けを重ねる） |
| `playground/app.js`、`index.html`、`style.css` | 画面 |
| `playground/examples.js` | 例（テストでもコンパイル・実行する） |
| `test/playground.test.mjs` | Node のテスト |

ボードのネイティブ関数（std/std.pico といつも一緒にコンパイルする）：`write_str`・`millis`・`delay_ms`・`micros`（標準の4つ、std.pico）、`write_f32`（f32 の print）、`led_set(n: u8, on: bool)`（LED 8 個）、
`button_read(n: u8) -> bool`（ボタン 2 個、キーボードの 0・1 でも押せる）、`read_byte() -> i32`（`std/io.pico`。画面の入力欄の行を返す。
ボードの入出力は `std/gpio.pico` だけで、ピン 0〜7 が LED、8・9 がボタン 0・1（`web/vm/pps_hal.h` が import する）。
割り込み・イベント（`std/event.pico`、DESIGN.md §10.11）は、`main` が戻った後に `worker.js` が `setTimeout` でイベントのループ（`pps_event_step`）を回し、ボタンの変化（ピン 8・9）とタイマーのハンドラを呼ぶ（`web/vm/host.c` の `web_event_*`）。
Worker がメッセージを受け取れるのは `tick` の合間だけなので、実行中に送った行は `tick` の合間に届き、実行前に送った行は実行の始めに渡す）。

標準のライブラリ：ソースに `// with: std/math.pico` と `// with: std/math_f32.pico`（または `std/math_libm.pico`）、`std/str.pico`・`std/bits.pico`・
`std/crc.pico`・`std/time.pico`・`std/io.pico`・`std/gpio.pico`・`std/hal.pico` の行があれば、ページはそのファイルも一緒にコンパイルします（`app.js`）。`std/math_libm.pico` の 27 個のネイティブは、`vm/include/math.h` が
JavaScript の `Math` を import し、double で計算して float に丸めます（`playground/pps.js` の `MATH_IMPORTS`）。
