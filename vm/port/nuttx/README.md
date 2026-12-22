# NuttX ポート（RP2350 / Pico 2 W）

VM を NuttX のアプリ（NSH のコマンド `pps`）としてビルドします（docs/DESIGN.md §8 P4）。
e2e テスト（`tests/e2e/`）のうちテスト用のバインドを使わない 12 件を、モジュールと期待出力ごと埋め込んであり、
実機で `pps selftest` と打つだけで合否が分かります。大きさの記録は `bench/README.md` にあります。

```
nsh> pps                      # = pps selftest：埋め込んだ e2e テストを走らせる
nsh> pps selftest NAME        # 1件だけ
nsh> pps info                 # VM の構成と RAM の使用量
nsh> pps /data/prog.ppb main  # ファイルのモジュールを読んで export fn main を呼ぶ
nsh> pps multi /tmp/a.ppb /tmp/b.ppb:step  # 複数のモジュールを同時に動かす（下の節）
nsh> pps bench [REPEAT]       # Lua 5.4 との比較（PPS_BENCH=1 でビルドしたときだけ。bench/README.md）
nsh> pps recv - [EXPORT]      # 標準入力からモジュールを受け取って実行する（PC の pps upload が使う）
nsh> pps recv /tmp/prog.ppb   # 受け取ってファイルに書く
```

ネイティブ関数は posix の `pps_run` と同じ、標準の `write_str`・`millis`・`delay_ms`・`micros`（`std/std.pico`）、入力の `read_byte`（`std/io.pico`。コンソールの標準入力を `poll` で待たずに読む。`pps` の実行中は NSH ではなくスクリプトがコンソールを読む。セルフテストではテストの `// stdin:` 行を返す）と `test_add` です（posix の VM テスト用の `check`・`print_*` と、任意の `write_f32` はありません。`std/std_f32.pico` を使う e2e テストは埋め込みません）。

`pps FILE` がトラップしたときは、トラップの位置と呼び出し元の pc を表示します（spec/debug.md §2）。
PC で `ppsc -g` を付けてコンパイルしておけば、その pc をソースの位置にできます：

```
nsh> pps /data/prog.ppb main
trap: BOUNDS at pc=16
  called from pc=39
  called from pc=81
```

```sh
ppsdis prog.ppb --pc 16 --pc 39 --pc 81   # 隣の prog.ppd を読む
```
表は `natives.pico` から ppsbind で生成しています（`pps_natives.c`・`pps_natives.h`。数学のネイティブを入れた表は `pps_natives_math.c`）。

## ビルド

`build.sh` が、動作を確かめた版の NuttX と nuttx-apps を取ってきて、このディレクトリと VM のソースを
`apps/external` にコピーし、`CONFIG_PICO_PICO_SCRIPT` を有効にしてビルドします。

```sh
sh vm/port/nuttx/build.sh rp2350 usbnsh   # USB（CDC/ACM）がコンソール。Pico 2 W ならこちらが手軽
sh vm/port/nuttx/build.sh rp2350          # UART0（GP0 が TX、GP1 が RX、115200bps）がコンソール
sh vm/port/nuttx/build.sh sim             # NuttX の sim で pps selftest まで走らせる（実機なしで確かめる）
```

できるもの：`build-nuttx/nuttx/nuttx`（ELF）と、picotool が PATH にあれば `build-nuttx/nuttx/nuttx.uf2`。
必要なもの：git、make、python3、kconfig-frontends（`kconfig-tweak`）、genromfs、xxd、arm-none-eabi-gcc。
Ubuntu なら `apt install gcc-arm-none-eabi libnewlib-arm-none-eabi kconfig-frontends-nox genromfs xxd` です。
picotool は https://github.com/raspberrypi/picotool の手順でビルドします（pico-sdk と libusb が必要）。

ボードの設定は Raspberry Pi Pico 2 のものです。Pico 2 W でも RP2350 は同じで、USB と UART のコンソールで動きます
（無線チップにつながったオンボード LED は使えません）。

既存の NuttX に入れるときは、このディレクトリの `Kconfig`・`Make.defs`・`Makefile`・`CMakeLists.txt`・`*.c`・`*.h` と、
VM の `vm/src`・`vm/include` を `apps/external/` と `apps/external/vm/` にコピーし、menuconfig の
「pico-pico-script VM (pps)」（`CONFIG_PICO_PICO_SCRIPT`）を有効にします。make と CMake のどちらのビルドでも使えます。
シンボリックリンクで置くと、NuttX がオブジェクトファイルをリポジトリの中に作ってしまうので、コピーしてください。

### Lua との比較（pps bench）

`PPS_BENCH=1` を付けると、Lua 5.4.9 のソースを lua.org から取り（sha256 を確かめる）、32 ビット整数・float の構成
（`LUA_32BITS`）にして `apps/external/lua/` に置き、`bench/` の計測と一緒に `pps` に入れます
（`CONFIG_PPS_BENCH_LUA`、C のスタックは 16 KB にする）。sim では `pps bench` まで走らせて、結果が一致することを確かめます。

```sh
PPS_BENCH=1 sh vm/port/nuttx/build.sh rp2350 usbnsh
PPS_BENCH=1 sh vm/port/nuttx/build.sh sim
```

既存の NuttX に入れるときは、Lua の `src/`（`luaconf.h` の `LUA_32BITS` を 1 にしたもの）を `apps/external/lua/` に、
`bench/bench.c`・`bench.h`・`bench_data.c` を `apps/external/bench/` に置き、`CONFIG_PPS_BENCH_LUA` を有効にします。
Lua は `setjmp` を使うので `CONFIG_ARCH_SETJMP_H` を選び、数学ライブラリ（既定の `LIBM_TOOLCHAIN` など）が要ります。

`pps selftest` の時間は、`CONFIG_ARCH_PERF_EVENTS` があればハードウェアのカウンタ（Cortex-M では DWT のサイクルカウンタ）で、
なければ `clock_gettime` で測ります。`clock_gettime` はシステムティック（既定 10 ms）単位なので、実機では
`CONFIG_ARCH_PERF_EVENTS` を有効にしてください（`build.sh rp2350` は有効にします）。

設定（`CONFIG_PPS_*`）：f32 命令、TRUSTED、computed goto、値スタック・呼び出しスタック・RAM 領域・スロット・
検証用バッファの大きさ、ファイルから読むモジュールの最大の大きさ、タスクのスタック。

## PC から送って動かす（pps upload）

UF2 を作り直さずに、PC の `pps upload` で USB シリアル（`usbnsh`）か UART（`nsh`）の NSH にスクリプトを送れます
（docs/DESIGN.md §5.1「実機への転送」）。`.pico` は `-g` でコンパイルし、トラップの pc を手元の `.ppd` でソースの位置にして表示します。

```sh
pps upload prog.pico std/std.pico                  # 送ってすぐ main を呼ぶ（pps recv -）。出力は nsh> が出るまで流れる
pps upload prog.pico --run step                    # export fn step を呼ぶ
pps upload prog.pico --save /tmp/prog.ppb          # /tmp（tmpfs）に書くだけ。後で NSH から pps /tmp/prog.ppb
pps upload prog.pico --save /tmp/prog.ppb --run    # 書いてから pps /tmp/prog.ppb main
pps upload prog.ppb --port /dev/ttyUSB0            # .ppb もそのまま（隣に .ppd があれば使う）。ポートを指定
pps upload prog.pico --port COM5                   # Windows
```

- 既定のポートは Linux が `/dev/ttyACM0`、macOS が最初の `/dev/cu.usbmodem*` です。`stty` で raw・115200 bps にします。
  ほかのプログラム（picocom など）がポートを開いていれば閉じてください。
- Windows では `--port COM5` のように COM ポートを指定します（`COM10` 以上もそのまま書ける）。`--port` がなければ、
  レジストリ（`HKLM\HARDWARE\DEVICEMAP\SERIALCOMM`）の COM ポートが 1 つだけならそれを使い、2 つ以上なら一覧を出して止まります。
  設定（115200 bps、8N1、フロー制御なし、DTR・RTS）は `pps` が Windows の API でします。Tera Term などがポートを開いていれば閉じてください。
- 送る本体は base64 と CRC32 付きで、壊れていれば `pps recv: error: CRC mismatch` などで止まります（ファイルは残りません）。
  `pps recv -` で受けられる大きさは `CONFIG_PPS_MODULE_MAX`（既定 16 KB）までです。
- `/tmp` は RAM の上の tmpfs で、電源を切ると消えます。`build.sh` は `CONFIG_FS_TMPFS` を有効にし、`pps` は `/tmp` がなければ
  マウントします（`CONFIG_PPS_MOUNT_TMPFS`）。
- `--exec CMD` を付けると、シリアルポートの代わりに `sh -c CMD`（Windows では `cmd /C CMD`）の標準入出力と話します。NuttX の sim に送るには
  `pps upload prog.pico --exec 'cd build-nuttx/nuttx && exec ./nuttx'` です（`build.sh sim` はこれで確かめます）。
- うまくいかないときは、環境変数 `PPS_UPLOAD_TRACE=1` でやりとりを標準エラーに出せます。

### 複数のスクリプトを同時に動かす（pps multi。DESIGN.md §10.15）

```sh
pps upload blink.pico std/std.pico --save /tmp/blink.ppb     # PC から 1 本ずつ /tmp に置く
pps upload sensor.pico std/std.pico --save /tmp/sensor.ppb
```

```
nsh> pps multi /tmp/blink.ppb /tmp/sensor.ppb      # FILE:EXPORT で呼ぶ関数を選べる（省略は main）
```

- 全部をロードしてから、ファイルごとに 1 本のスレッドを立て、全部が終わると戻ります。1 つでもロードできなければ、どれも走らせません。
- 本数は Kconfig の `PPS_INSTANCES`（既定 4、最大 8）まで。値スタック・呼び出しスタック・RAM 領域などの大きさは `PPS_*` の設定が本ごとに使われ、
  既定では 1 本あたり約 26 KB の静的な RAM（`pps info` の `instances:`）と、ヒープから `PPS_STACKSIZE` のスレッドのスタックを使います。
- スレッドは同じ優先度で、`CONFIG_RR_INTERVAL`（`build.sh` は 10 ms）の時間切れでも切り替わるので、待たずに回り続けるスクリプトがあっても
  ほかが動きます。自分で構成するときは `RR_INTERVAL` を 0 にしないでください。
- 出力は行ごとにまとめて出し（1 行 128 バイトを超えると分けます）、行の途中で混ざりません。改行のない出力は、改行・`read_byte`・終了まで出ません。
  トラップの表示には `/tmp/blink.ppb: ` のようにファイル名が付きます。
- `read_byte` と、割り込み・タイマー（`std/event.pico`）を使えるのは 1 番目のファイルだけです。ほかでは `-1` になります。
- Ctrl-C で全部が止まります（終了コード 130）。1 本がトラップしてもほかは走り続け、そのときの終了コードは 1 です。
- ボードの入出力は 1 回の呼び出し（SPI の 1 転送など）は混ざりませんが、同じ周辺機器を複数の本が使うと呼び出しの間には割り込まれ、
  ピンや速さの設定は後から設定した本のものになります。
- 実行中にもう 1 つ `pps` を起こすと `pps: already running` で断ります（flat ビルドでは静的な領域を共有するため。`pps info` は使えます）。

#### 実機で pps multi を確かめる手順

実機（Pico 2 W）での確認は 2026-12-22 に済みました（結果は `bench/README.md`）。トラップする本・イベントを使う本は、NuttX の sim と PC のホスト版でだけ確かめています。

1. `sh vm/port/nuttx/build.sh rp2350 usbnsh` の UF2 を書き込み、`nsh> pps info` の `instances: 4` を確かめます。
2. PC で `pps upload tests/tools/spin.pico --save /tmp/spin.ppb`、`pps upload tests/tools/multi/a.pico --save /tmp/a.ppb`、
   `pps upload tests/tools/multi/b.pico --save /tmp/b.ppb` を実行します。
3. 端末で `nsh> pps multi /tmp/spin.ppb /tmp/a.ppb /tmp/b.ppb` を実行します。`spinning` と、`a N end`・`b N end`（N は 0〜4）の行が
   行の途中で混ざらずに出ることを確かめ、Ctrl-C で `trap: STOPPED` が出て `nsh>` に戻ることを確かめます（`echo $?` で 130）。
4. 結果を `bench/README.md` の「実機での確認」に記録してください。

### 走り続けるスクリプトを止める（Ctrl-C。DESIGN.md §10.10）

`pps` は、スクリプトを呼んでいる間、SIGINT のハンドラで `pps_request_stop()` を呼びます。`build.sh` は `CONFIG_TTY_SIGINT`（コンソールの
Ctrl-C = 0x03 を前面のタスクの SIGINT にする）を有効にします。止まるのは、スクリプトが次の後ろへの分岐か関数の呼び出しに着いたときで、
`trap: STOPPED at pc=N`（と呼び出し元の pc）を表示して終了コード 130 で戻ります。`delay_ms` は SIGINT で起きて待つのをやめます。
2 回目の Ctrl-C は、スクリプトを待たずに `pps` を終わらせます。

- NSH の端末（`picocom` など）で `pps prog.ppb` を実行中に Ctrl-C を押す。
- PC の `pps upload` では、出力が流れている間に PC で Ctrl-C を押すと、機器に 0x03 を送ってスクリプトを止め、`trap: STOPPED` を
  ソースの位置にして `nsh> ` が出るまで（3 秒まで）待ちます（終了コード 130）。2 回目の Ctrl-C ですぐ終わります。

PC の `ctest`（`tools.pps_upload`・`tools.pps_run_sigint`）は、端末つきの偽の NSH（`tests/tools/fake_nsh_tty.py`）と `pps_run` で確かめます。
実機（RP2350）の確認は完了条件に入れていません。次の手順で確かめてください。

#### 実機で Ctrl-C を確かめる手順

1. `sh vm/port/nuttx/build.sh rp2350 usbnsh`（または CI の最新の `pps-rp2350-usbnsh*.uf2`）で作った UF2 を書き込みます（「実機で動かす」の手順）。
   `build.sh` を使った場合は、`build-nuttx/nuttx/.config` に `CONFIG_TTY_SIGINT=y` があることを確かめます。
2. 止まらないスクリプトを用意します（`tests/tools/spin.pico` は `println("spinning")` のあと、何もせず数えるだけの `loop`）。
   PC から `pps upload tests/tools/spin.pico --save /tmp/spin.ppb` で送ります。
3. 端末（`picocom -b 115200 /dev/ttyACM0`）をつなぎ、`nsh> pps /tmp/spin.ppb` を実行します。`spinning` が出たあと、**Ctrl-C** を押します。
   期待する結果：`trap: STOPPED at pc=N` が出て `nsh>` に戻ります（`echo $?` で 130）。止まらないときは、`nsh> pps info`・
   `.config` の `CONFIG_TTY_SIGINT` と `CONFIG_TTY_SIGINT_CHAR` を確かめ、結果を報告してください。NuttX の既定は `SERIAL_CONSOLE` が無いと 0x04（Ctrl-D）で、
   usbnsh では Ctrl-C が効きませんでした（2026-12-22 に実機で確認）。`build.sh` は 0x03 に固定します。
4. 端末を閉じ、PC で `pps upload tests/tools/spin.pico` を実行します。`spinning` が出たあと PC で **Ctrl-C** を押します。
   期待する結果：`trap: STOPPED at pc=N` と `  at main (tests/tools/spin.pico:7:9)` が出て、`pps upload` が終了コード 130 で終わります。
   そのあと `nsh>` で `pps selftest` が走る（ボードが固まっていない）ことも確かめてください。
5. （任意）`tests/tools/spin.pico` の `loop` の中に `delay_ms(1000)` を入れて、`delay_ms` の中でも 1 秒を待たずに止まることを確かめます。
6. 結果を `bench/README.md` の「実機での確認」に記録してください。

### 実機で pps FILE を確かめる手順

1. この README の「実機で動かす」で、`usbnsh` の UF2（`pps recv` と tmpfs の入った、2026-12-19 以降のもの）を書き込みます。
2. 端末を閉じてから、PC で `pps upload tests/e2e/std.pico --save /tmp/std.ppb` を実行し、`saved N bytes to /tmp/std.ppb` を確かめます。
3. 端末でつなぎ直し、`nsh> ls -l /tmp` で `std.ppb` があること、`nsh> pps /tmp/std.ppb` で `-5`・`4000000000`・`hello` … が出ることを確かめます。
4. 端末を閉じ、`pps upload tests/e2e/trap_backtrace.pico` で、トラップがソースの位置（`at get (inc/backtrace_lib.pico:5:5)` など）で出ることを確かめます。
5. 結果を `bench/README.md` の「実機での確認」に記録してください。

### Windows で pps upload を確かめる手順

Windows の対応（DESIGN.md §8 の P17）は、CI ではビルドと単体テストだけを確かめています。実機では次のように確かめます。

1. Windows に Rust を入れ、`cargo install --path compiler` で `pps` を入れます（`pps upload` に CMake や `pps_run` は要りません）。
2. 上の手順 1 の UF2 を書き込んだ Pico 2 を USB でつなぎ、デバイス マネージャーの「ポート (COM と LPT)」で COM の番号を確かめます。
3. PowerShell で `pps upload tests\e2e\std.pico` を実行し、`-5`・`4000000000`・`hello` … が出ることを確かめます
   （COM ポートが 2 つ以上あれば `--port COMn` を付ける）。
4. `pps upload tests\e2e\trap_backtrace.pico` で、トラップがソースの位置で出ることを確かめます。
5. うまくいかなければ `$env:PPS_UPLOAD_TRACE=1` を付けて実行し、やりとりを見ます。結果を `bench/README.md` の「実機での確認」に記録してください。

### 数学のネイティブ（PPS_MATH_LIBM）と、実機で速さを比べる手順

Kconfig の `PPS_MATH_LIBM` を有効にすると、`std/math_libm.pico` の 27 個（`sqrt`・`sin`・`pow` など）を、C の libm（`sqrtf` など）を
呼ぶネイティブとして入れます（表は `natives.pico` と `std/math_libm.pico` から作った `pps_natives_math.c`）。`build.sh` では
`PPS_MATH_LIBM=1` を付けます（ツールチェーンの libm を使い、`PPS_MAX_SLOTS` を 40 にする）。`pps info` の `natives:` の行に `libm` が出ます。
PC では `ctest` の `nuttx.host_selftest_libm` が、この表でビルドしたものを走らせます。

速さの比較は完了条件に入れていません（DESIGN.md §10.8）。実機で測るときは次のようにします。

1. `PPS_MATH_LIBM=1 sh vm/port/nuttx/build.sh rp2350 usbnsh` でビルドし、UF2 を書き込みます（「実機で動かす」の手順）。
2. pico で書いた版：`pps upload bench/math_speed_f32.pico`。関数ごとに 2 万回呼んだ 1 回あたりの µs が出ます。
3. libm の版：`pps upload bench/math_speed_libm.pico`。
4. 2 つの結果と、`size nuttx` の text の増え方（`PPS_MATH_LIBM` なしのビルドとの差）を、`bench/README.md` の
   「数学のライブラリ」に記録してください。

### ボードの入出力（PPS_HAL）と、実機で確かめる手順

Kconfig の `PPS_HAL` を有効にすると、ボードの入出力の共通の宣言（`std/gpio.pico`・`i2c`・`spi`・`uart`・`adc`・`pwm`、DESIGN.md §4.8）の
ネイティブを入れます（表は `natives.pico` と 6 つの宣言から作った `pps_natives_hal.c`、数学も入れるなら `pps_natives_hal_math.c`。
実装は `pps_hal_nuttx.c`）。周辺機器ごとの `PPS_HAL_GPIO`・`PPS_HAL_I2C`・`PPS_HAL_SPI`・`PPS_HAL_UART`・`PPS_HAL_ADC`・`PPS_HAL_PWM` は、
NuttX のドライバ（`DEV_GPIO`・`I2C_DRIVER`・`SPI_DRIVER`・`ADC`・`PWM`）があれば既定で有効になり、無いものは何もせずに -1 を返します。
`build.sh` では `PPS_HAL=1` を付けます（`PPS_MAX_SLOTS` を 40 にし、`SERIAL_TERMIOS`・`STANDARD_SERIAL`（UART の上位のドライバ。usbnsh ではこれが無いと `/dev/ttyS*` ができない）と `DEV_GPIO` を入れる。`rp2350` では下の
ドライバも入れる）。CI は `PPS_HAL=1 … rp2350 usbnsh` もビルドし、成果物 `pps-rp2350-usbnsh-hal.uf2` に入れます。
PC では `ctest` の `nuttx.host_selftest_hal` が、この表でビルドしたもの（周辺機器なし）を走らせます。

番号は `/dev` のデバイスの番号です。`PPS_HAL=1 sh vm/port/nuttx/build.sh rp2350 usbnsh` の Pico 2 では次のとおりです
（ピンは NuttX のボードの既定。Kconfig の `RP23XX_*_GPIO` で変えられる）。

| 宣言 | 番号 | Pico 2 のピン |
| --- | --- | --- |
| gpio | `pin` = `/dev/gpioN` の N = GPIO の番号 | 25（出力）、6（入力）、14（割り込みの入力）の 3 本だけ。ボードの `rp23xx_gpio.c` が決める（`PPS_HAL_GPIO_MAX` 未満の番号だけ開く。既定 48）。Pico 2 の基板の LED は GPIO 25、Pico 2 W の LED は無線チップにつながっていて GPIO 25 では光らない |
| i2c | `bus` = `/dev/i2cN` | 0 = I2C0（SDA GPIO 4、SCL GPIO 5）。速さは `PPS_HAL_I2C_FREQUENCY`（既定 100 kHz） |
| spi | `bus` = `/dev/spiN`、`cs` は `SPIDEV_USER(cs)` | 0 = SPI0（RX 16、CS 17、SCK 18、TX 19）。1 回の転送は `PPS_HAL_SPI_BUFSIZE`（既定 256 B）まで |
| uart | `port` = `/dev/ttySN` | 1 = UART1（TX 20、RX 21）。0 は `nsh` のコンソール（`usbnsh` では空いている） |
| adc | `ch` = `/dev/adc0` のチャンネル | 0〜2 = GPIO 26〜28、4 = 温度センサー。ドライバは 19 ビット左に寄せた値を渡すので、`PPS_HAL_ADC_SHIFT`（RP2350 では既定 19）で戻して 0〜4095 にする |
| pwm | `ch` = `/dev/pwmN` の N × 2 + 出力（A = 0、B = 1） | 2・3 = PWM1（GPIO 2・3）、8・9 = PWM4（GPIO 8・9）。GPIO の番号と同じ |

GPIO の種類（`gpio_mode`）を変えられるかはドライバしだいです（RP2350 のボードのドライバは、決まったピンの決まった種類だけ）。

実機での確認は完了条件に入れていません（DESIGN.md §10.9）。確かめるときは次のようにします。

1. `PPS_HAL=1 sh vm/port/nuttx/build.sh rp2350 usbnsh` でビルドし、UF2 を書き込みます（「実機で動かす」の手順。CI の
   `pps-rp2350-usbnsh-hal.uf2` でもよい）。`pps info` の `natives:` の数が増えていることを確かめます。
2. 線を 2 本つなぎます：UART1 の TX と RX（GPIO 20 と 21）、SPI0 の TX と RX（GPIO 19 と 16）。I2C のセンサーがあれば GPIO 4・5 に
   （プルアップの抵抗も）。PWM はオシロスコープか、抵抗を通した LED を GPIO 2 に。
3. `pps upload tests/hw/hal_rp2350.pico` を実行します。基板の LED（Pico 2 だけ。Pico 2 W は GPIO 25 に LED か
   テスターをつなぐ）が 3 回点滅し、`ok` の行が並び、I2C のセンサーのアドレスと
   温度（室温くらい）が出ることを確かめます。PWM は 2 秒間 1 kHz・25% が出ます。
4. 結果を `bench/README.md` の「実機での確認」に記録してください。`NG` の行があれば、`pps info` と `.config` の該当する
   ドライバの設定を添えて報告してください。

### 割り込み・イベント（PPS_EVENT、DESIGN.md §10.11）と、実機で確かめる手順

Kconfig の `PPS_EVENT`（`PPS_HAL` が前提）を有効にすると、`std/event.pico`（`on_gpio`・`every_ms`・`after_ms`・`cancel`・`events_dropped`）の
ネイティブを入れます（表は `pps_natives_hal_event.c`、数学も入れるなら `pps_natives_hal_event_math.c`。実装は `vm/port/event/pps_event.c` と
`pps_events_nuttx.c`）。`build.sh` では `PPS_HAL=1 PPS_EVENT=1` を付けます（`PPS_MAX_SLOTS` を 48、`DEV_GPIO_NSIGNALS` を 4 にする）。
`main` が戻った後、`pps` がイベントのループで登録したハンドラを呼び、登録がなくなるか Ctrl-C で終わります（終了コード 0・130。
ハンドラのトラップは `trap: …` を表示して 1）。

- タイマー：`clock_gettime`（`CLOCK_MONOTONIC`）と `usleep`。ループがタイマーをキューに積みます（スレッドはありません）。
- GPIO：`/dev/gpioN` に `GPIOC_REGISTER`（`struct sigevent`、シグナルは `SIGUSR1`、`sigev_value` に pin）を登録します。
  シグナルのハンドラは pin の値を読んで `pps_event_gpio_edge` を呼ぶだけで、キューを触る間は `sigprocmask` で `SIGUSR1` を止めます。
  割り込みの種類（立ち上がり・立ち下がり）はボードのドライバが決めます。割り込みに使えるのは `GPIO_INTERRUPT_PIN` の種類の
  ピンだけで（Pico 2 のボードでは GPIO 14。`rp23xx_gpio.c`）、ほかのピンの `on_gpio` は -1 を返します。変化の向きは読んだ値で決めるので、
  割り込みから値を読むまでの間にもう 1 回変わると、向きを取り違えたり取りこぼすことがあります（ボタンには十分）。
- RAM：キュー 16 件（8 B）＋登録 8 個＋ GPIO の fd の表（`PPS_EVENT_GPIO_MAX` × 4 B）で数百バイト。

実機での確認は完了条件に入れていません。確かめるときは次のようにします（**PC のホスト版（`nuttx.host_event`）はタイマーだけで、
`GPIOC_REGISTER` とシグナルは実機・NuttX の sim でも動かしていません**）。

1. `PPS_HAL=1 PPS_EVENT=1 sh vm/port/nuttx/build.sh rp2350 usbnsh` でビルドし、UF2 を書き込みます。`pps info` の `natives:` の数が増えていることを確かめます。
2. GPIO 14 と GND の間にボタンをつなぎます（押すと GND に落ちる。プルアップは `gpio_mode(14, GPIO_INPUT_PULLUP)` がかけられるかドライバしだいなので、
   外付けの抵抗でプルアップするのが確実です）。基板の LED（Pico 2。Pico 2 W は GPIO 25 に LED をつなぐ）を使います。
3. `pps upload examples/events.pico` を実行します。LED が 250 ms ごとに点滅し、約 1 秒で `blinks: 4`・`presses: N` が出て終わります。
   途中でボタンを押すと `presses` が増えます（チャタリングで 2 以上増えることがあります）。`EDGE_FALLING` の代わりに `EDGE_BOTH` を試し、離したときも数えることも確かめます。
4. `after_ms(1100, finish)` の行を消して `pps upload` し、ボタンを押しながら Ctrl-C で止まる（`trap: STOPPED (event loop)`、終了コード 130）ことを確かめます。
5. 結果を `bench/README.md` に記録してください。ボタンを押しても `presses` が増えないときは、`on_gpio(14, …)` の戻り値（-1 なら `GPIOC_REGISTER` が
   失敗：そのピンが `GPIO_INTERRUPT_PIN` でないか `DEV_GPIO_NSIGNALS` が 0）と `.config` を添えて報告してください。

### 署名つきのモジュール（PPS_SIGN、DESIGN.md §10.12）と、実機で確かめる手順

Kconfig の `PPS_SIGN` を有効にすると、署名つきの入れ物 `.ppbs` を公開鍵 `PPS_SIGN_PUBKEY`（16 進 64 文字）で確かめてから実行します（`pps FILE.ppbs`、
`pps upload prog.ppbs`）。署名の合わないもの・壊れたものは `rejected: bad signature`（`bad signed container`）を表示して実行せず、終了コードは 1 です。
署名のない `.ppb` は、`PPS_SIGN_REQUIRED` を有効にしたときだけ `rejected: the module is not signed` で拒みます（**入れないと署名のない `.ppb` を送れる相手には
署名が役に立ちません**）。検証の部品は `vm/port/sign`（Flash が数 KB、検証のあいだスタックを約 2.5KB 使う）で、`build.sh` は `STACKSIZE` を 8192 にします。

```sh
cargo run -q -p ppsc --bin pps -- keygen mykey              # mykey.sec（秘密鍵。PC だけに置く）と mykey.pub
PPS_SIGN=1 PPS_SIGN_PUBKEY=$(cat mykey.pub) PPS_SIGN_REQUIRED=1 sh vm/port/nuttx/build.sh rp2350 usbnsh
cargo run -q -p ppsc --bin pps -- build examples/hello.pico -o hello.ppb
cargo run -q -p ppsc --bin pps -- sign hello.ppb --key mykey.sec      # hello.ppbs
cargo run -q -p ppsc --bin pps -- upload hello.ppbs --run
```

PC のホスト版（`pps_nuttx_host_sign`・`_sign_req`）で、署名つき・署名なし・改ざん・別の鍵・途中で切れたものの扱いを `ctest` の `tools.sign_nuttx` が確かめます。
**実機（RP2350）での確認は完了条件に入れていません。** 確かめるときは次のようにします。

1. 上の手順でビルドして UF2 を書き込み、`hello.ppbs` を `pps upload` します。`hello` が表示されること。
2. `hello.ppb`（署名なし）を `pps upload` すると `rejected: the module is not signed`（`PPS_SIGN_REQUIRED` あり）になること。
3. `hello.ppbs` の本体の 1 バイトを変えたもの（`printf '\377' | dd of=bad.ppbs bs=1 seek=20 conv=notrunc`）が `rejected: bad signature` になること。
4. 検証にかかる時間を測ります（`hello.ppbs` を `pps upload` した前後で `time` が見える環境か、ロードの `load_us` に署名の分が含まれないことに注意：署名の確認は `pps_load` の前なので別に測る）。
   結果と `size nuttx` の text の増え方（`PPS_SIGN` なしとの差）を `bench/README.md` に記録してください。
5. 秘密鍵 `mykey.sec` が UF2・リポジトリに入っていないことを確かめます（機器に入るのは公開鍵だけ）。

## 実機で動かす

手元でビルドしなくても、CI（GitHub Actions の `ci` ワークフロー）の各実行の成果物 `pps-rp2350-uf2` に、
main の最新のコミットからビルドした UF2 が入っています（`pps-rp2350-usbnsh-bench.uf2` は USB の NSH で `pps bench` 入り、
`pps-rp2350-nsh.uf2` は UART0 の NSH、`pps-rp2350-usbnsh-hal.uf2` は USB の NSH でボードの入出力入り）。CI は picotool 2.3.1 を libusb なしでビルドして UF2 を作ります。

1. BOOTSEL ボタンを押しながら USB につなぐと、`RP2350` という USB ドライブが出ます。
2. `nuttx.uf2`（CI の成果物ならその `.uf2`）をそのドライブにコピーします（書き込むと自動で再起動します）。
3. `usbnsh` なら USB のシリアル（Linux では `/dev/ttyACM0`）、`nsh` なら UART0 に、115200bps の端末でつなぎます
   （例：`picocom -b 115200 /dev/ttyACM0`）。`usbnsh` では Enter を何回か押すと `nsh>` が出ます。
4. `pps selftest` を実行します。期待する結果：

```
nsh> pps selftest
pico-pico-script selftest: 12 tests (f32)
PASS decls        load   ... us  run   ... us
...
12 passed, 0 failed, 0 skipped
```

結果（時間を含む）は `bench/README.md` の「実機での確認」に記録してください。

## 埋め込んだテストとネイティブの表の作り直し

`tests/e2e/` を変えたら作り直します。`ctest` の `nuttx.tests_up_to_date`・`nuttx.natives_up_to_date` が、
置いてあるファイルが最新かを確かめ、`nuttx.host_selftest` が PC 上でセルフテストを走らせます
（`nuttx/config.h` は `tests/nuttx/` の代わりを使う）。

```sh
cargo run -q -p ppsc --bin ppsctest -- embed -o vm/port/nuttx/pps_tests.c tests/e2e/*.pico
cargo run -q -p ppsc --bin ppsbind -- vm/port/nuttx/natives.pico -o vm/port/nuttx/pps_natives.c \
    --header vm/port/nuttx/pps_natives.h --table pps_nuttx_natives
cargo run -q -p ppsc --bin ppsbind -- vm/port/nuttx/natives.pico std/math_libm.pico -o vm/port/nuttx/pps_natives_math.c \
    --header vm/port/nuttx/pps_natives_math.h --table pps_nuttx_natives
```
