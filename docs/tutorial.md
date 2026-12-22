# チュートリアル：PC で試してから Pico 2 で動かす

pico-pico-script を初めて使う人向けに、PC で 1 行を出すところから、Raspberry Pi Pico 2（RP2350）で LED・ボタン・
シリアルのコマンド・センサーを扱うところまでを順に進めます。言語の細かい規則は [言語ガイド](language.md)、
サンプルは [`examples/`](../examples/) にあります（どれも `ctest` の `examples.*` が PC で動かしています）。

## 0. ブラウザで試す（インストールなし）

[プレイグラウンド](https://kimu1109.github.io/pico-pico-script/) を開き、例の「GPIO（std/gpio.pico）」を選んで「▶ 実行」を押します。
画面のボタン 0 を押すと LED が切り替わります。ピン 0〜7 が LED、8・9 がボタンです。下の入力欄に書いた行は
`std/io.pico` の `read_line`・`read_byte` で読めます。

## 1. PC の道具を入れる

C コンパイラ・CMake・Rust（cargo）を入れてから、リポジトリの上で次を実行します。

```sh
cmake -S . -B build && cmake --build build     # VM と PC 用の実行環境 build/vm/pps_run
cargo install --path compiler                  # コマンド pps（ppsc・ppsbind などもまとめて）
```

## 2. PC で動かす

`hello.pico` を作ります。`// with:` の行は、一緒にコンパイルするファイルです（そのファイルからの相対パス）。

```pico
// with: std/std.pico
export fn main() {
    var name = "pico"
    for i in 1..=3 {
        println(f"{i}: hello, {name}")
    }
}
```

```sh
pps run hello.pico        # 1: hello, pico … と 3 行出る
```

`pps run` は PC の `pps_run` で動かします。`pps_run` には試験用の偽の機器（GPIO・I2C のセンサー・ループバックの UART など）が
あるので、ボードの入出力を使うサンプルも PC で動きます（光りはしません）。
`pps_run` が用意するネイティブ関数は、標準の `write_str`・`millis`・`delay_ms`・`micros`、f32 の `write_f32`・`fmt_f32`、
標準入力から読む `read_byte`、ボードの入出力、テスト用のものです。

```sh
pps run examples/blink.pico          # blink done
pps run examples/i2c_sensor.pico     # id = 72、temp = 25.0 C（偽のセンサー）
```

## 3. Pico 2 に書き込む

1. GitHub の Actions の `ci` の最新の実行から、成果物 `pps-rp2350-uf2` を取ってきて展開します。
   ボードの入出力を使うので `pps-rp2350-usbnsh-hal.uf2` を使います（USB の NSH・ボードの入出力入り）。
   自分でビルドするなら `PPS_HAL=1 sh vm/port/nuttx/build.sh rp2350 usbnsh`（[`vm/port/nuttx/README.md`](../vm/port/nuttx/README.md)）。
2. BOOTSEL ボタンを押しながら USB につなぎ、出てきた `RP2350` のドライブに `.uf2` をコピーします。
   2 回目からは、NSH で `reboot 3` と打てばボタンを押さずに書き込めます。
3. 端末でつなぎます（Linux なら `picocom -b 115200 /dev/ttyACM0`。Windows は Tera Term などで COM ポート）。
   Enter を何回か押すと `nsh>` が出ます。`pps selftest` で 40 件あまりが `PASS` になれば準備ができています。
   端末は閉じておきます（次の `pps upload` が同じポートを使うため）。

## 4. LED を点滅させる（GPIO）

[`examples/blink.pico`](../examples/blink.pico) を送って実行します。

```sh
pps upload examples/blink.pico       # 既定のポートは Linux が /dev/ttyACM0、macOS が /dev/cu.usbmodem*、Windows は 1 つなら自動。違えば --port
```

Pico 2 の基板の LED（GPIO 25）が 5 回点滅し、`blink done` が出ます。Pico 2 W の基板の LED は無線チップにつながっているので、
GPIO 25 に抵抗（330 Ω くらい）と LED をつないでください。ピンの番号は GPIO の番号のままです（NuttX の `/dev/gpio25`）。
このビルドで使える GPIO は 25（出力）・6（入力）・14（割り込みの入力）です。

## 5. ボタンを読む

GPIO 6 と GND の間にボタンをつなぎ、[`examples/button_led.pico`](../examples/button_led.pico) を送ります。
プルアップの入力なので、押すと `false` になります。3 秒の間、押している間だけ LED が点き、最後に押した回数が出ます。

## 6. シリアルのコマンドで操作する（入力）

`pps upload` はキーボードの入力を送らないので、スクリプトを保存してから端末で実行します。

```sh
pps upload examples/serial_command.pico --save /tmp/cmd.ppb
picocom -b 115200 /dev/ttyACM0
```

```
nsh> pps /tmp/cmd.ppb
ready (help で一覧)
led on
ok
add 2 3
5
quit
bye
```

`read_line` は Enter（`\r` でも `\n` でも）までを 1 行として返し、30 秒何も来なければ -1 を返します
（[`examples/serial_command.pico`](../examples/serial_command.pico)）。`/tmp` は RAM の上にあるので、電源を切ると消えます。

## 7. センサーとアナログ（I2C・ADC・PWM）

- [`examples/adc_temp.pico`](../examples/adc_temp.pico)：RP2350 の内蔵の温度センサー（ADC のチャンネル 4）と GPIO 26 の電圧。配線は要りません。
- [`examples/i2c_sensor.pico`](../examples/i2c_sensor.pico)：I2C0（SDA GPIO 4・SCL GPIO 5）の温度センサー。手持ちのセンサーに合わせて
  アドレスとレジスタを変えます。応答がなければ `HAL_NACK`（-2）が返り、スクリプトは止まりません。
- [`examples/pwm_fade.pico`](../examples/pwm_fade.pico)：GPIO 2 の LED をだんだん明るく・暗くします。

## 8. いくつかの仕事を同時に回す

[`examples/multitask.pico`](../examples/multitask.pico) は、周期の違う仕事を `std/time.pico` の `Ticker` で 1 つのループに
まとめます。`delay_ms` で長く待つと、その間はほかの仕事が止まるので、短く待って `tick` で調べます。

割り込みやタイマーで関数を呼ぶ書き方もあります（`std/event.pico`）。[`examples/events.pico`](../examples/events.pico) は、
`main` でハンドラを登録して戻り、250 ms ごとのタイマーとボタンの割り込みを数えます。待つ処理を `loop` ではなくハンドラで書くので、
待っている間にほかの出来事を取りこぼしません（言語ガイドの「割り込み・イベント」）。

## 9. 失敗を値で返す・固定長のテーブル・タスク

Lua から移るときに困りやすいところ向けの機能です。書き方は [言語ガイド](language.md) の §14 にあります。

- **`Result<T, E>` と `?`**：センサーの読み取りのように失敗してよい処理は、トラップではなく `Ok(値)`・`Err(理由)` で返します。
  呼び出し側は `read_temp(addr)?` と書けば、失敗をそのまま呼び出し元へ返せます。
- **`Vec<T, N>`・`Map<K, V, N>`**（`std/collections.pico`、`// with:` で入れる）：大きさを型に書く固定長の配列と辞書です。満杯のときは `false` か `Err` が返ります。
- **ジェネリクス**：`fn larger<T>(a: T, b: T) -> T` のように型の引数を付けられます（コンパイラが使われる型ごとに関数を作ります）。
- **タスク**：`export task blink() { ... while millis() - t0 < 500 { yield } }` のように、`yield` でいったん止まって続きから再開する関数です。
  PC では `pps_run` の `--task blink`（`main` を呼んだあとで回します。`--rounds N` で周回の上限）、C のホストでは `pps_task_run`（[移植の手引き](porting.md)）で回します。
  NuttX の `pps` コマンドはまだ task に対応していません。

## 10. トラップを読む

範囲外の添字や 0 での割り算は**トラップ**になり、スクリプトだけが止まります。`pps upload` は手元のデバッグ情報（`.ppd`）で、
止まった場所と呼び出し元をソースの行で表示します。

```
trap: BOUNDS at pc=55
  at get (inc/backtrace_lib.pico:5:5)
  called from main (trap_backtrace.pico:26:9)
```

## 次に読むもの

- [言語ガイド](language.md)：型・参照とスライス・`match`・書式・標準のライブラリの一覧
- [`vm/port/nuttx/README.md`](../vm/port/nuttx/README.md)：NuttX のビルドの設定、ボードの入出力の番号の表
- [`docs/porting.md`](porting.md)：ほかのマイコンへ移す
- VS Code の拡張（`editors/vscode/`）：色付け・エラーの表示・補完・定義へ移動
