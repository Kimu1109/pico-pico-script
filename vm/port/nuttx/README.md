# NuttX ポート（RP2350 / Pico 2 W）

VM を NuttX のアプリ（NSH のコマンド `pps`）としてビルドします（docs/DESIGN.md §8 P4）。
e2e テスト（`tests/e2e/`）のうちテスト用のバインドを使わない 12 件を、モジュールと期待出力ごと埋め込んであり、
実機で `pps selftest` と打つだけで合否が分かります。大きさの記録は `bench/README.md` にあります。

```
nsh> pps                      # = pps selftest：埋め込んだ e2e テストを走らせる
nsh> pps selftest NAME        # 1件だけ
nsh> pps info                 # VM の構成と RAM の使用量
nsh> pps /data/prog.ppb main  # ファイルのモジュールを読んで export fn main を呼ぶ
```

ネイティブ関数は posix の `pps_run` と同じ `print_i32`・`print_u32`・`print_str`・`assert`・`test_add` です。
表は `natives.pico` から ppsbind で生成しています（`pps_natives.c`・`pps_natives.h`）。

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

`pps selftest` の時間は、`CONFIG_ARCH_PERF_EVENTS` があればハードウェアのカウンタ（Cortex-M では DWT のサイクルカウンタ）で、
なければ `clock_gettime` で測ります。`clock_gettime` はシステムティック（既定 10 ms）単位なので、実機では
`CONFIG_ARCH_PERF_EVENTS` を有効にしてください（`build.sh rp2350` は有効にします）。

設定（`CONFIG_PPS_*`）：f32 命令、TRUSTED、computed goto、値スタック・呼び出しスタック・RAM 領域・スロット・
検証用バッファの大きさ、ファイルから読むモジュールの最大の大きさ、タスクのスタック。

## 実機で動かす

1. BOOTSEL ボタンを押しながら USB につなぐと、`RP2350` という USB ドライブが出ます。
2. `nuttx.uf2` をそのドライブにコピーします（書き込むと自動で再起動します）。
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
```
