# VM の移植ガイド

pico-pico-script の VM を、新しいマイコンや RTOS のファームウェアに組み込む手順です。
API の定義は [`DESIGN.md`](DESIGN.md) §6、バイトコードは [`spec/bytecode.md`](../spec/bytecode.md) が正です。

最小のポートの例が [`vm/port/template/`](../vm/port/template/) にあります（約 150 行。ctest の `port.template` がビルドして動かします）。
実機向けの完全な例は NuttX のポート [`vm/port/nuttx/`](../vm/port/nuttx/) です。

## 1. ポートが用意するもの

| もの | 内容 |
| --- | --- |
| VM のソース | `vm/src/*.c` と `vm/include/`（C99、OS に依存しない） |
| バッファ | 値スタック・呼び出しスタック・RAM 領域・ネイティブのスロット・検証の作業領域（§3） |
| ネイティブ関数 | 少なくとも標準の 4 つ（`write_str`・`millis`・`delay_ms`・`micros`）。入力のあるポートは任意で `read_byte`（`std/io.pico`）。f32 のポートは任意で `write_f32` と数学のネイティブ（`std/math_libm.pico`）。ボードの機能（GPIO など）も（§4） |
| モジュールの置き場所 | Flash 上の `.ppb`（コピーせずにそのまま実行できる）か、RAM に読み込んだもの |
| 呼び出しとエラーの表示 | `pps_load`・`pps_call` を呼び、トラップを表示する（§5・§6） |

## 2. ビルド

```sh
# 例：arm-none-eabi-gcc
arm-none-eabi-gcc -std=c99 -Os -Ivm/include -DPPS_ENABLE_F32 -c vm/src/interp.c vm/src/loader.c vm/src/verify.c vm/src/mem.c
```

- VM が使う標準ヘッダは `<stdint.h>` `<stddef.h>` `<string.h>` だけで、`malloc`・`printf`・libm は使いません。静的変数もありません
  （`data`・`bss` は 0）ので、`pps_vm` を複数作って別々のモジュールを動かせます。
- 大きさは Cortex-M33・`-Os`・f32 なしで約 4.7KB、RAM は `pps_vm` の 108 B とバッファだけです（[`bench/README.md`](../bench/README.md)）。

| マクロ | 既定 | 意味 |
| --- | --- | --- |
| `PPS_ENABLE_F32` | なし | `f32` の命令を入れる。ないとき、f32 を使うモジュールはロードで `PPS_E_BADMOD` |
| `PPS_USE_COMPUTED_GOTO` | なし | GCC・Clang の computed goto で振り分ける（速いが約 2KB 増える） |
| `PPS_TRUSTED_BYTECODE` | なし | ロード時の検証を省く（約 1.1KB 減る）。**自分でコンパイルしたモジュールだけ**を動かす場合に限る（§7） |

`interp.c` だけを `-O2` にすると、振り分けが各命令の末尾に複製されて速くなります（M33 で約 +170 B。NuttX ポートの `CONFIG_PPS_INTERP_O2`）。

## 3. バッファの大きさ

`pps_config` で渡すバッファは、すべてホストが静的に確保します。VM は中にポインタを持つだけです。

| フィールド | 1 つの大きさ | 決め方 |
| --- | --- | --- |
| `stack` / `stack_cells` | 4 B | 呼び出しの連なりで、各関数の「ローカルの数＋作業の深さ（max_stack）」の和。足りなければ `PPS_E_STACK` |
| `frames` / `max_frames` | 8 B（`PPS_FRAME_SIZE`） | 呼び出しの深さ（ホストから呼んだ関数を 1 と数える）。足りなければ `PPS_E_STACK` |
| `ram` / `ram_size` | 1 B | モジュールのグローバル変数の大きさ（`globals_size`）＋ローカルの配列・構造体（フレーム領域、末尾から使う）。グローバルより小さければロードで `PPS_E_BADMOD`、フレーム領域が足りなければ呼び出しで `PPS_E_STACK`。64KB を超えてよい。**4 バイト境界**に置き、大きさも 4 の倍数にする（ローカルの配列の要素が整列する） |
| `native_slots` / `max_slots` | 4 B | モジュールが使うネイティブ関数の数以上（最大 256）。足りなければロードで `PPS_E_BADMOD` |
| `verify_buf` / `verify_buf_size` | 1 B | いちばん長い関数のコードのバイト数以上（ロード時だけ使う。`PPS_TRUSTED_BYTECODE` なら NULL でよい） |

- 目安：小さなスクリプトなら `stack` 256 セル（1KB）、`frames` 32、`ram` 数 KB、`native_slots` 16、`verify_buf` 2KB で足ります
  （NuttX ポートの既定値。`vm/port/nuttx/Kconfig`）。
- 必要な大きさは `ppsdis prog.ppb` で分かります：ヘッダの `globals=`、関数ごとの `locals=`・`max_stack=`、関数のコードの長さ。
- モジュールのバイト列も 4 バイト境界に置きます（spec/bytecode.md §6。ROM の表のスライスを Rust のバインドに渡すときの整列もこれに頼る）。
  VM が使っている間は、モジュールのメモリを書き換えたり解放したりしないでください。

## 4. ネイティブ関数

スクリプトの `extern fn` は、ホストの登録表（`pps_native_def` の配列）の関数を名前（FNV-1a のハッシュ）で引いて呼びます。
登録表は手で書かず、言語ごとの道具で作ります（[`bind/README.md`](../bind/README.md)）：

- **C**：宣言のファイルから `ppsbind` がサンクと表を生成します。テンプレートでは次のファイルです：

  ```
  // vm/port/template/natives.pico
  // ppsbind-include: "port.h"
  extern fn write_str(s: str)          // ppsbind: port_write_str
  extern fn millis() -> u32            // ppsbind: port_millis
  extern fn delay_ms(ms: u32)          // ppsbind: port_delay_ms
  extern fn micros() -> u32            // ppsbind: port_micros
  extern fn read_byte() -> i32         // ppsbind: port_read_byte
  ```

  ```sh
  cargo run -q -p ppsc --bin ppsbind -- vm/port/template/natives.pico -o natives_bind.c --header natives_bind.h --table port_natives
  ```

  `port.h` に `void port_write_str(const char *s, uint32_t len);` などを宣言し、実装を書きます。生成した `port_natives[]` は Flash 上の定数で、
  name_hash の順に並んでいます（`cfg.natives_sorted = 1`）。
- **C++**：`vm/include/pps_bind.hpp` の `PPS_BIND(関数)` で、ヘッダだけで表を作れます。
- **Rust**：クレート `pps-native`（`bind/rust/`）の `natives!` マクロで作れます。

決まりごと：

- 標準の 4 つ（`std/std.pico` の宣言）はどのポートでも用意します。`write_str(s, len)` は `len` バイトをそのまま
  書き出します（**改行を足さない**、NUL 終端はない）。出力先（UART・USB・ログ）はポートが決めます。
  `print`・`println` は `std/std.pico` の `write_i32`・`write_u32`（スクリプトで書いた関数）とこれを呼ぶので、
  ポートが数値の書式を用意する必要はありません。
  `millis()` は起動からのミリ秒、`micros()` は起動からのマイクロ秒で、どちらも u32 でラップしてかまいません
  （同じ時計から作り、`micros` が `millis` の 1000 倍で進むようにします）。`delay_ms(ms)` は少なくとも `ms` ミリ秒待ちます。
  RTOS があればそのスリープ（NuttX は `nanosleep`、FreeRTOS は `vTaskDelay`）にして、ほかのタスクを動かします。
  なければ時計を回して待ってかまいません（テンプレートの `port_delay_ms`）。
- 入力のあるポートは、任意で `read_byte() -> i32`（宣言は `std/io.pico`）を用意します。届いた入力の 1 バイト（0〜255）を返し、
  なければ**待たずに** -1 を返します（UART の受信バッファ、USB CDC、標準入力など。入力元はポートが決める）。`read_line` などは
  `std/io.pico` に pico で書いてあり、`read_byte` と `delay_ms` を使います。posix の `pps_run` と NuttX は標準入力を `poll` で
  待たずに読みます。用意しないポートでは、`std/io.pico` を使うスクリプトがロード時に `PPS_E_BADMOD` になります。
- f32 のポートは、任意で `write_f32(v: f32)`（宣言は `std/std_f32.pico`、書式はポートが決める。posix は `%g`）を用意します。
- f32 のポートは、任意で数学のネイティブ（宣言は `std/math_libm.pico` の 27 個。`sqrt`・`sin`・`pow` など）を用意できます。
  用意するなら 27 個すべてです（一部だけにしない）。グルーは `ppsbind` が作ったもの `vm/port/math/pps_math_libm.c`（表は
  `pps_math_libm_natives`、C の `sqrtf` などを呼ぶ）をそのまま使えます。ほかのネイティブと 1 つの表にするなら、
  `ppsbind natives.pico std/math_libm.pico -o …` でまとめて作ります（NuttX の `pps_natives_math.c`）。
  libm を足した分だけ Flash が増えます（Cortex-M33 の newlib で全部なら約 14 KB。`bench/README.md`）。用意しないポートでは、
  スクリプトは代わりに pico で書いた `std/math_f32.pico` を使います（名前と型は同じ）。`native_slots` は使う関数の数だけ要ります。
- ボードの入出力は、周辺機器ごとの共通の宣言ファイル（`std/gpio.pico`・`i2c`・`spi`・`uart`・`adc`・`pwm`）を任意で用意します。
  用意するファイルは、中の関数をすべて用意します（一部だけにしない）。C の関数の形は `vm/port/hal/pps_hal.h`（`pps_hal_gpio_write` など）で、
  グルーは `ppsbind` が作ったもの `vm/port/hal/pps_hal_bind.c`（表は `pps_hal_natives`）をそのまま使えます。ほかのネイティブと 1 つの表に
  するなら `ppsbind natives.pico std/gpio.pico … -o …` でまとめて作ります（NuttX の `pps_natives_hal.c`）。失敗はトラップにせず負の値で
  返し（`PPS_HAL_E_*`）、番号はボードの番号のままにして、対応をポートの README に書きます。実装の例は NuttX の `pps_hal_nuttx.c`
  （`/dev` のドライバ）と posix の `hal_fake.c`（試験用の偽の機器）です。
- 共通の宣言にないボードの機能は、ポートごとの宣言ファイル（例：`board.pico`）にまとめ、スクリプトと一緒にコンパイラに渡します。
- ネイティブ関数が `PPS_OK` 以外を返すと、スクリプトはそこでトラップします（エラーを伝える手段）。
- ネイティブ関数の中から `pps_call` を呼んではいけません（再入は `PPS_E_BADMOD`）。
- スクリプトの宣言とホストの関数の型が違うと、ロード時に sig の照合で `PPS_E_BADMOD` になります。

## 5. 初期化・ロード・呼び出し

```c
pps_config cfg;
memset(&cfg, 0, sizeof(cfg));
cfg.stack = g_stack;          cfg.stack_cells = STACK_CELLS;
cfg.frames = g_frames;        cfg.max_frames = MAX_FRAMES;
cfg.ram = (uint8_t *)g_ram;   cfg.ram_size = RAM_SIZE;
cfg.natives = port_natives;   cfg.n_natives = port_natives_count;
cfg.natives_sorted = 1;
cfg.native_slots = g_slots;   cfg.max_slots = MAX_SLOTS;
cfg.verify_buf = g_verify;    cfg.verify_buf_size = VERIFY_BUF;

pps_vm_init(&g_vm, &cfg);                    /* 起動時に 1 回 */
st = pps_load(&g_vm, module, module_size);   /* 検証 → ネイティブの解決 → RAM を 0 に → __init */
int32_t on_tick = pps_find_export(&g_vm, "on_tick");

for (;;) {                                   /* 例：周期的に呼ぶ */
    st = pps_call(&g_vm, (uint16_t)on_tick, NULL, 0, NULL, 0);
    if (st != PPS_OK) { /* §6 */ }
    wait_for_tick();
}
```

- `pps_call(vm, func, args, n_args, ret, n_ret)` の引数・戻り値は 32bit のセルです（`ret` には先頭から `n_ret` 個までを書く）。符号付きの値は `pps_bind.h` の
  `pps_ret_i32()`（int32_t → セル）・`pps_arg_i32()`（セル → int32_t）で変換します。`n_args` が関数と合わなければ `PPS_E_BADMOD` です。
- 1 回の `pps_call` は最後まで走ります（途中で止めて再開する仕組みはない）。長い処理はスクリプト側で分けて、何回かに分けて呼びます。
- 割り込みの中から `pps_call` を呼ばないでください。割り込みではフラグを立て、メインループやタスクから呼びます。
- 別のモジュールに入れ替えるときは `pps_load` をもう一度呼びます（RAM 領域は 0 に戻り、`__init` が走る）。

### `export var`：ホストからスクリプトの変数を読み書きする

```c
uint32_t size;                                            /* P13 で u16 から u32 に（64KB を超える export var） */
int32_t off = pps_find_global(&g_vm, "speed", &size);    /* export var speed: i32 */
uint8_t *p = (off >= 0) ? pps_global_ptr(&g_vm, off, 4) : NULL;
if (p != NULL) {
    p[0] = 100; p[1] = 0; p[2] = 0; p[3] = 0;              /* リトルエンディアン。整列していないので 1 バイトずつか memcpy */
}
```

- `pps_call` の実行中は、ネイティブ関数の中からだけ触ってよいものとします。
- `bool` には 0 か 1 だけを書いてください。

## 複数のスクリプトを同時に動かす

`vm/src` には書き換える静的変数がないので、`pps_vm` と `pps_config` のバッファを本ごとに分ければ、複数の VM を別々のスレッドで
動かせます（1 つの `pps_vm` を 2 つのスレッドから同時に呼んではいけません。`pps_request_stop` だけは外から呼べます）。
ホストの側で共有するもの（出力・入出力の機器・イベントのキュー）はポートが守ります。実装の例は NuttX の `pps multi`
（`vm/port/nuttx/pps_main.c`、DESIGN.md §10.15）で、検証用のバッファはロードを順に行って 1 つを共用しています。

## 6. トラップの扱い

`pps_load`・`pps_call` が `PPS_OK` 以外を返したら、スクリプトはそこで止まっています。VM とホストのメモリは壊れていないので、
もう一度 `pps_call` を呼んでかまいません（グローバル変数はトラップした時点の値のまま）。

| 状態 | 意味 |
| --- | --- |
| `PPS_E_BADMOD` | モジュールの検証に失敗した・ネイティブ関数がない／型が違う・バッファが足りない・`pps_call` の使い方の誤り |
| `PPS_E_BOUNDS` `PPS_E_DIV0` `PPS_E_MEM` `PPS_E_STACK` `PPS_E_OOM` | 実行中のトラップ（[言語ガイド](language.md) §14） |
| `PPS_E_TRAP` | スクリプトの `trap(n)`・`assert`、またはネイティブ関数が返したエラー。`pps_trap_arg()` で n |
| `PPS_E_STOPPED` | ホストが `pps_request_stop()` で止めた（下の「走り続けるスクリプトを止める」） |

### 走り続けるスクリプトを止める

`loop` から出ないスクリプトを止めたいときは、`pps_request_stop(&vm)` を呼びます。割り込みハンドラ・シグナルハンドラ・ほかのタスクから呼んでかまいません
（1 バイトの `volatile` の印を書くだけで、ロックはありません）。VM は、後ろへ飛ぶ分岐と `CALL`・`CALLI` に着いたときに印を見て、
`PPS_E_STOPPED` で `pps_call` から戻ります。止まった位置と呼び出し元は、ほかのトラップと同じ `pps_trap_pc()`・`pps_trap_caller_pc()` で取れ、
グローバル変数は残り、続けて `pps_call` を呼べます。`pps_call` の外で出した要求は残り、次の呼び出しで止まります。`pps_load`・`pps_vm_init` で消えます。

- ネイティブ関数の中では止まりません。待つネイティブ関数（`delay_ms`、入力の待ち）は `pps_stop_requested(vm)` を見て、早めに戻してください
  （NuttX と posix の `delay_ms` はそうしています。`nanosleep` はシグナルで起きて戻ります）。
- ボタンの割り込みから止めるときは、割り込みの中で `pps_request_stop(&g_vm)` だけを呼びます（`pps_call` の途中で `pps_vm` を書き換える関数は呼ばない）。
- NuttX の `pps` はコンソールの Ctrl-C（`CONFIG_TTY_SIGINT`）を `pps_request_stop` につないでいます（`vm/port/nuttx/pps_main.c`）。

表示の例（テンプレートの `report()`）：

```c
printf("trap: %s at pc=%" PRIu32 "\n", status_name(st), pps_trap_pc(&g_vm));
for (uint16_t lv = 1; lv < pps_trap_depth(&g_vm); lv++) {
    printf("  called from pc=%" PRIu32 "\n", pps_trap_caller_pc(&g_vm, lv));
}
```

pc は PC 側で `ppsc -g` のデバッグ情報を使ってソースの位置にできます：`ppsdis prog.ppb --pc 16 --pc 39`（[`spec/debug.md`](../spec/debug.md)）。

### 割り込み・イベントからスクリプトの関数を呼ぶ

ボタンの割り込みやタイマーでスクリプトの関数を呼ぶ `std/event.pico`（言語ガイド §12）は、ポート共通の部品 `vm/port/event/`
（`pps_event.h`・`pps_event.c`。VM 本体は変えません）と、ポートが渡す小さな表 `pps_event_port` でできています。

```c
static const pps_event_port port = { now_ms, sleep_ms, lock, unlock, gpio_watch, gpio_unwatch };
```

- `now_ms`（単調な時計）と `sleep_ms`（最大 ms 待つ。割り込みで早く戻ってよい）は必須です。`lock`・`unlock` は、割り込みから
  `pps_event_gpio_edge` を呼ぶときに、キューを触る間だけ割り込み（シグナル）を止めます（割り込みを使わないポートは NULL）。
  `gpio_watch(pin, edge)`・`gpio_unwatch(pin)` は、そのピンの割り込みを有効・無効にします（NULL なら `on_gpio` は -1 を返す）。
- ネイティブの表に `std/event.pico` を足します（`ppsbind std/std.pico std/event.pico ... --table ...`。グルーは `pps_event_*` を呼ぶので
  `-I vm/port/event` と `pps_event.c` を入れる）。`pps_load` の前後で `pps_event_init(&port)` を 1 回呼びます。
- 割り込みの中で呼んでよいのは `pps_event_gpio_edge(pin, level, micros)` だけです（`pps_call` は呼ばない）。
- `main` を `pps_call` した後で `pps_event_active() != 0` なら `pps_event_loop(&vm, &in_handler)` を呼びます。登録がなくなる（`PPS_OK`）、
  `pps_request_stop`（`PPS_E_STOPPED`、`in_handler` は 0）、ハンドラのトラップ（そのコード、`in_handler` は 1 で `pps_trap_pc` が使える）で戻ります。
  自分で待ちを作る環境（ブラウザなど）は `pps_event_step` を `sleep_ms` の代わりに呼びます（`web/vm/host.c`）。
- 実装の例：posix は `vm/port/posix/events.c`（スレッドなし）、NuttX は `vm/port/nuttx/pps_events_nuttx.c`（`GPIOC_REGISTER` のシグナル）。

### タスクを回す（`task`・`yield`）

スクリプトの `export task`（言語ガイド §14）は、ホストが `pps_task_run` で少しずつ動かします。1 つのタスクにつき `pps_task` と、ローカル用のバッファ（タスクの `n_locals` セル以上）を静的に置き、次のラウンドロビンで回します。

```c
static uint32_t cells[2][16];
static pps_task tasks[2];
int32_t f[2] = { pps_find_export(&vm, "blink"), pps_find_export(&vm, "other") };
for (int i = 0; i < 2; i++) pps_task_init(&vm, &tasks[i], (uint16_t)f[i], cells[i], 16);   /* task でない・バッファ不足は PPS_E_BADMOD */
for (;;) {
    int live = 0;
    for (int i = 0; i < 2; i++) {
        if (tasks[i].state == PPS_TASK_DONE) continue;
        if (pps_task_run(&vm, &tasks[i]) != PPS_OK) { /* トラップ（pps_trap_pc が使える）。そのタスクは DONE */ continue; }
        live++;
    }
    if (!live) break;
    sleep_ms(1);   /* 好きな待ち方でよい */
}
```

- `pps_task_run` は次の `yield` か task の終わりまで進めて戻ります。`pps_call` や `CALLI` で task を動かすことはできません（`PPS_E_BADMOD`・`PPS_E_BOUNDS`）。
- 中断のたびに、ローカルを `pps_task` のバッファへ退避し、再開で積み直します（`n_locals` セルぶんのコピー）。値スタックは全部のタスクで共有です。
- 実装の例：`vm/port/posix/pps_run.c` の `run_tasks`（`--task NAME`・`--rounds N`）。

### 署名つきのモジュール

外から受け取るモジュールを「鍵を持つ人が作ったものだけ」に絞るときは、部品 `vm/port/sign/`（`pps_sign.c`・`pps_signed.c`。VM 本体は変えません）を入れます。
`pps keygen NAME` で鍵（`NAME.sec` は PC にだけ置く、`NAME.pub` は機器に入れる）、`pps sign prog.ppb --key NAME.sec` で署名つきの入れ物 `prog.ppbs` を作ります。

```c
#include "pps_sign.h"
#include "pps_signed.h"
uint8_t pub[32];                       /* NAME.pub の 16 進を pps_sign_parse_hex で読む（Flash の定数でよい） */
const uint8_t *body; size_t n;
int sg = pps_signed_open(data, size, pub, &body, &n);
if (sg == PPS_SIGNED_OK)         pps_load(&vm, body, (uint32_t)n);   /* body は data の中。4 バイト境界でなければ動かす */
else if (sg == PPS_SIGNED_NOT_SIGNED) /* 署名のない .ppb。受けるかどうかはポートの方針 */ ;
else                                  /* PPS_SIGNED_BAD_FORMAT・PPS_SIGNED_BAD_SIG：拒否 */ ;
```

- 検証のあいだスタックを約 2.5KB 使い、Cortex-M33 で 100 ミリ秒の桁かかる見込みです（PC では 2 ms。ロードのときに 1 回だけ）。Flash は数 KB（`bench/README.md`）。
- 署名のない `.ppb` も受けるポートでは、署名は何も守りません（署名のない物を送れる相手がいるので）。身元を確かめたいなら、署名のないものを拒否してください（NuttX は `PPS_SIGN_REQUIRED`）。
- モジュールの新旧（古い署名つきモジュールを送り直されること）と、鍵の失効は扱いません。必要なら、スクリプトの中にバージョンを持たせて確かめてください。
- 例：posix は `pps_run --pubkey`、NuttX は `pps_main.c` の `check_signature`（Kconfig `PPS_SIGN`）。

## 7. 安全性

- 検証（`PPS_TRUSTED_BYTECODE` なし）を通ったモジュールは、どう動いてもホストのメモリを壊しません。
  読み書きはすべて範囲を検査し、スタックの深さはロード時に確かめます。検証器とローダは libFuzzer で確かめています（`tests/fuzz/`）。
- 外から受け取るモジュール（無線での更新など）は、検証を入れたまま動かしてください。「誰が作ったか」を確かめるには、署名つきの入れ物を使います（上の「署名つきのモジュール」）。
- `PPS_TRUSTED_BYTECODE` は検証を省くので、壊れたモジュールでホストのメモリを壊すことがあります。
  なお、関数の値の呼び出し（`CALLI`）の検査は、ホストが `export var` に任意の値を書けるため TRUSTED でも行います。
- 1 回の呼び出しで命令を何個まで実行するかの上限はありません。無限ループするスクリプトから戻すには、
  ウォッチドッグか別のタスクからのリセットが要ります。

## 8. 移植を確かめる

1. PC で、テンプレートの動きを確かめます：`ctest --test-dir build -R port.template`。
2. ボードで、標準のネイティブ関数を使うスクリプトを動かします：

   ```sh
   cargo run -q -p ppsc -- tests/e2e/std.pico std/std.pico -o std.ppb   # -5、4000000000、hello、1 と出れば正しい
   ```

3. e2e テスト一式をファームウェアに埋め込んで、ボードの上で合否を出せます。
   `ppsctest embed -o pps_tests.c tests/e2e/*.pico` がモジュールと期待出力を C の配列にします（NuttX ポートの `pps selftest`。
   使い方は `vm/port/nuttx/pps_main.c` の `selftest`）。e2e テストはテスト用のネイティブ関数 `test_add` も使います。
4. 大きさと速さを測ります：`sh bench/measure_vm.sh`（Flash・RAM）、Lua 5.4 との比較は `bench/README.md`。
