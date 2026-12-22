# bench — VM の大きさと速さの記録

P4（NuttX ポート、docs/DESIGN.md §8）で測った VM の Flash・RAM 使用量を、§1 の目標と比べて記録します。
P5（Lua 5.4 との比較）の結果は、下の「Lua 5.4 との比較（P5）」にあります。

## §1 の目標との比較

| 項目 | 目標 | 結果 | |
| --- | --- | --- | --- |
| VM の Flash 使用量（検証器込み、f32 なし、Cortex-M33、`arm-none-eabi-gcc -Os`） | 16KB 以下 | **5,587 B**（2026-12-22、P28 の後。libgcc・memcpy などをリンクしても 5,504 B。直前の記録は 4,955 B（P13 の後）で、その後の増分は P21・P28 などの合計。P28 は下の節。P4 では 3,918 B、P6 段階2 で 4,295 B、P7 の言語仕様 v1 で +272 B、P8 の `CALLI` で +112 B、P9 のバックトレースで +46 B、P12 の文字列で −20 B、P13 のローカルの配列・構造体と 64KB の制限の解除で +250 B） | 達成 |
| VM の固定 RAM（`pps_vm` 構造体） | 128B 以下＋ホストが渡すバッファ | **112 B**（＋ホストが渡すバッファ。P7 で `n_gexports` などの分 +4 B、P13 で `globals_size`・`rom_size` を u32 にして +4 B） | 達成 |
| 実行中の動的確保 | なし | VM のオブジェクトが外から使う関数は `memcpy`・`memmove`・`memset`（と、f32・除算のための libgcc の関数）だけ | 達成 |
| Cortex-M0+ でも動くこと | — | M0+ 向けにビルドできる（f32 なし 5,045 B）。実機では未確認 | ビルドのみ |
| 主なターゲット RP2350（Pico 2 W、NuttX） | — | Pico 2 W の実機で、埋め込んだ e2e テスト 12 件が `pps selftest` で通る（下の「実機での確認」） | 達成 |

## VM 単体の大きさ

`sh bench/measure_vm.sh` で測れます（arm-none-eabi-gcc と newlib のヘッダが必要）。VM の4つのソースをそれぞれ
`-Os -ffunction-sections` でコンパイルした `.text`（定数を含む）と、公開 API をすべて参照する小さなファイルと
リンクして使われない部分を捨てたもの（libgcc と newlib-nano の memcpy などを含む）です。`data`・`bss` はどの構成でも 0 です
（VM は静的変数を持ちません）。

arm-none-eabi-gcc 13.2.1（Ubuntu の gcc-arm-none-eabi）。P13（ローカルの配列・構造体、opcode 101 個、モジュールの version 3）の値です。括弧内は P12 の値：

| 構成 | interp | loader | verify | mem | 合計 | リンク後 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| **M33、f32 なし（§1 の測定条件）** | 2,640 | 1,030 | 1,105 | 180 | **4,955**（4,705） | 5,128 |
| M33、f32 なし、computed goto | 4,924 | 1,030 | 1,105 | 180 | 7,239（6,973） | 7,416 |
| M33、f32 あり、soft-float | 2,884 | 1,030 | 1,105 | 180 | 5,199（4,965） | 6,896 |
| M33、f32 あり、FPU（fpv5-sp-d16） | 2,902 | 1,026 | 1,105 | 180 | 5,213（4,987） | 5,388 |
| M33、f32 なし、TRUSTED（検証器なし） | 2,640 | 1,034 | 0 | 180 | 3,854（3,598） | 4,024 |
| M0+、f32 なし | 2,876 | 1,160 | 1,173 | 198 | 5,407（5,199） | 5,928 |
| M0+、f32 あり（soft-float） | 3,100 | 1,162 | 1,197 | 198 | 5,657（5,433） | 9,968 |

P13 の増減（§1 の測定条件で +250 B、リンク後 +236 B）の内訳：interp +122 B（`LADDR`、`CALL`・`CALLI`・`pps_call` でフレーム領域を
確保して 0 にする処理とアリーナとの衝突の検査、`RET` で戻す処理、`ALLOC` の上限をフレーム領域の下端にする）、loader +112 B
（32 B のヘッダ・12 B の関数表・12 B のグローバルの公開表、予約の欄と 2^31 未満の検査、溢れない形の範囲の検査）、
verify +20 B（`LADDR` のオフセット < frame_size）、mem −4 B。`pps_vm` は `globals_size`・`rom_size` を u32 にして 108 B から 112 B に
なりました（§1 の目標 128 B の内）。フレーム領域は RAM の末尾から下へ伸びるので、新しいバッファはありません。

P12 の増減（§1 の測定条件で −20 B、リンク後 −24 B）の内訳：mem −62 B（`pps_rom_str` をなくした。`str` の引数も `pps_mem_ro` で読む）、
interp +54 B（`RET2` と、`pps_call` の `n_ret`・`CALLI` の n_ret ≤ 2 の検査）、loader +4 B（version 2）、verify −16 B
（n_ret の検査の形が変わった）。`pps_vm` は 108 B のままです。文字列の比較（`__str_eq`）と数値の書き出し（`write_i32`・`write_u32`）は
VM ではなくモジュールの中の関数なので、使うスクリプトだけが大きくなります（下の「文字列（P12）」）。

P9 の増分（§1 の測定条件で +46 B）の内訳：loader +40 B（`pps_trap_depth`・`pps_trap_caller_pc`）、interp +6 B
（トラップのときに呼び出しの深さを残す）。リンク後は +8 B です（ホストが呼ばない2つの API はリンクで捨てられる）。
`pps_vm` は増えません（使われていなかった `n_frames` に深さを残す）。デバッグ情報（`.ppd`）は PC だけのファイルで、Flash には載りません。

P8 の増分（§1 の測定条件で +112 B）の内訳：interp +68 B（`CALLI` の番号と関数表の n_args・n_ret の実行時の検査。
TRUSTED でも行うので TRUSTED も +68 B）、verify +44 B（n_ret ≤ 1 の検査と、オペランドで決まるスタックの増減）。
loader・mem は変わりません。

P7 の増分（§1 の測定条件で +272 B）の内訳：loader +138 B（version 1 の検査、グローバルのエクスポート表の検査と
`pps_find_global`）、mem +142 B（§6.2 の `pps_mem_ro`・`pps_mem_rw`・`pps_global_ptr`）、interp −8 B（`BCHKV` を足したが、
コンパイラの配置の違いで少し減った）。verify は変わりません（オペランドのない opcode は X-macro の表だけで検査できる）。

- computed goto はディスパッチを各命令の末尾に複製し、飛び先の表（256 × 4 B）を持つので約 2KB 増えます。速さとの兼ね合いは P5 で測ります。
- soft-float の構成は、リンク後に libgcc の浮動小数点の関数（`__aeabi_fadd` など）の分が増えます。RP2350（M33）は FPU があるので、FPU の構成なら増えません。

RAM：`pps_vm` 108 B、`pps_config` 52 B（`pps_vm_init` の間だけ使い、VM は中にコピーを持つ）。それ以外はホストが渡すバッファです。

| バッファ | 大きさ |
| --- | --- |
| 値スタック | 4 B × セル数 |
| 呼び出しスタック | 8 B × フレーム数 |
| RAM 領域（グローバル＋アリーナ） | モジュールの globals_size 以上 |
| ネイティブのスロット | 4 B × モジュールが使うネイティブの数 |
| 検証用の作業領域 | 一番長い関数のコード長（TRUSTED なら不要） |

モジュール自体は Flash 上に置いたまま（XIP）読みます。

## NuttX に組み込んだときの大きさ

`vm/port/nuttx`（NSH のコマンド `pps`）を入れた NuttX と、入れない NuttX の差です。
ボード `raspberrypi-pico-2:nsh`（RP2350、`-Os`、FPU あり）、NuttX d389871a・nuttx-apps ce27b02c（2026-12-17）、
arm-none-eabi-gcc 13.2.1。ビルドは `sh vm/port/nuttx/build.sh rp2350`。

| イメージ | text | data | bss |
| --- | ---: | ---: | ---: |
| pps なし | 188,932 | 272 | 9,784 |
| pps あり（既定：f32、computed goto） | 201,304（+12,372） | 272 | 38,888（+29,104） |
| pps あり（f32 なし、computed goto なし） | 198,856（+9,924） | 272 | — |

既定の構成での Flash の増分（+12,372 B）の内訳：

| 部分 | 大きさ |
| --- | ---: |
| VM（vm/src、.text 5,222 B＋.rodata 1,136 B。computed goto の表を含む） | 6,358 B |
| 埋め込んだ e2e テスト 12 件（モジュールと期待出力、`pps_tests.c`） | 3,216 B |
| コマンド本体（`pps_main.c`） | 1,384 B |
| ネイティブの表とサンク（ppsbind で生成、5 関数） | 160 B |
| 新たにリンクされた NuttX の libc の関数など | 約 1,250 B |

RAM の増分（+29,104 B の bss）はすべて `pps_main.c` の静的バッファで、Kconfig（`CONFIG_PPS_*`）で変えられます：
値スタック 1,024 B（256 セル）、呼び出しスタック 256 B（32 フレーム）、RAM 領域 8,192 B、スロット 64 B、
検証用 2,048 B、ファイルから読むモジュール用 16,384 B、セルフテストの出力の取り込み 1,024 B、`pps_vm` 104 B。
ファイルから読まずに Flash 上のモジュールだけを使うなら、モジュール用の 16KB は要りません。
ほかにタスクのスタック（`CONFIG_PPS_STACKSIZE`、既定 4KB）を実行時にヒープから取ります。

## 実機での確認

Raspberry Pi Pico 2 W（RP2350、Cortex-M33 150 MHz、プログラムは XIP の Flash から実行）で、2026-12-17 に確かめました。
`sh vm/port/nuttx/build.sh rp2350 usbnsh`（NuttX `d389871a`、arm-none-eabi-gcc 13.2.1、`CONFIG_DEBUG_FULLOPT`、
f32 あり、computed goto あり）でビルドし、USB のシリアルから実行しました。12 件すべて通ります。

時間は DWT のサイクルカウンタ（`CONFIG_ARCH_PERF_EVENTS`）で測った1回分です。load は `pps_vm_init` と
`pps_load`（検証を含む）、run はエクスポートの呼び出し（ネイティブの出力を集める `snprintf` を含む）です。
続けて2回走らせると、どちらも数％以内で同じでした。

```
nsh> pps selftest
pico-pico-script selftest: 12 tests (f32)
PASS decls        load    662 us  run      207 us
PASS exprs        load    771 us  run      279 us
PASS f32          load    676 us  run      201 us
PASS lexical      load    533 us  run      135 us
PASS longjump     load    758 us  run      135 us
PASS memory       load    680 us  run      186 us
PASS multi        load    475 us  run       73 us
PASS stmts        load    885 us  run      271 us
PASS trap_bounds  load    474 us  run       56 us
PASS trap_div0    load    428 us  run        7 us
PASS trap_stack   load    430 us  run       32 us
PASS types        load    665 us  run      232 us
12 passed, 0 failed, 0 skipped
```

ロードは PC の sim（30〜50 µs）の約 10 倍、6〜13 万サイクルかかっています。
このときの NuttX の `memset` は既定の C 版（`CONFIG_LIBC_MEMSET_OPTSPEED` も `CONFIG_ARM_M_MEMSET` も無効）で、
逆アセンブルすると Flash 上で 1 バイトずつ `strb` するループでした。`pps_load` は RAM 領域（既定 8 KB）・
検証用バッファ（2 KB）・`pps_vm` 構造体を `memset` で 0 にするので、およそ 400 µs の固定分の多くはこれと見ました。

### ARM-M 向けの memset・memcpy・memmove

NuttX の `ARM_M_MEMSET`・`ARM_M_MEMCPY`・`ARM_M_MEMMOVE`（ARM-M 向けのアセンブリ版）を1つずつ有効にして、
同じ実機で確かめました（2026-12-17、ほかの条件は上と同じ）：

| 有効にしたもの | 結果 | decls の load | trap_div0 の load |
| --- | --- | ---: | ---: |
| なし（上の結果） | 12 件 PASS | 662 µs | 428 µs |
| `ARM_M_MEMSET` | 12 件 PASS | 325 µs | 118 µs |
| `ARM_M_MEMMOVE` | 12 件 PASS | 666 µs | 423 µs |
| `ARM_M_MEMCPY` | **起動後に USB の NSH が応答しない** | — | — |
| 3つとも | **同上** | — | — |
| `ARM_M_MEMSET`＋`ARM_M_MEMMOVE` | 12 件 PASS | 324 µs | 116 µs |

`memset` をアセンブリ版にすると、どのテストでもロードが約 310 µs 縮みます（実行の時間は変わりません）。見立てどおりでした。
`ARM_M_MEMCPY` を入れると、USB の CDC/ACM は列挙されるものの NSH が入力を読まなくなり、電源を入れ直しても同じでした。
原因は確かめていませんが、NuttX の USB ドライバ（`rp23xx_usbdev.c`）は USB の DPRAM（0x50100000、
ARMv8-M の既定のメモリマップでは Device 領域）との間で `memcpy` を使っており、アセンブリ版の `memcpy` が
境界にそろっていない番地にワード単位でアクセスすると例外になる、と見ています。
そこで `build.sh rp2350` は `ARM_M_MEMSET` と `ARM_M_MEMMOVE` だけを有効にします。その構成での結果（2回走らせたうちの1回目）：

```
nsh> pps selftest
pico-pico-script selftest: 12 tests (f32)
PASS decls        load    324 us  run      227 us
PASS exprs        load    428 us  run      282 us
PASS f32          load    352 us  run      220 us
PASS lexical      load    213 us  run      142 us
PASS longjump     load    418 us  run      143 us
PASS memory       load    351 us  run      191 us
PASS multi        load    164 us  run       77 us
PASS stmts        load    551 us  run      289 us
PASS trap_bounds  load    137 us  run       65 us
PASS trap_div0    load    116 us  run       10 us
PASS trap_stack   load    112 us  run       40 us
PASS types        load    340 us  run      237 us
12 passed, 0 failed, 0 skipped
```

NuttX の sim（x86_64 の Linux 上で動く NuttX）では、`sh vm/port/nuttx/build.sh sim` で次のとおり通ります（時間は PC のものです）：

```
nsh> pps selftest
pico-pico-script selftest: 12 tests (f32)
PASS decls        load     54 us  run        6 us
...
PASS types        load     32 us  run        7 us
12 passed, 0 failed, 0 skipped
```

### 2026-12-20：P20（3a1e5e3）のセルフテスト・pps upload・ボードの入出力

Pico 2 W（上と同じ実機）に、CI（run 50612375132）が 3a1e5e3 からビルドした `pps-rp2350-usbnsh-hal.uf2`
（`PPS_HAL=1 … rp2350 usbnsh`、NuttX `d389871a`）を書き込んで確かめました。NSH の `reboot 3`（ボードの `board_reset` が
BOOTROM の BOOTSEL に入る）で `RP2350` のドライブが出るので、BOOTSEL のボタンを押さずに書き込めます。
`pps info`：`pps_vm: 112 bytes`、native slots 40、`natives: 19 (sorted), f32`。

`pps selftest`：44 件のうち 43 件 PASS、`math_libm` は SKIP（このビルドは `PPS_MATH_LIBM` なし）。主な時間：

```
pico-pico-script selftest: 44 tests (f32)
PASS decls        load    575 us  run      402 us
PASS delay_micros load    556 us  run    76471 us
PASS math         load   9805 us  run     8377 us
PASS str_lib      load   4510 us  run     1644 us
PASS trap_div0    load    382 us  run        6 us
PASS types        load    697 us  run      586 us
...
43 passed, 0 failed, 1 skipped
```

`pps upload`（README の「実機で pps FILE を確かめる手順」）：

| 確かめたこと | 結果 |
| --- | --- |
| `pps upload tests/e2e/std.pico` | `-5`・`4000000000`・`hello` … と期待どおり |
| `pps upload std.pico --save /tmp/std.ppb --run` | `saved 753 bytes to /tmp/std.ppb` の後、同じ出力 |
| `pps upload tests/e2e/trap_backtrace.pico` | `trap: BOUNDS at pc=55`、`at get (inc/backtrace_lib.pico:5:5)` から `called from main (trap_backtrace.pico:26:9)` まで |

`pps upload tests/hw/hal_rp2350.pico`（配線なし、I2C のセンサーなし）：

```
gpio1 (GPIO 6) = false
i2c0: (none)
ok   spi0 config
NG   spi0 loopback (GPIO 19 - 16)
NG   uart1 open
NG   uart1 loopback (GPIO 20 - 21)
adc0 (GPIO 26) = 1518862336  temp raw = 467140608
temp ~ 47155 C
ok   pwm2 1 kHz 25%
ok   pwm2 stop
ok   range errors
```

SPI・UART のループバックと I2C は配線がないので想定どおりです。次の 3 つは実機で動いていません（未修正）：

- **ADC の値**：RP2350 の NuttX のドライバ（`arch/arm/src/rp23xx/rp23xx_adc.c`）は 12 ビットの値を `value <<= 19` で
  32 ビットの上に寄せて渡します。`pps_hal_adc_read` はそのまま返すので、`>> 19` が要ります。戻すと温度の raw は 891
  （約 20 °C）、GPIO 26 は 2897（つないでいないピン）です。
- **GPIO の番号**：このボードの `/dev` は `gpio25`・`gpio6`・`gpio14`（ボードの `rp23xx_gpio.c` が GPIO の番号で登録する）で、
  README の表の `/dev/gpio0`〜`gpio2` はありません。`gpio_mode(0, …)`・`gpio_write(0, …)` は開けずに何もしません。
  なお Pico 2 W の基板の LED は無線チップにつながっていて、GPIO 25 では光りません。
- **UART1**：`/dev/ttyS*` が 1 つもなく、`uart_open(1, …)` が失敗します。`build.sh` で有効にした `RP23XX_UART1` が
  最終の `.config` に残っていないと見ていますが、確かめていません。NuttX は登録した順に `ttyS0` から名前を付けるので、
  UART1 だけなら `/dev/ttyS0` になる点も README の表（1 = UART1）と合いません。

ls /dev の出力：`adc0 console gpio14 gpio25 gpio6 i2c0 null pwm1 pwm4 spi0 ttyACM0 zero`。

3 つは同じ日に直しました（実機での確認は下の「再確認」）：ADC は Kconfig の `PPS_HAL_ADC_SHIFT`（RP2350 では既定 19）で右にずらす。
GPIO は番号が GPIO の番号（`/dev/gpio25`）で了承どおりなので、README の表と `tests/hw/hal_rp2350.pico` を 25・6 に直し、
`PPS_HAL_GPIO_MAX` の既定を 16 から 48 にした（16 では 25 が開けない）。UART1 は、最終の `.config` に `RP23XX_UART1=y` は
残っていて、`STANDARD_SERIAL` が無効だったのが原因（usbnsh はコンソールがシリアルでないので、UART の上位のドライバが
ビルドされない）。`build.sh` の `PPS_HAL=1` で有効にした。RP2350 のドライバは UART1 をいつも `/dev/ttyS1` として登録するので、
README の表（1 = UART1）はそのまま。

#### 再確認（fc3ffe8、2026-12-20）

直した fc3ffe8 を CI（run 50617913119）がビルドした `pps-rp2350-usbnsh-hal.uf2` を、同じ Pico 2 W に `reboot 3` で書き込みました。
`ls /dev` に `ttyS1` が増えました（`adc0 console gpio14 gpio25 gpio6 i2c0 null pwm1 pwm4 spi0 ttyACM0 ttyS1 zero`）。
`pps selftest` は前と同じく 43 件 PASS・`math_libm` が SKIP、`pps upload` の 3 つ（std・`--save … --run`・バックトレース）も
前と同じ出力でした。`tests/hw/hal_rp2350.pico`（配線なし、I2C のセンサーなし）：

```
ok   gpio25 write/read back
gpio6 = false
i2c0: (none)
ok   spi0 config
NG   spi0 loopback (GPIO 19 - 16)
ok   uart1 open
NG   uart1 loopback (GPIO 20 - 21)
adc0 (GPIO 26) = 2917  temp raw = 889
ok   adc 12-bit range
temp ~ 22 C
ok   pwm2 1 kHz 25%
ok   pwm2 stop
ok   range errors
```

3 つとも直っています：GPIO 25 は書いた値を読み返せ、`uart1 open` が通り、ADC は 0〜4095 の値（温度は室温の約 22 °C）になりました。
残る NG は SPI・UART のループバックで、線をつないでいないためです（ループバックそのものと、Pico 2 W で GPIO 25 の出力を
LED やテスターで見ることは、まだ確かめていません）。

## Lua 5.4 との比較（P5）

docs/DESIGN.md §8 の P5 です。同じ処理を pico-pico-script と Lua 5.4.9 で書き、コードの大きさ・時間・RAM を比べます。

### 比べる処理

`bench/workloads/` に、同じ計算をする `.pico` と `.lua` を対にして置いています。Lua の側はふつうの書き方にしています
（数値の `for`、構造体はフィールド名を持つテーブル、よく使う値は `local` に取る）。

| 名前 | 内容 | PC の n | マイコンの n |
| --- | --- | ---: | ---: |
| `loop` | 整数の乗算・剰余・ビット演算・分岐だけのループ | 2,000,000 | 20,000 |
| `structs` | 64 個の点（構造体 `{x, y, vx, vy}` の配列）を動かし、壁で跳ね返す。n はステップ数 | 20,000 | 200 |
| `native` | ネイティブ関数 `bench_add(a, b)`（`(a + b) & 0xFFFF` を返す C の関数）を n 回呼ぶ | 2,000,000 | 20,000 |

どちらも `run(n)` の戻り値を比べ、一致しなければ失敗にします。計測の本体は `bench/bench.c` で、PC
（`bench/bench_host.c`）と NuttX（`pps bench`）で共用します。処理は `ppsctest bench-embed` で `bench/bench_data.c`
に埋め込みます（`bench/workloads/` を変えたら作り直す。ctest の `bench.data_up_to_date` が検査します）：

```sh
cargo run -q -p ppsc --bin ppsctest -- bench-embed -o bench/bench_data.c bench/workloads/*.pico
```

測るもの：

- **コード**：pps は `.ppb` の大きさ。Lua はソースをコンパイルし、`lua_dump` でデバッグ情報を除いた（strip した）チャンクの大きさ。
  どちらも PC でコンパイルしておいたものを読み込む想定です。
- **ロード**：pps は `pps_vm_init`＋`pps_load`（検証を含む）。Lua は `lua_newstate`＋strip したチャンクの読み込み＋最上位の実行。
- **実行**：`run(n)` 1 回の時間。何回か走らせた最小値。`structs` はその前に毎回 `setup()` を呼びます（時間に含めない）。
- **RAM**：pps は `sizeof(pps_vm)`＋グローバル＋値スタックと呼び出しスタックの最大使用量（詰め物で調べる）＋ネイティブの対応表。
  Lua は `lua_Alloc` を通ったヒープの最大使用量（`malloc` の管理領域を含まない）。「実行」はロード後に完全な GC をしてから
  `run` を走らせた間のピーク、「ロード時」は pps なら検証用バッファの使用量を足したもの、Lua なら読み込み中のピークです。
  どちらも C のスタックは含みません。pps の設定は NuttX ポートの既定値（値スタック 256 セル、RAM 8 KB など）です。

### PC（x86_64）

`sh bench/measure_lua.sh` で測れます（Lua のソースは lua.org から取り、sha256 を確かめます）。`cc -O2`（gcc 13.3）、
pps は f32 あり・computed goto、Lua はコアと `lauxlib` だけ（標準ライブラリは使わない）。PC はポインタが 8 バイトなので、
RAM（特に Lua）はマイコンより大きく出ます。2026-12-17 の結果：

| 処理 | | コード [B] | ロード [µs] | 実行 [ms] | RAM 実行 [B] | RAM ロード時 [B] |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| loop | pps | **91** | **5** | 46.8 | **208** | **250** |
| | Lua（64 ビット整数） | 195 | 11 | 31.6 | 5,453 | 5,741 |
| | Lua（LUA_32BITS） | 175 | 13 | **28.3** | 5,453 | 5,741 |
| structs | pps | **413** | **11** | 98.1 | **1,240** | **1,497** |
| | Lua（64 ビット整数） | 586 | 18 | 101.1 | 17,233 | 17,233 |
| | Lua（LUA_32BITS） | 558 | 29 | **83.4** | 17,233 | 17,233 |
| native | pps | **81** | **3** | **27.3** | **212** | **236** |
| | Lua（64 ビット整数） | 158 | 13 | 46.8 | 5,505 | 5,749 |
| | Lua（LUA_32BITS） | 150 | 14 | 48.3 | 5,505 | 5,749 |

実行の時間は、走らせるたびに 1 割ほどぶれます（PC はほかの処理と共用のため。実機ではぶれは 0.3% 以内）。

### Flash（Cortex-M33、`arm-none-eabi-gcc -Os`、単精度 FPU）

同じく `sh bench/measure_lua.sh` で測れます。「オブジェクト」は VM（Lua はコア＋`lauxlib`）のオブジェクトの `.text` の合計、
「リンク後」はホストが使う API を参照する小さなファイルとリンクし、使われない部分を捨てたもの（newlib-nano と libgcc を含む。
Lua はここで `snprintf`・`strtod`・`setjmp` などを引き込む）です。「パーサなし」は、Lua のコンパイラ（`lparser`・`llex`・`lcode`）を
外し、strip したバイトコードだけを読む構成です（pps と同じく PC でコンパイルする使い方）。

| | オブジェクト [B] | リンク後 [B] |
| --- | ---: | ---: |
| pps（f32 なし） | **5,583** | **5,508** |
| pps（f32 あり） | 5,847 | 5,772 |
| Lua 5.4.9（LUA_32BITS、パーサあり） | 67,557 | 88,588 |
| Lua 5.4.9（LUA_32BITS、パーサなし） | 49,163 | 69,708 |

NuttX のイメージでは、`PPS_BENCH=1` で Lua と比較の処理を入れると text が 209,432 B から 274,812 B に増えます（+65 KB。
Lua のコア、`bench.c`、比較用に 2 つ目の pps の静的バッファなど）。

### 実機（RP2350）

`PPS_BENCH=1 sh vm/port/nuttx/build.sh rp2350 usbnsh` でビルドし、NSH で `pps bench` を走らせます（引数は繰り返しの回数で、既定は 3）。
Lua は LUA_32BITS（32 ビット整数・float）です。sim でも `PPS_BENCH=1 sh vm/port/nuttx/build.sh sim` で動きます（CI で、結果が一致
することを確かめています。sim の時間は参考になりません）。

Pico 2 W（RP2350、Cortex-M33 150 MHz、XIP の Flash から実行）での結果です（2026-12-17、9d5c985 を `PPS_BENCH=1 ... rp2350 usbnsh`
でビルドしたもの。版の文字列の「-dirty」は NuttX のツリーのことで、ビルドで触れたファイルの時刻のために付きます）。
`pps selftest` も 12 件すべて通りました。`pps info` では `pps_vm` は 104 B です。

```
nsh> pps bench
pico-pico-script vs Lua 5.4.9 (lua_Integer 32 bit), sizeof(pps_vm) = 104 B, repeat 3
workload      n vm   code B  load us    run us   ram B ramld B   result
loop      20000 pps      91      214     45054     136     178   930803
loop      20000 lua     175     1021     32405    3219    3373   930803
native    20000 pps      81      194     26275     136     160    39664
native    20000 lua     150     1014     62431    3235    3365    39664
structs     200 pps     413      533    112110    1168    1425    61864
structs     200 lua     558     1250     81848   17869   17869    61864
bench ok
```

run の時間は repeat を 1・3・10 と変えても 0.3% 以内で同じでした（Lua の structs の repeat 10 だけ 3% 長い）。
この計測のときは、Lua の GC はロードの後に 1 回だけしていたので、`structs` で `setup()` が作るテーブルのごみの回収の時期により、
Lua の RAM が 10,573〜21,229 B とぶれました。今は毎回 `run` の直前に完全な GC をするように直しています（PC では repeat に
よらず同じ値になることを確認。実機ではまだ測り直していません）。pps の値は毎回同じです。

pps ÷ Lua（repeat 3 の値）：

| 処理 | コード | ロード | 実行 | RAM 実行 | RAM ロード時 |
| --- | ---: | ---: | ---: | ---: | ---: |
| loop | 0.52 | 0.21（4.8 倍速い） | **1.39（遅い）** | 1/24 | 1/19 |
| native | 0.54 | 0.19（5.2 倍速い） | **0.42（2.4 倍速い）** | 1/24 | 1/21 |
| structs | 0.74 | 0.43（2.3 倍速い） | **1.37（遅い）** | 1/15（ぶれの幅で 1/9〜1/18） | 1/13（同 1/7〜1/15） |

1 周あたりにすると、loop は pps 2.25 µs（約 338 サイクル、17 命令で 1 命令あたり約 20 サイクル）、Lua 1.62 µs（約 243 サイクル、
9 命令で 1 命令あたり約 27 サイクル）。native の 1 呼び出しは pps 1.31 µs（約 197 サイクル）、Lua 3.12 µs（約 468 サイクル）です。

### 分かったこと

- **大きさ**は、どの項目も pps が小さくなりました。VM の Flash は Lua の約 1/17（パーサなしの Lua と比べて約 1/12）、
  コードは 1/1.4〜1/2、RAM は実機で 1/9〜1/24 です。ロードは実機で 2.3〜5.2 倍速い。
- **ネイティブ呼び出し**は pps が実機で 2.4 倍、PC で約 1.7 倍速い（Lua は引数をスタックに積み、`luaL_checkinteger` で型を確かめる）。
- **純粋な計算（loop・structs）では、pps が Lua より約 1.4 倍遅い**（実機）。PC でも loop は約 1.5 倍遅く、structs は同じくらいでした。
  DESIGN.md の「実行速度で Lua に勝る」は、計算の多い処理ではまだ満たしていません。
  理由は命令の数です。loop の 1 周は、Lua では 9 命令（レジスタ型。`MULK`・`ADD`・`MODK`・`BANDK`・`EQI` など、オペランドに
  レジスタと定数を直接取る）、pps では 17 命令（スタック型。`LDL`・`PUSH_I8`・`MUL` のように、値の出し入れが別の命令になる）です。
  1 命令は pps のほうが軽い（実機で約 20 サイクルと約 27 サイクル）ものの、命令の振り分けの回数が約 2 倍なので負けます。
  structs では、pps は `ps[i].x` のたびに `GADDR`・`LDL`・`BCHK`・`IDX`・`LD32` の 5 命令で番地を計算し直しますが、
  Lua の側は `local p = ps[i]` で要素を 1 回だけ取り出しています。
- 改善の候補（DESIGN.md §9 の「比較＋分岐の融合命令」や、よく出る命令の組み合わせをまとめた命令、配列の要素の番地の再利用）は、
  仕様（opcode）の変更を伴うので、別に決めます。

## 高速化（P6）

docs/DESIGN.md §8 の P6 です。完了条件は、RP2350 の実機で loop・structs・native の実行時間がどれも Lua 5.4（LUA_32BITS）以下に
なることです。2段階で進めます（内容は DESIGN.md §8、コンパイラの側は `compiler/README.md` の「最適化」）。

### 段階1：仕様を変えない改善

- コンパイラ：`while` の条件を末尾に置く、条件の `&&`・`||`・`!`・`x == 0` を直接ジャンプにする、要素の番地を隠れローカルで使い回す
- NuttX ポート：`interp.c` だけを `-O2` でビルドする（`CONFIG_PPS_INTERP_O2`、既定 y）。`-Os` では GCC が computed goto の振り分けを
  1か所にまとめるので、毎命令に分岐が1つ増えていた。`-O2` では各命令の末尾に複製される

1周あたりに実行する命令の数（`run` の中だけ。命令ごとに数えた計測版の VM で数えたもの）：

| 処理 | P5 | 段階1 | Lua 5.4 |
| --- | ---: | ---: | ---: |
| loop | 19.3 | **17.3** | 9 |
| structs（1点あたり） | 68.3 | **43.3** | — |
| native | 10.0 | **9.0** | — |

コードの大きさ：loop 91 → 90 B、structs 413 → 277 B、native 81 B（変わらず）。e2e のテストのモジュールは同じか小さくなりました
（`memory` 309 → 303 B、`stmts` 450 → 434 B）。

VM の Flash：§1 の測定条件（`-Os`）の値は変わりません（コンパイラだけの変更）。NuttX ポートの `interp.c` は、M33・単精度 FPU で
4,496 → 4,624 B（+128 B、f32 あり）、f32 なしなら 4,064 → 4,232 B（+168 B）です。

PC（x86_64、`sh bench/measure_lua.sh`、Lua は LUA_32BITS）での実行時間 [ms]。PC は以前から `-O2` なので、効いているのはコンパイラの側だけです：

| 処理 | P5 の pps | 段階1の pps | Lua |
| --- | ---: | ---: | ---: |
| loop | 46.8 | 42.1 | 28.2 |
| structs | 98.1 | **65.2** | 83.3 |
| native | 27.3 | 24.9 | 48.4 |

PC では structs が Lua より速くなりました。loop はまだ遅い。

#### 実機（RP2350）での段階1の結果

Pico 2 W（150 MHz、XIP の Flash から実行）で、9ca9dfc を `PPS_BENCH=1 sh vm/port/nuttx/build.sh rp2350 usbnsh` でビルドしたもの。
`pps selftest` は 13 件すべて通り、`pps bench` は3つの処理すべてで `bench ok` でした（repeat 1・3・10 で run の差は 0.3% 以内）。
repeat 3 の値：

| 処理 | P5 の pps [µs] | 段階1の pps [µs] | 変化 | Lua [µs] | pps ÷ Lua | 完了条件（≤ Lua） |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| loop | 45,054 | **32,787** | −27.2% | 32,531 | 1.008 | **未達**（0.8% 遅い） |
| structs | 112,110 | **59,325** | −47.1% | 81,332 | 0.73 | 達成 |
| native | 26,275 | **21,739** | −17.3% | 62,883 | 0.35 | 達成 |

1周あたりのサイクル数（150 MHz）。命令の数の減り方（loop −10%、structs −37%）より速くなったのは、`interp.c` を `-O2` にして
振り分けを各命令に複製した効果です（loop では1命令あたり約 17.5 → 14.2 サイクル）：

| 処理 | P5 | 段階1 | 段階1の1命令あたり |
| --- | ---: | ---: | ---: |
| loop（1周） | 約 338 | 約 246 | 約 14.2 |
| structs（1点・1ステップ） | 約 1,314 | 約 695 | 約 16.1 |
| native（1呼び出し） | 約 197 | 約 163 | 約 18.1 |
| Lua の loop（1周、9 命令） | 約 243 | 約 244 | 約 27 |

コード・RAM：structs のコード 413 → 277 B、ロード時の RAM 1,425 → 1,314 B。実行中の RAM は変わりません（loop・native 136 B、
structs 1,168 B）。Lua の structs の RAM は、e00e3ce で毎回 run の前に完全な GC をするようにしたので 10,573 B にそろいました。

気づいた点：

- loop だけ完了条件に届きません。1周あと約 2 サイクル（1%）減らせば並ぶので、段階2の比較＋分岐の融合命令（1周で命令が1つ減る）で足りる見込みです。
- 1回だけ走らせて測るもの（`pps selftest` の各テストの load・run と、`pps bench` の load）は、P5 のファームウェアより長いものがありました
  （Lua の load は約 25%、selftest の exprs の run は 282 → 429 µs など）。Lua のロードの処理は P5 から変えていないので、
  ファームウェアの配置が変わって、XIP のキャッシュが冷えた状態での読み込みが増えたためと考えられます（調べてはいません）。
  何回か走らせて最小値を取る `pps bench` の run は、pps がどれも速くなっています。

### 段階2：比較＋分岐と LDF32（opcode を足す）

spec/bytecode.md に、比較＋分岐 `BR_EQ`〜`BR_GE_U`（0x80〜0x89、rel8）と、ローカルの ref からの読み出し `LDF32 idx, off`（0x90）を
足しました（コア 76 → 87 個）。コンパイラは、条件の整数の比較を `BR_*` にし（rel8 で届かなければ比較命令＋`JNZ`）、`LDL idx` の直後の
`LD32 off` を `LDF32` にまとめます。

1周あたりに実行する命令の数：

| 処理 | P5 | 段階1 | 段階2 | Lua 5.4 |
| --- | ---: | ---: | ---: | ---: |
| loop | 19.3 | 17.3 | **16.3** | 9 |
| structs（1点あたり） | 68.3 | 43.3 | **32.2** | — |
| native | 10.0 | 9.0 | **8.0** | — |

コードの大きさ：loop 90 → 89 B、structs 277 → 268 B、native 81 → 80 B。

VM の Flash の増分（P6 の完了条件の記録）：

| 構成 | 段階1まで | 段階2 | 増分 |
| --- | ---: | ---: | ---: |
| §1 の測定条件（M33、f32 なし、`-Os`、switch）。VM 全体 | 3,918 | 4,295 | +377（interp +314、verify +63） |
| M33、f32 あり、FPU。VM 全体 | 4,234 | 4,553 | +319 |
| NuttX ポートの `interp.c`（M33、FPU、computed goto、`-O2`）、f32 あり | 4,624 | 4,904 | +280 |
| 同、f32 なし | 4,232 | 4,532 | +300 |
| NuttX（`raspberrypi-pico-2:usbnsh`、`PPS_BENCH=1`）の text | 275,452 | 275,736 | +284 |

増分の多くは11個の命令の処理（1個 20 B 前後）で、残りは switch の表と検証器の opcode 表が 0x70 → 0x91 項目に伸びた分です。
§1 の目標（16KB 以下）は満たしたままです。

PC（x86_64、`sh bench/measure_lua.sh`、Lua は LUA_32BITS）での実行時間 [ms]：

| 処理 | P5 の pps | 段階1 | 段階2 | Lua |
| --- | ---: | ---: | ---: | ---: |
| loop | 46.8 | 42.1 | **38.9** | 28.9 |
| structs | 98.1 | 65.2 | **50.6** | 79.7 |
| native | 27.3 | 24.9 | **23.3** | 48.6 |

#### 実機（RP2350）での段階2の結果：P6 の完了条件を満たした

Pico 2 W（150 MHz、XIP）で、ce147de を `PPS_BENCH=1 sh vm/port/nuttx/build.sh rp2350 usbnsh` でビルドしたもの。
`pps selftest` は 13 件すべて通り、`pps bench` は3つの処理すべてで `bench ok` でした（repeat 1・3・10 で pps の run の差は 0.3% 以内）。
repeat 3 の値：

| 処理 | P5 [µs] | 段階1 [µs] | 段階2 [µs] | 段階1からの変化 | Lua [µs] | pps ÷ Lua | 完了条件（≤ Lua） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| loop | 45,054 | 32,787 | **32,018** | −2.3% | 32,540 | **0.984** | 達成 |
| structs | 112,110 | 59,325 | **52,802** | −11.0% | 81,292 | **0.65** | 達成 |
| native | 26,275 | 21,739 | **20,007** | −8.0% | 62,869 | **0.32** | 達成 |

loop は repeat 1・3・10 のどれでも Lua より 1.5〜1.6% 速く、測定のぶれ（0.3% 以内）より大きい差です。
P5 からは loop −29%、structs −53%、native −24% になりました。

1周あたりのサイクル数（150 MHz）：

| 処理 | 段階1 | 段階2 | 段階2の1命令あたり |
| --- | ---: | ---: | ---: |
| loop（1周） | 約 246 | **約 240** | 約 14.7 |
| structs（1点・1ステップ） | 約 695 | **約 619** | 約 19.2 |
| native（1呼び出し） | 約 163 | **約 150** | 約 18.8 |
| Lua の loop（1周、9 命令） | 約 244 | 約 244 | 約 27 |

命令の数の減り方（loop −5.8%、structs −26%）より時間の減り方（−2.3%、−11%）が小さいのは、`BR_*` と `LDF32` が2命令分の仕事を
1命令でするためで、減ったのは振り分けの分です。

コード・RAM：コードは loop 89 B、structs 268 B、native 80 B。実行中の RAM は変わりません（loop・native 136 B、structs 1,168 B）。

気づいた点：

- loop の差は約 4 サイクル／周（1.6%）と小さく、コンパイラの版や最適化、コードの配置（XIP のキャッシュ）で逆転しうる幅です。
  差を広げるなら、見送った即値付きの演算（DESIGN.md §8 の E。loop の `PUSH_I8 7`＋`MUL` など）が候補です。
- 1回だけ走らせて測るもの（Lua の load、`pps selftest` の load）は段階1より 5〜10% 長いものがありました。
  処理は変えていないので、段階1と同じくファームウェアの配置が変わったことによるキャッシュの冷え方の差と考えられます（調べてはいません）。
  何回か走らせる `pps bench` の pps の load は、段階1と同じか短くなっています。

## 言語仕様 v1（P7）の実機での確認

Pico 2 W（150 MHz、XIP）で、72b5053 を `PPS_BENCH=1 sh vm/port/nuttx/build.sh rp2350 usbnsh` でビルドしたもの（2026-12-17）。
報告の全文は `bench/results/2026-12-17-rp2350-p7.md`。

- `pps info`：`pps_vm` は 108 B（段階2の 104 B から +4 B。§1 の目標 128 B 以下）。ネイティブは 4 個（`assert` が組み込みになった）。
- `pps selftest`：21 件すべて通る（2回）。P7 で足した 8 件（`builtins`・`builtins_f32`・`enums`・`literals`・`refs`・
  `trap_assert`・`trap_slice`・`trap_user`）を含みます。既存の 13 件の時間は段階2とおおむね同じです。
- `pps bench`：3つの処理すべてで `bench ok`（repeat 1・3・10）。pps のバイトコードの大きさは変わらず、RAM は `pps_vm` の分 +4 B。

repeat 3 の値：

| 処理 | 段階2の pps [µs] | P7 の pps [µs] | 変化 | 段階2の Lua [µs] | P7 の Lua [µs] | pps ÷ Lua | P6 の条件（≤ Lua） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| loop | 32,018 | **32,051** | +0.1% | 32,540 | 32,111 | **0.998** | 満たす（差 0.2%） |
| structs | 52,802 | **52,293** | −1.0% | 81,292 | 80,944 | **0.65** | 満たす |
| native | 20,006 | **19,874** | −0.7% | 62,869 | 63,001 | **0.32** | 満たす |

気づいた点：

- pps の速さは段階2と変わりません（P7 は速さを狙った変更をしていない）。一方で Lua の loop が 1.3%（約 3 サイクル／周）速くなり、
  loop の差は 1.6% から 0.2%（約 0.4 サイクル／周）に縮みました。Lua のソースは同じなので、ファームウェアが 3 KB 大きくなって
  コードの配置（XIP のキャッシュの当たり方）が変わったためと考えられます（調べてはいません）。Lua のロードが約 10% 短くなったのも同じ理由と見ています。
- このため、loop で Lua 以下という P6 の条件は、ほかのコードが増えるだけで崩れうる状態です。安定した余裕を取るなら、
  interp.c のホットループを RAM に置く、即値付きの演算（DESIGN.md §8 の E）で命令を減らす、などが候補です。

## 文字列（P12）

`str` を場所と長さの 2 セルにし、範囲・`==`・`match`・`print`／`println`／`f"..."` を足しました（DESIGN.md §4.8）。

- **VM**：上の表のとおり §1 の測定条件で 4,705 B（P9 から −20 B）。`pps_vm` は 108 B のまま。
- **モジュール**：使わない関数は入らないので、文字列も `print` も使わないスクリプトの大きさは変わりません（`bench/workloads/` の
  3 つは、コードの大きさ 89・80・268 B が P11 と同じ）。使うと入る関数（コードの大きさ）：

  | 関数 | コード [B] | ROM [B] | 入る条件 |
  | --- | ---: | ---: | --- |
  | `write_u32`（std.pico） | 67（2026-12-20 から 130） | 10（`"0123456789"`。2026-12-20 から 240：10 のべきの表と `"00"`〜`"99"`） | 符号なしの値を `print` する（`write_i32` からも呼ぶ） |
  | `write_i32`（std.pico） | 23 | 1（`"-"`） | 符号付きの値を `print` する |
  | `__str_eq`（コンパイラが作る隠れた関数） | 35 | 0 | `str` の `==`・`!=`・`match` |

  `println("n=", 42)` のような定数だけの出力は、まとめた文字列 1 つと `write_str` の呼び出し 1 回（コード 7 B）です。
  `write_u32` は上の桁から 1 桁ずつ `write_str` を呼ぶので、RAM のバッファもグローバル変数も使いませんが、桁の数だけ
  ネイティブ呼び出しがあります（速さが要る出力は、ポートのネイティブ関数にしてください）。
  2026-12-20 に 2 桁ずつに変えました（下の「数の書き出し」）。
- **ネイティブの `str` の引数**：NUL 終端のない「ポインタと長さ」にしたので、サンクは `pps_mem_ro` で範囲を確かめるだけです
  （3 言語のバインドの大きさは `bind/README.md`）。
- **PC の道具**：プレイグラウンドのコンパイラ `ppsc.wasm` は 490,679 B から 562,224 B（+71.5 KB、+15%）に増えました
  （`-Os`・LTO・`panic=abort`。範囲・`match`・`print` の型検査、使わない関数を除く 2 回目のコンパイル、`f"..."` の字句解析）。
  `pps_vm.wasm` は 14,210 B です。

## 数の書き出し（std.pico の write_u32、2026-12-20）

`print` が数を書く `write_u32` は、P12 で C のネイティブ関数（`print_u32`）から `std.pico` の pico-pico-script に移したため、
1 桁ごとの `write_str` の呼び出しと、1 桁に 3 回の割り算（桁数を数えるのにさらに最大 9 回）で遅くなっていました。
バッファを使わない決まり（P12）はそのままに、10 のべきの表で桁数を決め、`"00"`〜`"99"` の表で上の桁から 2 桁ずつ
`write_str` に渡す形にしました（割り算は 2 桁に 1 回、余りは掛け算と引き算。呼び出しは桁数の半分）。

PC（posix の `pps_run`、`-DCMAKE_BUILD_TYPE=Release`）で、疑似乱数の u32 を 20 万個 1 行ずつ書いた時間（`bench/print_u32.pico`、
出力は `/dev/null`、5 回）：

| | 時間 | `write_u32` のコード | ROM |
| --- | ---: | ---: | ---: |
| 1 桁ずつ（P12〜） | 0.104〜0.110 s | 67 B | 10 B |
| **2 桁ずつ** | **0.065〜0.066 s（約 38% 短い）** | 130 B | 240 B |
| 参考：C のネイティブ `print_u32`（P12 より前の形） | 0.012〜0.014 s | — | — |

表は `const` なので、数を `print` しないスクリプトには入りません。実機ではまだ測っていません（`write_str` の 1 回が
シリアルへの出力になるので、呼び出しが半分になる分、PC より差が開く見込み）。


## 数学のライブラリ（std/math.pico、2026-12-20）

C の cmath にあたる f32 の関数の 2 つの版、pico-pico-script で書いた `std/math_f32.pico`（「pico」）と、C の libm を呼ぶネイティブの
`std/math_libm.pico`（「libm」、DESIGN.md §10.8）を、C の libm（double で計算して float に丸めた値）と比べた結果です
（`tests/math/math_cmp.c`。関数ごとに特別な値 42 個と、20 万個の入力（半分は範囲内の一様、半分は float のビット列の一様））。
`sin`・`cos`・`tan` の「全体」は |x| が 10^38 までです。速さは PC（x86_64、`-DCMAKE_BUILD_TYPE=Release` の VM、glibc）で 1 回の呼び出しの時間、
「C の float 版」は C から `sinf` などを直に呼んだ時間。大きさは、その関数だけを使ったときのバイトコードと ROM（使わない関数は入らない）。
libm の版は 1 回 11〜24 ns で、ほとんどがネイティブの呼び出しの手間です。libm の版の誤差はポートの libm のもの（ここでは glibc）。

作り直し：`ppsc tests/math/math_test.pico std/math.pico std/math_f32.pico -o mt.ppb`（libm の版は `std/math_libm.pico`）のあと
`math_cmp mt.ppb --report --bench`。

| 関数 | 誤差（ulp）pico | 誤差 libm | 速さ pico | 速さ libm | C の float 版 | 大きさ pico（コード＋ROM） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `sqrt` | 0.00 | 0.00 | 158 ns | 11 ns | 2 ns | 350 B |
| `cbrt` | 0.50 | 0.94 | 323 ns | 20 ns | 11 ns | 453 B |
| `floor` | 0.00 | 0.00 | 35 ns | 12 ns | 1 ns | 57 B |
| `ceil` | 0.00 | 0.00 | 34 ns | 15 ns | 1 ns |  |
| `round` | 0.00 | 0.00 | 42 ns | 12 ns | 2 ns | 83 B |
| `trunc` | 0.00 | 0.00 | 24 ns | 11 ns | 1 ns |  |
| `exp` | 0.85 | 0.50 | 141 ns | 12 ns | 3 ns | 356 B |
| `expm1` | 1.69 | 0.75 | 151 ns | 23 ns | 9 ns |  |
| `exp2` | 0.93 | 0.50 | 233 ns | 14 ns | 3 ns |  |
| `log` | 0.73 | 0.73 | 113 ns | 12 ns | 3 ns | 246 B |
| `log1p` | 1.05 | 0.72 | 146 ns | 16 ns | 7 ns |  |
| `log2` | 1.39 | 0.60 | 113 ns | 14 ns | 3 ns |  |
| `log10` | 1.30 | 1.59 | 120 ns | 16 ns | 6 ns |  |
| `sin` | 1.88 | 0.56 | 162 ns | 12 ns | 4 ns | 1076 B＋32 B |
| `cos` | 1.88 | 0.56 | 160 ns | 12 ns | 4 ns |  |
| `tan` | 3.37 | 0.86 | 209 ns | 22 ns | 13 ns | 1074 B＋32 B |
| `sin`（全体） | 1.48 | 0.56 | 164 ns | 15 ns | 4 ns |  |
| `cos`（全体） | 1.58 | 0.56 | 159 ns | 12 ns | 4 ns |  |
| `tan`（全体） | 2.97 | 1.33 | 208 ns | 22 ns | 12 ns |  |
| `asin` | 1.48 | 0.87 | 213 ns | 13 ns | 4 ns | 983 B＋32 B |
| `acos` | 1.71 | 0.87 | 207 ns | 13 ns | 5 ns |  |
| `atan` | 0.72 | 0.72 | 92 ns | 14 ns | 7 ns |  |
| `sinh` | 2.39 | 1.76 | 180 ns | 17 ns | 7 ns |  |
| `cosh` | 2.05 | 1.76 | 162 ns | 14 ns | 4 ns |  |
| `tanh` | 2.15 | 2.07 | 155 ns | 24 ns | 11 ns | 629 B |
| `fmod` | 0.00 | 0.00 | 72 ns | 20 ns | 4 ns | 132 B |
| `atan2` | 1.33 | 1.33 | 184 ns | 21 ns | 11 ns | 515 B＋32 B |
| `pow` | 2.02 | 0.50 | 452 ns | 16 ns | 7 ns | 1102 B |
| `hypot` | 1.87 | 0.50 | 210 ns | 13 ns | 3 ns | 455 B |

pico の版の f32 の関数を全部使うと 4622 B＋ROM 64 B。2026-12-20 に指数部をビットで読み書きする形（組み込み `f32_bits`・`f32_from_bits`）に
書き直し、同じ PC で `sqrt`・`exp`・`log`・`pow` が約 2〜3 倍速くなり（例：`log` 362 → 113 ns、`pow` 872 → 452 ns）、2 のべきの表（ROM 56 B）が要らなくなりました。
`ldexp` は C の `ldexpf` とビットまで一致、整数の関数と乱数の列も `math_cmp` が確かめています。

**libm の版の Flash**（Cortex-M33、`arm-none-eabi-gcc -Os`、newlib-nano）：27 個のグルーと表で 1122 B、libm を含めて全部で 14780 B。
関数ごとの libm の大きさは、`sqrtf`・`floorf` 8 B（1 命令）、`fmodf` 528 B、`expf` 876 B、`logf` 717 B、`atan2f` 852 B、`asinf` 733 B、`tanhf` 1132 B、
`powf` 2388 B、`sinf`・`tanf` 約 4 KB（大きな引数の還元の表を含み、`sinf`・`cosf`・`tanf` で共有）。表から全部を参照するので、
`CONFIG_PPS_MATH_LIBM` を入れると、スクリプトが使うかどうかにかかわらず全部入ります。
実際の NuttX（RP2350、`build.sh rp2350 usbnsh`、ツールチェーンの newlib の libm）では、`PPS_MATH_LIBM=1` で text が 261112 → 275976 B（+14864 B）、
bss が +96 B（`PPS_MAX_SLOTS` を 16 → 40）でした（2026-12-20）。

実機（RP2350）での速さは、`bench/math_speed_f32.pico`・`bench/math_speed_libm.pico` で測ります（手順は `vm/port/nuttx/README.md`、まだ測っていない）。

## ボードの入出力（std/gpio.pico など、P20、2026-12-20）

`PPS_HAL=1 sh vm/port/nuttx/build.sh rp2350 usbnsh` の `nuttx` の text は 290,292 B で、`PPS_HAL` なしの 277,320 B より
12,972 B 増えました。そのうち pps の側は 2,394 B（実装 `pps_hal_nuttx.c` 1,578 B、13 個のグルーと表 816 B。bss は 772 B で、
SPI のバッファ 2 × 256 B と開いた fd の表）で、残りは NuttX の I2C・SPI・ADC・PWM・UART1・GPIO のドライバと termios です。
`PPS_HAL` を入れないビルドは変わりません。実機での動作の確認は `vm/port/nuttx/README.md` の手順（`tests/hw/hal_rp2350.pico`）で、
まだ記録はありません。

## 止める要求（pps_request_stop、P21、2026-12-21）

後ろへ飛ぶ分岐 16 か所（`JMP`・`JZ`・`JNZ`・`*_S`・`TSWITCH`・`BR_*` 10 個）と `CALL`・`CALLI` で、`volatile` の 1 バイトの印を読みます
（`pps_vm` は大きくならない。DESIGN.md §6.4・§10.10）。

- **Flash**：この環境には `arm-none-eabi-gcc` がなく、ARM での値は測っていません（`sh bench/measure_vm.sh` か CI の測定で確かめてください）。
  代わりに x86-64 の `gcc -Os`（f32 あり、computed goto あり）で VM の 4 つのソースの `.text` の合計を比べると、10,705 B → 11,104 B（+399 B）でした。
  案をまとめたときの見込み（数十 B）より大きいです。地点が 18 か所あり、それぞれで比較・分岐が増えるためです。Thumb-2 では地点ごとの命令が短く、
  これより小さくなる見込みですが、確かめていません。16 KB の目標（§1）には余裕があります。
- **速さ**（PC、x86-64、`gcc -O2`、`pps_call` 1 回の時間。`loop` は n = 20,000,000、`structs` は 20,000、`native` は 2,000,000 を各 3 回）：
  `loop` 454〜466 ms（前 500〜518 ms）、`structs` 49〜57 ms（前 49〜81 ms）、`native` 248〜268 ms（前 254〜301 ms）。
  測れる遅くなりはありませんでした（ばらつきの範囲か、新しい方が少し速い）。RP2350 の実機での速さは測っていません。

## 割り込み・イベント（std/event.pico、P22、2026-12-21）

VM 本体（`vm/src`）は変えていないので、VM の Flash・RAM・速さは P21 のままです。ポート共通の部品 `vm/port/event/pps_event.c`
（キュー・登録・タイマー・ループ）は、x86-64 の `gcc -Os` で text 2,171 B、bss 328 B（キュー 16 × 8 B、登録 8 個、捨てた数など）です。
この環境には `arm-none-eabi-gcc` がなく、ARM（Cortex-M33）での値は測っていません（ポインタが 4 B になるので、これより小さくなる見込みです）。
グルー（5 個）と、NuttX の `pps_events_nuttx.c`（`PPS_EVENT_GPIO` のシグナル）は別に増えます。プレイグラウンドの `pps_vm.wasm` は 24,685 B です。
`PPS_EVENT` を入れない NuttX のビルドと、`std/event.pico` を使わないスクリプトは変わりません。実機（RP2350）の確認はまだです（手順は `vm/port/nuttx/README.md`）。

## タスク（task・yield、P28、2026-12-22）

opcode `YIELD`（0x70）と `pps_task_init`・`pps_task_run` の追加後、`sh bench/measure_vm.sh`（`arm-none-eabi-gcc` 13.2.1、`-Os`）で測った VM の Flash（text）：
M33 f32 なし 5,587 B（interp 3,166、loader 1,100、verify 1,141、mem 180。リンク後 5,504 B）、M33 f32 あり FPU 5,847 B、M33 TRUSTED 4,446 B、M0+ f32 なし 6,025 B。
`pps_vm` は 112 B のままです。x86-64 の `-Os` では P28 だけで +766 B でした（案の見込み 200〜350 B より大きい）。§1 の目標（16 KB 以下）には余裕があります。
表の 4,955 B（P13 の後）からの +632 B は、その間の P21（止める要求）・P28 などの合計で、段階ごとには測っていません。
Lua との比較の表（Flash）は `sh bench/measure_lua.sh` で測り直し、pps（f32 なし）を 5,583 B（リンク後 5,508 B）、f32 あり 5,847 B（5,772 B）にしました。PC での時間・RAM の表は P6 のときの値です。

## 複数のスクリプトの同時実行（pps multi、P30、2026-12-22）

`PPS_HAL=1 PPS_EVENT=1 sh vm/port/nuttx/build.sh rp2350 usbnsh` の `nuttx` 全体を、直前の版（d9e08fc）と比べた値です（`arm-none-eabi-size`）。
text 307,528 → 309,560（+2,032 B）、bss 42,528 → 121,632（+79,104 B。`PPS_INSTANCES` 4 本の、増えた 3 本分のバッファ）。
実行中はこのほかに、本ごとのスレッドのスタック（`PPS_STACKSIZE`、既定 4 KB）をヒープから取ります。1 本分の静的な領域は 26 KB ほど
（`pps info` の `instances:`。sim では 26,336 B）。VM（`vm/src`）は変えていないので、VM の Flash・RAM は変わりません。実機の速さは測っていません。

## VM の速さの点検（2026-12-22）

P7（実機で Lua と同等以上）より後の変更で遅くなっていないかを、PC の命令数（`valgrind --tool=callgrind`、x86-64、gcc -O2、computed goto）で調べました。
`bench/workloads/` の `loop`（n = 200,000）と `structs`（n = 2,000）を、同じモジュールで比べています。

| 処理 | P21 の前（`0fd1d32` の 1 つ前） | 今（`aa5e7f0`） | 差 |
| --- | ---: | ---: | ---: |
| loop | 37,239,108 | 37,539,176 | +0.8% |
| structs | 61,914,309 | 62,179,209 | +0.4% |

P21（止める要求）の後ろ向きの分岐の検査を含めて、差は 1% 未満です。内側のループのバイトコードは、比較＋分岐・`INCL`・`LDF32`・`ADDI8` などのスーパー命令が効いていて、
仕様を変えずに命令数を大きく減らせる所は見つかりませんでした。命令を足す案（`x += 式` を 1 命令にするなど）は、仕様の変更と実機での計測が要るので、今回は入れていません。
実機（RP2350）での時間は P7 の後に測り直していません。

### 実機での確認：Ctrl-C と pps multi（2026-12-22）

同じ Pico 2 W で確かめました。CI の `pps-rp2350-usbnsh-hal.uf2` を `reboot` ではなく BOOTSEL で書き込み、PC から `pps upload … --save` で
`/tmp` に置いたスクリプトを、シリアル（115200 bps、`/dev/ttyACM0`）の NSH から動かしました。

- **5e402a7 より前の UF2（run 51066271136）**：`pps selftest` は 51 件 PASS・0 failed・1 SKIP。`pps multi /tmp/spin.ppb /tmp/a.ppb /tmp/b.ppb` は
  `spinning` と `a 0 end`〜`a 4 end`・`b 0 end`〜`b 4 end` が行の途中で混ざらずに出た（最後に `b read -1`。2 番目の本は入力を読めない）。
  ただし **Ctrl-C（0x03）が効かず**、`pps` 単独でも、NSH の `sleep 30` でも止まらなかった。`kill -2 PID` では `trap: STOPPED at pc=11` で止まり、
  Ctrl-D（0x04）でも止まって `echo $?` が 130 だった。原因は NuttX の `TTY_SIGINT_CHAR` の既定：`SERIAL_CONSOLE` が無いと 0x04 になり、
  usbnsh（CDC/ACM のコンソール）では Ctrl-C が割り込み文字でなかった。
- **直した 5e402a7（`build.sh` が `TTY_SIGINT_CHAR` を 0x03 にする。run 51083015926）**：`pps selftest` は同じく 51 件 PASS。`pps multi` の出力も同じで、
  実行中に Ctrl-C を押すと `/tmp/spin.ppb: trap: STOPPED at pc=11` が出て `nsh>` に戻り、`echo $?` は 130。もう一度 `multi` を動かして止めても同じで、
  `ps` に `pps` のタスクは残らない。
- 書き込み直後の `pps upload` が `pps recv: error: bad header` になったことがあった（再起動の直後。数十秒待って送り直すと通る）。
- まだ確かめていないこと：PC の `pps upload` からの Ctrl-C（`pps upload tests/tools/spin.pico`）、トラップする本・`std/event.pico` を使う本を含む `pps multi`。

## 署名の検証（vm/port/sign、P29、2026-12-21）

VM 本体（`vm/src`）は変えていないので、VM の Flash・RAM・速さは 変わりません。部品 `vm/port/sign`（SHA-512 と Ed25519 の検証、入れ物の読み取り）は、
x86-64 の `gcc -Os` で text 6,357 B（`pps_sign.c`。SHA-512 の定数表 640 B と曲線の定数を含む）と 319 B（`pps_signed.c`）、bss なしです。
スタックは `-fstack-usage` で `pps_sign_verify` が 2,512 B（その下に `point_add` の 1,280 B が重なるので、合計は 4KB 弱）です。NuttX の `PPS_SIGN` は `STACKSIZE` を 8192 にします。
検証 1 回は x86-64（`-Os`）で約 2.0 ms でした。Cortex-M33 での時間と Flash は測っていません（この環境に `arm-none-eabi-gcc` がありません。
ポインタが 4 B になるので text は小さくなる見込みですが、64 ビットの掛け算が多いので、時間は数十〜百数十 ms の見込みです。CI の `PPS_SIGN=1` のビルドで text の増え方を確かめられます）。
