# bench — VM の大きさと速さの記録

P4（NuttX ポート、docs/DESIGN.md §8）で測った VM の Flash・RAM 使用量を、§1 の目標と比べて記録します。
P5（Lua 5.4 との比較）の結果もここに足します。

## §1 の目標との比較

| 項目 | 目標 | 結果 | |
| --- | --- | --- | --- |
| VM の Flash 使用量（検証器込み、f32 なし、Cortex-M33、`arm-none-eabi-gcc -Os`） | 16KB 以下 | **3,918 B**（libgcc・memcpy などをリンクしても 4,368 B） | 達成 |
| VM の固定 RAM（`pps_vm` 構造体） | 128B 以下＋ホストが渡すバッファ | **104 B**（＋ホストが渡すバッファ） | 達成 |
| 実行中の動的確保 | なし | VM のオブジェクトが外から使う関数は `memcpy`・`memmove`・`memset`（と、f32・除算のための libgcc の関数）だけ | 達成 |
| Cortex-M0+ でも動くこと | — | M0+ 向けにビルドできる（f32 なし 4,322 B）。実機では未確認 | ビルドのみ |
| 主なターゲット RP2350（Pico 2 W、NuttX） | — | Pico 2 W の実機で、埋め込んだ e2e テスト 12 件が `pps selftest` で通る（下の「実機での確認」） | 達成 |

## VM 単体の大きさ

`sh bench/measure_vm.sh` で測れます（arm-none-eabi-gcc と newlib のヘッダが必要）。VM の4つのソースをそれぞれ
`-Os -ffunction-sections` でコンパイルした `.text`（定数を含む）と、公開 API をすべて参照する小さなファイルと
リンクして使われない部分を捨てたもの（libgcc と newlib-nano の memcpy などを含む）です。`data`・`bss` はどの構成でも 0 です
（VM は静的変数を持ちません）。

arm-none-eabi-gcc 13.2.1（Ubuntu の gcc-arm-none-eabi）：

| 構成 | interp | loader | verify | mem | 合計 | リンク後 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| **M33、f32 なし（§1 の測定条件）** | 2,084 | 736 | 994 | 104 | **3,918** | 4,368 |
| M33、f32 なし、computed goto | 4,058 | 736 | 994 | 104 | 5,892 | 6,344 |
| M33、f32 あり、soft-float | 2,360 | 736 | 1,014 | 104 | 4,214 | 6,188 |
| M33、f32 あり、FPU（fpv5-sp-d16） | 2,380 | 736 | 1,014 | 104 | 4,234 | 4,684 |
| M33、f32 なし、TRUSTED（検証器なし） | 2,084 | 718 | 0 | 104 | 2,906 | 3,356 |
| M0+、f32 なし | 2,276 | 868 | 1,054 | 124 | 4,322 | 5,156 |
| M0+、f32 あり（soft-float） | 2,528 | 870 | 1,074 | 124 | 4,596 | 9,224 |

- computed goto はディスパッチを各命令の末尾に複製し、飛び先の表（256 × 4 B）を持つので約 2KB 増えます。速さとの兼ね合いは P5 で測ります。
- soft-float の構成は、リンク後に libgcc の浮動小数点の関数（`__aeabi_fadd` など）の分が増えます。RP2350（M33）は FPU があるので、FPU の構成なら増えません。

RAM：`pps_vm` 104 B、`pps_config` 52 B（`pps_vm_init` の間だけ使い、VM は中にコピーを持つ）。それ以外はホストが渡すバッファです。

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
