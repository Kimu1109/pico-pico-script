# bind — ネイティブ関数のバインド

C・C++・Rust の関数を、pico-pico-script の `extern fn` から呼べるようにする仕組みです（設計は docs/DESIGN.md §6.1）。
VM の呼び出し規約（`pps_native_fn`）はそのままで、その形のラッパー（サンク）と登録表を言語ごとにコンパイル時に作ります。

- 表は Flash 上の定数です。`name` は NULL で、名前のハッシュ（FNV-1a）と型シグネチャ `sig` は計算済みの定数です。
- 表は name_hash の昇順に並んでいるので、`cfg.natives_sorted = 1` にすると `pps_vm_init` が並びを確かめ、ロード時の探索が二分探索になります。
- スクリプト側の宣言と型が食い違うと（`extern fn f(x: u8)` と `f(int32_t)` など）、`sig` の照合でロード時に `PPS_E_BADMOD` になります。
- RAM の費用は、モジュールが使うネイティブ1つにつき 4B（`native_slots`）だけです。

| 言語 | 使うもの | 場所 |
| --- | --- | --- |
| C | 生成器 `ppsbind`（PC 側）＋ヘッダ `pps_bind.h` | `compiler/src/bind.rs`、`vm/include/pps_bind.h` |
| C++ | ヘッダ `pps_bind.hpp`（C++17、ヘッダのみ） | `vm/include/pps_bind.hpp` |
| Rust | クレート `pps-native`（`no_std`） | `bind/rust/` |

型の対応：

| スクリプト | C / C++ | Rust |
| --- | --- | --- |
| `bool` | `bool` | `bool` |
| `i8` `u8` `i16` `u16` `i32` `u32` | `int8_t` … `uint32_t`（C++ は `int` `short` なども幅と符号で決まる） | `i8` … `u32` |
| `f32` | `float` | `f32` |
| `str`（引数のみ） | C：`const char *s, uint32_t len` の 2 引数／C++：`std::string_view`（`<string_view>` がなければ `pps::str`）。**NUL 終端はない** | `&[u8]`、または `PpsStr`（`as_bytes()` / `to_str()`） |
| `&[T]`（引数のみ） | C：`const uint8_t *p, uint32_t n` の 2 引数／C++：`pps::slice<T>` | `&[T]` |
| `&mut [T]`（引数のみ） | C：`uint8_t *p, uint32_t n` の 2 引数／C++：`pps::slice_mut<T>` | `&mut [T]` |
| 戻り値なし | `void`、または `pps_status`（`PPS_OK` 以外でスクリプトを止める） | `()`、または `Result<(), Status>` |

`str` やスライスの ref が不正なら、サンクは関数を呼ばずに `PPS_E_MEM` を返します。

`str` は `&[u8]` と同じ型で（DESIGN.md §4.8）、ref と長さの 2 セルで届き、sig の型コードも同じ 0x43 です。
宣言で `str` と書いた引数だけを、C では `const char *` と長さ、C++ では文字列の型として渡します（`&[u8]` と書けば
今までどおり `const uint8_t *` と要素数、`pps::slice<uint8_t>`）。中身は ROM・RAM の文字列そのもので、末尾に NUL は
ありません。C の文字列関数に渡すときは長さを使ってください（`printf("%.*s", (int)len, s)` など）。

### スライス（DESIGN.md §4.7）

スライスの要素 `T` は `bool`・整数・`f32`・`enum`（中身の型）です。VM からは ref と要素数の 2 セルで届き、
ネイティブ関数の引数の上限 8 はこのセルで数えます。中身は VM の RAM（または ROM）そのもので、コピーしません。

- **C**：`p` は先頭のバイト、`n` は要素数です。RAM の中身はリトルエンディアンで整列していないので、`u8` 以外の要素は
  `pps_get_i16(p, i)`・`pps_set_i32(p, i, v)` などで読み書きします（`pps_bind.h`。どのホストでも同じ結果）。
- **C++**：`s.size()`、`s[i]`（値で返す）、範囲 for、`slice_mut` の `s.set(i, v)`。`uint8_t` の要素なら `s.data()` を
  そのまま配列として使えます。
- **Rust**：本物の `&[T]`・`&mut [T]` を作ります。そのため、2・4 バイトの要素はリトルエンディアンのターゲットだけで使え、
  要素が整列していなければサンクは `Status::Mem` を返します。コンパイラは要素をその型の境界に置くので、**VM の RAM
  （`cfg.ram`）とモジュールを 4 バイト境界に置けば**整列します。`bool` の要素は中身が 0・1 であることを確かめます。

```
extern fn i2c_write(addr: u8, data: &[u8]) -> bool    // C：bool i2c_write(uint8_t addr, const uint8_t *data, uint32_t n)
extern fn adc_read(buf: &mut [u16])                    // C++：void adc_read(pps::slice_mut<uint16_t> buf)
                                                       // Rust：fn adc_read(buf: &mut [u16])
```

## C：ppsbind

スクリプト用の宣言ファイルをそのまま入力にします。同じファイルをスクリプトのコンパイルにも使えます
（`ppsc main.pico gpio.pico -o prog.ppb`）。

```
// gpio.pico
// ppsbind-include: "hal_gpio.h"
extern fn gpio_write(pin: u8, on: bool)   // ppsbind: hal_gpio_set
extern fn millis() -> u32
extern fn led_check(n: u8)                // ppsbind: -> pps_status
```

```sh
cargo run -q -p ppsc --bin ppsbind -- gpio.pico -o gpio_bind.c --table gpio_natives --header gpio_bind.h
```

- `// ppsbind-include: "x.h"`（または `<x.h>`）：生成する C ファイルに `#include` を足します。
- 宣言の1行目の末尾の `// ppsbind: CNAME`：呼ぶ C の関数名（省略時はスクリプトと同じ名前）。
- `// ppsbind: -> pps_status`（`// ppsbind: CNAME -> pps_status` も可）：戻り値のない関数を、`pps_status` を返す C の関数に結びます。
- 出力：`static` なサンク `ppsb_TABLE_NAME` と、`const pps_native_def TABLE[]`・`const uint16_t TABLE_count`。
  `--header` を付けると、それを宣言するヘッダも出します。入力ファイルは複数指定できます。

```c
#include "gpio_bind.h"
cfg.natives = gpio_natives;
cfg.n_natives = gpio_natives_count;
cfg.natives_sorted = 1;
```

生成されるサンクの例（`hal_gpio_set` が `static inline` なら、ここに展開されます）：

```c
static pps_status ppsb_gpio_natives_gpio_write(pps_vm *vm, const uint32_t *args, uint32_t *ret)
{
    (void)vm;
    (void)ret;
    hal_gpio_set(pps_arg_u8(args[0]), pps_arg_bool(args[1]));
    return PPS_OK;
}
```

## C++：pps_bind.hpp

```cpp
#include "pps_bind.hpp"

static constexpr auto natives = pps::sorted({    // constexpr で name_hash の昇順に並べる
    PPS_BIND(gpio_write),                         // void gpio_write(uint8_t, bool)
    PPS_BIND(millis),                             // uint32_t millis()
    PPS_BIND_AS("led_set", Led::set),             // 静的メンバ関数
    PPS_BIND_AS("twice", +twice),                 // キャプチャなしラムダ（constexpr auto twice = [](int32_t x) { ... };）
});

cfg.natives = natives.data();
cfg.n_natives = natives.size();
cfg.natives_sorted = 1;
```

- 標準ライブラリのヘッダは、あれば `<string_view>` だけを使い（`__has_include` で調べる）、例外・RTTI も使いません
  （`-fno-exceptions -fno-rtti`、フリースタンディングで使える）。`<string_view>` がない環境では、`str` の引数に `pps::str`
  （`data()`・`size()`・範囲 for）を使います。
- 名前のハッシュが重なると、`pps::sorted` がコンパイルエラーになります。
- 対応しない型（64 ビット整数、`double`、plain `char`、ポインタなど）はコンパイルエラーです。
  plain `char` は符号が処理系で違うので、`int8_t` / `uint8_t` を使ってください。

## Rust：pps-native

```rust
pps_native::natives! {
    #[no_mangle]                                  // C から名前で参照するとき
    pub static GPIO_NATIVES = [
        gpio_write(pin: u8, on: bool)  => hal::gpio_write,
        millis() -> u32                => hal::millis,
        led_check(n: u8) -> Result<(), Status> => hal::led_check,
    ];
}
// 個数は GPIO_NATIVES.len()
```

左の名前がスクリプトの `extern fn` の名前、`=>` の右が呼ぶ Rust の関数です。宣言の型と関数の型が違えば
Rust のコンパイルエラーになります。名前のハッシュが重なると、`static` の初期化（const 評価）でコンパイルエラーになります。
str・スライスを使うときは VM（`ppsvm`）の `pps_mem_ro`・`pps_mem_rw` をリンクします。

## テスト

`tests/bind/` に、3つの言語で同じ動作の関数（全型の引数・戻り値、8 セルの引数、str、スライス、戻り値なし、`pps_status`）を
バインドしたものがあります（str は範囲で取り出した NUL 終端のない部分も渡す）。CMake（`PPS_BIND_TESTS`、既定 ON）はこれらを pps_run に入れ、`tests/e2e/bind_*.pico` が呼びます。

| テスト | 内容 |
| --- | --- |
| `e2e.bind_c` / `bind_cxx` / `bind_rs` | 全型の引数・戻り値、狭い整数型の戻り値の拡張 |
| `e2e.bind_f32` | 3つの言語の f32 |
| `e2e.bind_slice_*` | スライスの引数（RAM・ROM の表・名前のないリテラル、構造体の中の配列、`&mut` の書き込み、`bool`） |
| `e2e.bind_trap_*` | `pps_status` / `Result` のエラーでスクリプトが止まる |
| `e2e.bind_mismatch_*` | 宣言の型の取り違えがロード時に `BADMOD` になる |
| `vm.native_sig` | sig の照合（アセンブリで、一致・不一致・0） |
| `unit.api` | `natives_sorted` の並びの検査、二分探索、sig の照合、C の `pps_sig` が Rust と同じ値 |

## Flash 使用量

`sh bind/size/measure.sh` で測れます（clang、llvm-size、`rustup target add thumbv8m.main-none-eabi` が必要。CI の `bind-size` でも回します）。
同じ5関数（`gpio_write(u8, bool)`、`millis() -> u32`、`add(i32, i32) -> i32`、`slen(str) -> u32`、
`check(i32)` で `pps_status` を返すもの）を、呼ばれる関数を別の翻訳単位に置いてバインドし、サンクと登録表だけを測りました。

Cortex-M33、`-Os`（clang 18、rustc 1.97）：

| バインド | サンク（.text） | 表（.rodata） | 合計 | 1関数あたり |
| --- | ---: | ---: | ---: | ---: |
| C（ppsbind） | 104 B | 82 B | 186 B | 37.2 B |
| C++（pps_bind.hpp） | 124 B | 84 B | 208 B | 41.6 B |
| Rust（pps-native） | 116 B | 80 B | 196 B | 39.2 B |

表は1関数 16 B（C は個数の定数 2 B、C++ の測定用ファイルは表を指すポインタ 4 B を含む）で、サンクは1関数あたり
20〜26 B ほどです。呼ばれる関数が同じ翻訳単位にあって展開されれば、サンクの分は関数本体とほぼ同じになります。
