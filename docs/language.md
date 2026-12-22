# pico-pico-script 言語ガイド

マイコン向けの小さなスクリプト言語 pico-pico-script の書き方を、例で説明します。
厳密な定義は [`DESIGN.md`](DESIGN.md) §4 が正です。このガイドとの食い違いはガイドの誤りです。

- スクリプト（`.pico`）は PC でコンパイルし（`ppsc`）、できたモジュール（`.ppb`）をマイコンの VM で実行します。
- 静的型付けです。型の誤りはコンパイル時にすべて見つかり、VM は型を調べません。
- ヒープも GC もありません。データはグローバル変数・ローカル変数と ROM の表に置きます。
- 範囲外の添字・0 での割り算などは**トラップ**になり、スクリプトはその場で止まります。ホストのメモリは壊れません。

このガイドの ` ```pico ` の例は、どれも `std/std.pico` と一緒にコンパイルできます（`cargo test -p ppsc --test docs` が確かめます）。

## 1. はじめてのプログラム

```pico
// hello.pico
export fn main() {
    println("hello")
    var sum = 0
    for i in 1..=10 {
        sum += i
    }
    println(sum)        // 55
}
```

```sh
pps run hello.pico std/std.pico            # コンパイルして PC で実行（main を呼ぶ）
pps build hello.pico std/std.pico          # hello.ppb を作る（ppsc hello.pico std/std.pico -o hello.ppb と同じ）
```

`std/std.pico` を毎回書く代わりに、スクリプトの行頭に `// with: std/std.pico`（そのファイルからの相対パス）と書いておくと、
`pps` が一緒にコンパイルします（`ppsc` は読みません）。`pps` の使い方は [`README.md`](../README.md) にあります。

- `export fn` はホストから名前で呼べる関数です（`pps_run` は既定で `main` を呼びます）。
- `println` は組み込みの出力です（値を並べて書き、最後に改行。§10）。`std/std.pico` の関数を使うので、一緒に渡します。
  どのポートにもある標準のネイティブ関数（ホストの C などで書いた関数）は `write_str`・`millis`・`delay_ms`・`micros` の 4 つです（入力は §8 の `std/io.pico`）。
- 入力ファイルはいくつでも並べられ、1 つのモジュールになります（`import` 文はありません）。

## 2. 字句

- 文は改行で区切ります（`;` も使えます）。`(` `[` の中と、二項演算子・`,`・`=` で終わる行の後の改行は続きとみなします。
- コメントは `// 行末まで` と `/* ... */`（入れ子なし）。
- 整数は `123`、`0x7F`、`0b1010`、`1_000_000`。文字 `'a'`・`'\n'`・`'\x41'` は 0〜255 の整数です。
- 浮動小数は `1.0`、`2.5e-3`（整数部と小数部の両方が要ります）。
- 文字列は `"..."`、エスケープは `\n \t \r \\ \" \' \0 \xHH`。中身は UTF-8 のバイト列です。
- `f"x={x}"` は値を埋め込む文字列で、`print`・`println`・`format` の引数にだけ書けます（§10）。`{x:04x}` のように書式も付けられます。

## 3. 型と値

| 型 | 内容 |
| --- | --- |
| `bool` | `true`・`false` |
| `i8` `u8` `i16` `u16` `i32` `u32` | 整数。演算はその型の幅でラップする |
| `f32` | 単精度浮動小数（VM を `PPS_ENABLE_F32` でビルドしたときだけ実行できる） |
| `str` | 文字列（読み出し専用のバイト列。`&[u8]` の別名、§10） |
| `[T; N]`、構造体 | 配列と構造体（グローバル変数と ROM の表に置く） |
| `enum` | 名前の付いた整数 |
| `&T`、`&mut T`、`&[T]`、`&mut [T]` | 参照とスライス（§9） |
| `fn(T...) -> R` | 関数の値（§11） |

**暗黙の変換はありません。** 変換は `as` で書きます。`bool` と数の変換は `as` でもできず、比較で作ります。

```pico
export fn main() {
    var a: u8 = 250
    a += 10                   // 4（u8 でラップ）
    var b = a as i32 * 100    // 400
    var big = b > 300         // bool は比較で作る
    var f = b as f32 / 3.0
    var n = f as i32          // 133（f32 → 整数は飽和、NaN は 0）
    if big {
        println(n)
    }
}
```

- 整数リテラルは文脈の型になり、文脈がなければ `i32` です。型の範囲外ならコンパイルエラーです。
- 二項演算の両辺は同じ型でなければなりません。`>>` は符号付きの型なら算術シフトです。
- `&&`・`||` は短絡評価です。評価順は左から右です。

## 4. 宣言

```pico
const LED: u8 = 25                  // 定数（使う場所に埋め込む）
const N = 8                         // 型を省略した整数定数は、使う場所の型になる
var count: i32                      // グローバル変数（0 で始まる）
var limit: i32 = LED as i32 * 4     // 初期値はロード時（__init）に計算する
var temps: [i16; N]                 // 配列

fn helper(a: i32, b: i32) -> i32 {  // 内部の関数
    return a * b + limit
}

export fn on_tick() {               // ホストから呼べる関数
    count += 1
    temps[count % N] = helper(count, 2) as i16
}
```

- トップレベルの名前はモジュールの中で一意で、宣言の順序は自由です（後ろで宣言したものも使えます）。
- ローカル変数は `var x: T`、`var x = 式`、`var x: T = 式` のどれかです（初期値を書かなければ 0）。
- 同じ名前の再宣言（シャドーイング）はできません。ローカル変数はトップレベルの名前とも別の名前にします。
- 再帰呼び出しはできます。深さは VM の呼び出しスタックの大きさで決まり、あふれると `PPS_E_STACK` で止まります。

## 5. 文と制御

```pico
var state: i32

export fn step(cmd: i32) -> i32 {
    if cmd < 0 {
        return -1
    } else if cmd == 0 {
        state = 0
    } else {
        state += cmd
    }
    var i = 0
    while i < 3 {
        i += 1
        if i == 2 { continue }
        state *= 2
    }
    loop {                    // 無限ループ
        if state < 100 { break }
        state -= 100
    }
    for k in 0..4 { state += k }      // 0, 1, 2, 3（for の変数は代入できない）
    return state
}
```

- 条件は `bool` でなければなりません（`if n { }` はエラー。`if n != 0 { }` と書く）。
- 値を返す関数は、どの経路も `return` で終わらなければなりません。
- `for i in a..b` は a から b-1、`a..=b` は b まで。終わりの値は最初に 1 回だけ計算します。

### `if` 式とラベル付きの `break`

```pico
var map: [[u8; 4]; 3]

fn sign(n: i32) -> i32 {
    return if n > 0 { 1 } else if n < 0 { -1 } else { 0 }
}

export fn main() {
    var fast = sign(5) > 0
    var speed = if fast { 10 } else { 2 }   // 10
    map[1][2] = 1
    var found = -1
    rows: for y in 0..3 {
        for x in 0..4 {
            if map[y][x] != 0 {
                found = y * 10 + x
                break rows                    // 外側の for を抜ける
            }
        }
    }
    println(speed, " ", found)                // 10 12
}
```

- `if 条件 { 式 } else { 式 }` は値になります。波かっこの中は式 1 つだけで、`else` は省略できません（`else if` は続けられる）。
  両方の枝は同じ型で、選ばれた枝だけを計算します。文の先頭の `if` は今までどおり if 文です。
- `名前:` を `while`・`for`・`loop` の前に付けると、`break 名前`・`continue 名前` でそのループを抜ける・続けることができます。

### `match`

```pico
var speed: i32

fn start() { speed = 1 }
fn stop() { speed = 0 }

export fn command(cmd: u8) {
    match cmd {
        0 => stop()
        1, 2 => { speed = 10; start() }
        3..=9 => speed = cmd as i32
        else => trap(1)
    }
}
```

- 対象は整数・`bool`・`enum`。パターンは定数・`,` で並べた定数・`a..=b` の範囲です。
- 次の腕へは流れ落ちません。`else` を省略してどれにも当たらなければ何もしません。

## 6. 配列と構造体

```pico
struct Sensor {
    pin: u8,
    last: i16,
}

var sensors: [Sensor; 4]
var history: [i16; 16]

export fn sample(i: i32, v: i16) {
    sensors[i].last = v               // 添字は実行時に検査する（範囲外は PPS_E_BOUNDS）
    sensors[i].pin = i as u8
    history[0] = sensors[i].last
    sensors[3] = sensors[i]           // 同じ型どうしは丸ごと代入できる
    println(sensors.len)            // 4
}
```

- 配列と構造体は、グローバル変数・ローカル変数と ROM の表に置けます。引数・戻り値にはできません。
  関数に渡すときは参照（§9）を使います。
- グローバル変数と ROM の表は 64KB を超えてかまいません（上限はホストが渡す RAM 領域の大きさ。配列の要素数は 2^31 − 1 まで）。

### ローカルの配列・構造体

```pico
struct P { x: i32, y: i32 }

fn sum(a: &[i32]) -> i32 {
    var s = 0
    for i in 0..a.len { s += a[i] }
    return s
}

export fn main() {
    var buf: [i32; 4]                  // 0 で始まる
    for i in 0..4 { buf[i] = i * i }
    var p = P { x: 1, y: 2 }           // 型はリテラルから決まる
    var q = p                          // 丸ごとのコピー
    q.x = 10
    var a = [5, 6, 7]                  // [i32; 3]（最初の要素の型）
    println(sum(&buf), " ", p.x + q.x, " ", sum(&a[1..]))   // 14 11 13
}
```

- ローカルの配列・構造体は、関数を呼ぶたびに RAM 領域の後ろ（フレーム領域）に置かれ、0 で始まります。再帰でも呼び出しごとに
  別の場所です。ループの中で宣言すると、宣言のたびに 0（か初期値）から始まります。
- 1 つの関数のローカルの配列・構造体の合計は 65535 バイトまでです。RAM 領域が足りなくなると、呼び出しの時点で `PPS_E_STACK` で止まります。
- ローカルを指す参照は、関数の外に出せません（§9）。

### リテラルと ROM の表

```pico
struct P { x: i16, y: i16 }

const SIN: [i16; 4] = [0, 70, 100, 70]                 // ROM（Flash）に置く表
const ORIGIN: P = P { x: 0, y: 0 }
var ps: [P; 2] = [P { x: 1, y: 2 }, P { x: 3, y: 4 }]  // 初期値
var zeros: [u8; 8] = [0; 8]

export fn main() {
    ps[1] = P { x: SIN[2], y: -1 }   // 構造体リテラルはフィールドをすべて書く
    ps[0] = ORIGIN                   // ROM の表を RAM にコピーする
    println(ps[1].x as i32)        // 100
}
```

- 集約型の `const` は ROM に置かれ、読み出し専用です（代入はコンパイルエラー）。RAM を使いません。

## 7. `enum`

```pico
enum State: u8 { Idle, Run, Stop = 10, Error }   // Idle=0, Run=1, Stop=10, Error=11

var st: State = State.Idle

export fn tick() {
    match st {
        State.Idle => st = State.Run
        State.Run => st = State.Stop
        State.Stop, State.Error => st = State.Idle
    }
    println(st as i32)
}
```

- 中身の型を省略すると `u8` です。`==`・`!=`・`match`・`as` での整数との変換ができます。
- `else` のない `match` で値を書き漏らすとエラーです。

## 8. 組み込みの関数

```pico
export fn main() {
    var a = -7
    println(abs(a))                 // 7
    println(min(a, 3))              // -7
    println(max(a, 3))              // 3
    assert(a < 0)                     // 偽なら TRAP 0 で止まる
    if a > 100 {
        trap(5)                       // TRAP 5（ホストは pps_trap_arg で 5 を読める）
    }
}
```

`f32_bits(x)` と `f32_from_bits(b)` は、f32 と u32 のビット列をそのまま読み替えます（`as` は値の変換です）。
命令は出ないので、指数部を取り出すような処理を速く書けます。

```pico
export fn main() {
    var b = f32_bits(1.5)
    println(b >> 23)                // 127（指数部）
    println(f32_from_bits(0x4000_0000) as i32)   // 2
}
```

出力の `print`・`println` と、バッファに書く `format` も組み込みです（§10）。これらの名前は関数や変数の名前に使えません。

### 数学のライブラリ（`std/math.pico`・`std/math_f32.pico`・`std/math_libm.pico`）

整数の関数・乱数と f32 の定数・分類は `std/math.pico` に、C の `<math.h>` に当たる f32 の関数は、次のどちらか一方にあります。
使うときだけ、`std/math.pico` と一緒にコンパイラに渡します。関数の名前と型は同じなので、スクリプトを変えずに差し替えられます。

- `std/math_f32.pico`：pico-pico-script で書いたもの。ポートの用意は要りません
  （`ppsc main.pico std/std.pico std/math.pico std/math_f32.pico -o prog.ppb`）。
- `std/math_libm.pico`：ポートの C の libm（`sqrtf`・`sinf` など）をネイティブ関数として呼ぶ宣言。ずっと速く、精度も libm のとおりですが、
  ポートが用意している必要があります（posix の `pps_run`、NuttX の `CONFIG_PPS_MATH_LIBM`、プレイグラウンド。[porting.md](porting.md)）。

使わない関数はモジュールに入りません（整数の関数だけなら f32 なしの VM でも動きます）。

```pico
// with: std/math.pico
// with: std/math_f32.pico
export fn main() {
    var r = hypot(3.0, 4.0)                     // 5.0
    var a = atan2(1.0, 1.0) * 180.0 / PI        // 45.0
    println(f"{r:.1} {a:.1} {sqrt(2.0):.6} {pow(2.0, 0.5):.6}")
    srand(millis())
    println(rand_range(1, 7), " ", isqrt(1000), " ", clamp(150, 0, 100))
}
```

| 種類 | 関数 | ファイル |
| --- | --- | --- |
| 整数 | `clamp(x, lo, hi)`・`sign(x)`（i32）、`ipow(b: i32, e: u32)`、`isqrt(x: u32)`、`gcd(a: u32, b: u32)` | math.pico |
| 乱数（xorshift32） | `srand(seed: u32)`、`rand() -> u32`、`rand_range(lo, hi) -> i32`（lo 以上 hi 未満）、`randf() -> f32`（0 以上 1 未満） | math.pico |
| 分類など | `isnan`・`isinf`・`isfinite`・`signbit`・`copysign(x, y)`・`clampf(x, lo, hi)`、定数 `PI`・`TAU`・`INFINITY`・`NAN` | math.pico |
| 丸め・余り | `floor`・`ceil`・`round`（半分は 0 から遠い方）・`trunc`、`fmod(x, y)`、`ldexp(x, n: i32)` | math_f32 か math_libm |
| べき・根 | `sqrt`・`cbrt`・`hypot(x, y)`・`pow(x, y)` | 同上 |
| 指数・対数 | `exp`・`exp2`・`expm1`・`log`・`log2`・`log10`・`log1p` | 同上 |
| 三角関数 | `sin`・`cos`・`tan`・`asin`・`acos`・`atan`・`atan2(y, x)` | 同上 |
| 双曲線関数 | `sinh`・`cosh`・`tanh` | 同上 |

`abs`・`min`・`max` は組み込みです（f32 にも使えます）。`std/math_f32.pico` の関数は C の float 版（`sqrtf` など）と同じ値を目指していて、
NaN・無限大・`-0.0` の扱いも C と同じです。正しい値との差は、`sqrt`・丸め・`fmod`・`ldexp` は 0（正しく丸める）、ほかは 0.5〜2.4 ulp
以内です（`tan` だけ約 3.4 ulp。`tests/math/` で C の libm と比べています）。三角関数は大きな x（10^38 まで）でも精度が落ちません。

速さ（PC）は、`std/math_f32.pico` で 1 回 0.02〜0.45 µs（`sin` 0.16、`pow` 0.45 µs）、`std/math_libm.pico` で 0.01〜0.02 µs です
（表は [bench/README.md](../bench/README.md)）。

### 文字列・ビット・CRC・時間・入力のライブラリ（`std/str.pico`・`std/bits.pico`・`std/crc.pico`・`std/time.pico`・`std/io.pico`）

どれも pico-pico-script で書いてあり、ポートの用意は要りません（`std/io.pico` だけは、ポートの `read_byte` を 1 つ使います）。
使うファイルだけをコンパイラに渡します（`// with:` の行でも）。
使わない関数・表はモジュールに入りません。結果の `str` は引数の一部を指すスライスで、コピーしません。

```pico
// with: std/str.pico
// with: std/bits.pico
// with: std/crc.pico
// with: std/time.pico
var frame: [u8; 8]
var tk: Ticker

export fn main() {
    var line = " SET led=3 "
    var cmd = trim(line)
    if starts_with(cmd, "SET ") {
        var v = parse_i32(after(cmd, '='))
        if parse_ok() {
            println(before(cmd[4..], '='), " -> ", v)    // led -> 3
        }
    }
    put_u16_be(&mut frame, 0, 0x1234)                  // バイト列に 16 ビットを書く
    put_u16_le(&mut frame, 2, crc16_modbus(frame[0..2]))
    println(get_u16_le(&frame, 2), " ", popcount(0xFF), " ", crc32("123456789"))
    ticker_start(&mut tk, 500)
    if tick(&mut tk) { println("500 ms") }             // 500 ms ごとに true
}
```

| ファイル | 関数 |
| --- | --- |
| str.pico（文字） | `is_digit`・`is_alpha`・`is_alnum`・`is_space`・`is_upper`・`is_lower`、`to_upper`・`to_lower`（1 文字）、`ascii_upper(buf)`・`ascii_lower(buf)`、`digit_value(c, base)` |
| str.pico（比較・検索） | `compare(a, b)`・`eq_ignore_case`・`starts_with`・`ends_with`・`find(s, p)`・`find_byte(s, c)`・`rfind_byte`・`contains`・`count_byte` |
| str.pico（切り出し） | `trim`・`trim_start`・`trim_end`、`before(s, c)`・`after(s, c)`（区切り c の前と後）、`field(s, c, n)`（n 番目の部分）、`field_at(s, c, from)`（from 番目のバイトから次の c までの部分。`p += f.len + 1` で続きを読む） |
| str.pico（パターン） | `glob_match(pat, s)`（`*` は 0 バイト以上、`?` は任意の 1 バイトだけ。Lua のパターンや `gsub` はありません） |
| str.pico（バイト列・数） | `copy_bytes(dst, src)`・`fill(buf, v)`・`replace_byte(buf, from, to)`、`parse_i32`・`parse_u32`（10 進・`0x`・`0b`）・`parse_f32`、`parse_ok()`（直前の parse が成功したか） |
| bits.pico | `bit`・`set_bit`・`clear_bit`・`toggle_bit`・`get_bits(x, lo, w)`・`set_bits`、`popcount`・`clz`・`ctz`・`rotl`・`rotr`・`bswap16`・`bswap32`・`bit_reverse` |
| bits.pico（バイト列） | `get_u16_le(buf, off)`・`get_u16_be`・`get_i16_*`・`get_u32_*`・`get_i32_*`・`get_f32_*`、`put_u16_le(buf, off, v)`・`put_u16_be`・`put_u32_*`・`put_f32_*` |
| collections.pico | `Vec<T, N>`（`vec_push`・`vec_pop`・`vec_get`…）、`Map<K, V, N>`（`map_set`・`map_get`…）。詳しくは §14 |
| crc.pico | `crc8(d, poly, init)`・`crc8_maxim`、`crc16(d, poly, init)`・`crc16_ccitt`・`crc16_modbus`、`crc32`・`crc32_fast`（1 KB の表で約 7 倍速い）、`*_update`（分けて計算）、`fnv1a`・`sum8`・`xor8` |
| time.pico | `elapsed_ms(since)`・`timed_out(since, ms)`・`time_after(a, b)`（`millis()` が 0 に戻っても正しい）、`elapsed_us`・`delay_us(us)`（`micros()` を回す短い待ち）、周期の `Ticker`・`ticker_start`・`tick`・`ticker_remaining`・`ticker_wait`（次の周期まで `delay_ms` で待つ）、49 日を超えて数える `Time64`（`time64_update(&mut t, millis())`・`time64_after`・`time64_diff`・`time64_secs`。i64 の型の代わり） |
| io.pico | `read_byte()`（ネイティブ。入力があれば 0〜255、なければ待たずに -1）、`wait_byte(timeout_ms)`、`read_line(buf, timeout_ms)`・`read_until(buf, delim, timeout_ms)`（読んだ長さ、時間切れは -1）、`discard_input()`、`IO_FOREVER` |

- `parse_*` は前後の空白を無視し、数字でない文字があるか、空か、型に収まらなければ 0 を返して `parse_ok()` が `false` になります。
  `parse_f32` の誤差は 1 ulp ほどです（正しく丸めるとは限りません）。
- `crc32` は zlib・Ethernet と同じ、`crc16_modbus` は Modbus RTU、`crc8(d, 0x31, 0xFF)` は Sensirion のセンサー、`crc8_maxim` は 1-Wire です。
- 待つのは標準の `delay_ms(ms)` です（待つあいだ VM は止まり、RTOS ではほかのタスクが動きます）。`micros()` はマイクロ秒の時計で、
  約 71 分で 0 に戻ります。
- `read_line` は `"\n"`・`"\r"`・`"\r\n"` のどれでも行を終え、改行は `buf` に入れません。`buf` がいっぱいになったら、そこまでの長さを
  返します（続きは次の呼び出しで）。時間は呼び出しからの合計で、`IO_FOREVER` ならいつまでも待ちます。入力元はポートが決めます
  （`pps_run` と NuttX は標準入力、プレイグラウンドは画面の入力欄）。

```pico
// with: std/io.pico
var line: [u8; 32]

export fn main() {
    println("コマンドを入力してください")
    var n = read_line(&mut line, 10000)        // 10 秒待つ
    if n < 0 {
        println("時間切れ")
    } else if line[0..n] == "on" {
        println("ON")
    }
}
```

## 9. 参照とスライス

配列・構造体を関数に渡したり返したりするには参照を使います。参照はグローバル変数・ROM の表・ローカルの配列と構造体を
指せます。ローカルを指す参照は関数の外に出せない規則（下記）があるので、無効になることはありません。

| 型 | 中身 | 書き込み |
| --- | --- | --- |
| `&[T; N]`、`&S` | 配列・構造体の参照 | できない |
| `&mut [T; N]`、`&mut S` | 同上 | できる |
| `&[T]` | スライス（参照と要素数） | できない |
| `&mut [T]` | 同上 | できる |

```pico
struct P { x: i16, vx: i16 }

var ps: [P; 4]
var buf: [i32; 8]
const TBL: [i32; 3] = [10, 20, 30]

fn sum(a: &[i32]) -> i32 {             // 長さの違う配列も ROM の表も受け取れる
    var s = 0
    for i in 0..a.len { s += a[i] }    // スライスの添字も実行時に検査する
    return s
}

fn step(p: &mut P) {
    p.x += p.vx
}

fn at(i: i32) -> &mut P {
    return &mut ps[i]
}

export fn main() {
    println(sum(&buf) + sum(&TBL))  // &[i32; 8] → &[i32] は自動で変換する
    println(sum(&[1, 2, 3]))         // 定数のリテラルは ROM に置かれる
    step(&mut ps[2])
    var q = at(1)
    q.vx = 5
    ps[0] = *q                         // * で参照の先を丸ごとコピーする
}
```

- `&mut` は RAM のグローバルからだけ作れます（ROM の表からは作れません）。
- 参照（`&T`・`&mut T`）は引数・ローカル変数・戻り値・スカラーのグローバル変数に置けます。初期値も必要です。
  構造体のフィールドと配列の要素にも置けますが、入れられるのはグローバルなどを指す参照だけで（ローカル由来・引数の参照は入れられません）、
  参照を含む変数（`var h: Handler`）には初期値が必要です。ROM の表（`const`）には置けません。
  これで「関数の値と状態への参照の組」を作れます（クロージャの代わり）：

  ```
  struct Handler { f: fn(&mut Counter, i32), ctx: &mut Counter }
  var h: Handler = Handler { f: add, ctx: &mut counter }
  fn fire(h: &Handler, x: i32) { h.f(h.ctx, x) }
  ```
- スライス（`&[T]`・`&mut [T]`）はそれに加えて、構造体のフィールド・配列の要素・ROM の表・戻り値にも置けます（8 バイト）。
  初期値を書かなければ空（長さ 0）です。
- `x[a..b]`・`x[a..]`・`x[..b]` で配列・スライスの一部をスライスにします（コピーしません）。`&mut x[a..b]` は書き込める
  スライスです。`0 <= a <= b <= x.len` でなければ `PPS_E_BOUNDS` で止まります。

### ローカルを指す参照の規則

```pico
var saved: str

fn tail(s: str) -> str { return s[1..] }    // 引数で受けたスライスは返せる

fn uart_read(buf: &mut [u8]) -> i32 { buf[0] = 72; buf[1] = 105; return 2 }

export fn main() {
    var line: [u8; 16]
    var n = uart_read(&mut line)        // ローカルのバッファを渡すのはよい
    println(tail(line[0..n]))          // i
    // saved = line[0..n]               // エラー：ローカルを指すスライスはグローバルに入れられない
    saved = "ok"                        // 文字列リテラル・グローバル・ROM の表なら入れられる
}
```

- `&ローカル`・`ローカル[a..b]` と、定数でない要素を含むリテラルの参照（`f(&P { x: a, y: 0 })`）・`&mut` のリテラルは
  「ローカル由来」です。引数の参照・スライスは「ローカルを指しているかもしれない」ものとして扱います。
- **グローバル変数・構造体のフィールド・配列の要素に入れられるのは、グローバル・ROM の表・文字列リテラルなどから作った値だけ**です。
  引数で受けた参照・スライスも入れられません。
- ローカル由来の値は**返せません**。引数で受けた参照・スライス（とその範囲）は返せます。呼び出しの結果は、渡した参照・スライスの
  引数がローカル由来ならローカル由来です。
- 参照・スライスのローカル変数は、その変数に入れる値のうち、いちばん強い由来になります（文の順によりません）。

```pico
var data: [i32; 8]

fn fill(a: &mut [i32], v: i32) {
    for i in 0..a.len { a[i] = v }
}

export fn main() {
    fill(&mut data[2..5], 7)           // data[2]〜data[4] だけ
    var head = data[..3]               // &[i32]：data[0]〜data[2]
    println(head[2], " ", data[4], " ", data[5])   // 7 7 0
}
```

## 10. 文字列と出力

`str` は読み出し専用のバイト列（`&[u8]` と同じ型）で、ROM か RAM の場所と長さの組です。文字列リテラルは ROM に置かれ、
同じ内容や、ほかの文字列の一部と同じものは共有されます。文字単位（UTF-8 の 1 文字ずつ）の処理はしません。

```pico
const NAME = "pico"                         // str の定数
const MENU: [str; 3] = ["Start", "Config", "Exit"]
struct Item { name: str, id: u8 }
var items: [Item; 2]

fn label(i: i32) -> str {                   // str を返せる
    return MENU[i]
}

export fn main() {
    var s: str                              // 初期値なしは空（長さ 0）
    s = "LED ON"
    var cmd = s[..3]                        // "LED"（コピーしない）
    var arg = s[4..]                        // "ON"
    if cmd == "LED" && arg != "OFF" {       // == と != は中身を比べる
        println(f"{cmd}: {arg} ({s.len} bytes)")   // LED: ON (6 bytes)
    }
    match label(2) {
        "Start", "Config" => println("setup")
        else => println("menu: ", label(2))  // menu: Exit
    }
    items[0].name = NAME
    items[0].id = 1
    print(items[0].name, " ")
    println(items[0].id, " ", items[1].name.len == 0)   // pico 1 true
}
```

- `==`・`!=` は `str`・`&[u8]`・`&mut [u8]` どうしで使えます（長さと中身のバイトがすべて同じなら等しい）。大小の比較はできません。
- `match` の対象に `str` を使えます。パターンは文字列リテラル（`,` で複数）と `else` です。
- RAM の配列を `&mut [u8]` や `str` として扱えます（`var cmd: str = line[0..n]` のように、受け取ったバイト列の一部を名前で比べる）。

### `print`・`println`

`print(値, ...)` は値を順に書き、`println(値, ...)` はその後に改行を書きます（`println()` は改行だけ）。
`f"..."` の `{式}` は、その位置に値を並べたのと同じです（`{{`・`}}` で `{`・`}` を書きます。`{ }` の中に文字列リテラルは書けません）。

| 値の型 | 書き方 |
| --- | --- |
| `str`（`&[u8]`・`&mut [u8]`） | そのままのバイト列 |
| 整数・`enum` | 10 進 |
| `bool` | `true`・`false` |
| `f32` | ポートが決める（posix とプレイグラウンドは C の `%g` と同じ）。`std/std_f32.pico` も渡す |

- 出力は `std/std.pico` のネイティブ関数 `write_str` に渡ります（行き先はポートが決める。PC なら標準出力、マイコンなら UART など）。
  数値を 10 進にする `write_i32`・`write_u32` は `std/std.pico` に pico-pico-script で書いてあります。
- バッファは使いません。隣り合う文字列の定数（定数の数値と `println` の改行を含む）は、コンパイラが 1 回の `write_str` にまとめます。

### 書式の指定

`f"..."` の `{式:書式}` で、幅・0 埋め・16 進などを指定できます。書式は `[0][幅][.桁数][x|X|b]` です。

```pico
export fn main() {
    var id: u8 = 7
    var reg: u16 = 0xBEEF
    var t: f32 = 23.456
    var n = -42
    println(f"id={id:03} reg=0x{reg:04X} bits={id:08b}")   // id=007 reg=0xBEEF bits=00000111
    println(f"[{n:6}] [{n:06}] [{n:x}]")                   // [   -42] [-00042] [ffffffd6]
    println(f"t={t:.1} [{t:8.2}]")                         // t=23.5 [   23.46]
}
```

| 書式 | 意味 | 使える型 |
| --- | --- | --- |
| `{x:5}` | 幅（右寄せ、0〜255） | すべて（`f32` は桁数と一緒に `{x:8.2}`） |
| `{x:05}` | 足りない分を 0 で埋める | 整数・`enum` |
| `{x:x}`・`{x:X}`・`{x:b}` | 16 進（小文字・大文字）・2 進 | 整数・`enum` |
| `{x:.2}` | 小数の桁数（0〜9、四捨五入） | `f32` |

- 符号付きの整数の 16 進・2 進は、同じ幅の符号なしとして書きます（`i8` の -1 は `ff`）。
- `f32` の桁数の指定は `std/std.pico` だけで動きます（`std_f32.pico` は要りません）。NaN は `nan`、絶対値が 2^31 以上は `inf`・`-inf` になります。

### `format`：バッファに書く

`format(buf, 値, ...)` は、`print` と同じ値を `&mut [u8]` のバッファに書き、書いた部分を `str` で返します。
入りきらない分は捨てます（返す `str` の長さで分かります）。

```pico
var line: [u8; 32]

fn show(t: i32) -> str {
    return format(&mut line, f"T={t:3} C")          // グローバルのバッファなら返せる
}

export fn main() {
    var buf: [u8; 8]
    var s = format(&mut buf, "x=", 12345, ",", 678)   // 8 バイトに入る分だけ
    println(s, " ", s.len)                          // x=12345, 8
    println(show(25))                               // T= 25 C
}
```

- 値ごとに `std/std.pico` の `fmt_str`・`fmt_i32`・`fmt_u32` を呼びます。自分で使うこともできます：
  `fmt_i32(buf, p, v, 0)` は位置 `p` から `v` を 10 進で書き、次の位置を返します（最後の引数は書式。0 なら書式なし）。
- 桁数を指定しない `f32` は、ポートが用意するネイティブ関数 `fmt_f32`（`std/std_f32.pico`。posix にはある）を使います。
- ローカルのバッファに書いた結果は、ローカルを指すスライスなので返せません（§9）。

## 11. 関数の値

```pico
fn idle(ev: u8) { }
fn run(ev: u8) { st = st + ev as i32 }

const HANDLERS: [fn(u8); 2] = [idle, run]   // ROM の表
var st: i32
var on_tick: fn(u8) = idle

fn add(a: i32, b: i32) -> i32 { return a + b }
fn apply(f: fn(i32, i32) -> i32, x: i32) -> i32 { return f(x, x) }

export fn step(ev: u8) {
    HANDLERS[st % 2](ev)                     // 式の値を呼ぶ
    on_tick(ev)
    if on_tick == idle { on_tick = run }
    println(apply(add, 21))                // 42
}
```

- 関数の名前を呼ばずに書くと、その関数の値になります（`const` や ROM の表にも書けます）。
- できることは代入・`==`・`!=`・呼び出しだけです。`extern fn` は値にできません。
- 0 は「何も指さない」値で、初期値を書かない変数は 0 です。0 を呼ぶと `PPS_E_BOUNDS` で止まります。

## 12. ネイティブ関数

ホストの関数は `extern fn` で宣言して呼びます。宣言はファイルにまとめ、スクリプトと一緒にコンパイラに渡します。

```pico
extern fn matrix_row(row: u8, bits: u8)
extern fn eeprom_write(addr: u16, data: &[u8]) -> bool
extern fn sensor_read(buf: &mut [u8]) -> i32

var rx: [u8; 16]

export fn main() {
    matrix_row(0, 0b1010_0101)
    if !eeprom_write(0x10, &[0x00, 0xAF]) {
        println("eeprom error")
    }
    var n = sensor_read(&mut rx)
    println(n)
}
```

- 引数は `bool`・整数・`f32`・`enum`・`str`・スカラーの要素のスライス・関数の値（`fn(...)`。ホストへは `u16` の関数番号で渡る。`std/event.pico` のハンドラ）で、最大 8 セル（`str` とスライスは 2 セル）です。
  戻り値は 0 か 1 個（`str`・スライスと参照を除く）です。
- `str` の引数は、C では `const char *s, uint32_t len`（**NUL 終端なし**）、C++ では `std::string_view`、Rust では `&[u8]` で受け取ります。
- ホスト側の実装は、C・C++・Rust の関数からサンクを自動で作れます（[`bind/README.md`](../bind/README.md)）。
- スクリプトの宣言とホストの関数の型が違うと、モジュールのロード時に `PPS_E_BADMOD` で断られます。

### ボードの入出力（`std/gpio.pico`・`i2c`・`spi`・`uart`・`adc`・`pwm`）

GPIO などは、どのボードでも同じ名前と型の宣言ファイルがあります。使うファイルだけを一緒に渡します（`// with:` の行でも）。
用意しているポートは、そのファイルの関数をすべて用意します（NuttX は Kconfig の `PPS_HAL`、posix の `pps_run` は試験用の偽の機器、
プレイグラウンドは GPIO だけ）。用意していないポートでは、ロード時に `PPS_E_BADMOD` になります。

```pico
// with: std/gpio.pico
// with: std/i2c.pico
// with: std/hal.pico
var buf: [u8; 2]

export fn main() {
    gpio_mode(0, GPIO_OUTPUT)
    gpio_write(0, true)
    var n = i2c_write_read(0, 0x48, &[0x00], &mut buf)     // レジスタ 0 から 2 バイト
    if n == HAL_NACK {
        println("センサーが応答しません")
    } else if n >= 0 {
        println((buf[0] as i32 << 8) | buf[1] as i32)
    }
}
```

| ファイル | 関数 |
| --- | --- |
| gpio.pico | `gpio_mode(pin, mode)`（`GPIO_INPUT`・`GPIO_OUTPUT`・`GPIO_INPUT_PULLUP`・`GPIO_INPUT_PULLDOWN`）、`gpio_write(pin, on)`、`gpio_read(pin) -> bool` |
| i2c.pico | `i2c_write(bus, addr, d)`・`i2c_read(bus, addr, buf)`・`i2c_write_read(bus, addr, w, r)`（間はリピーテッドスタート） |
| spi.pico | `spi_config(bus, hz, mode)`、`spi_transfer(bus, cs, tx, rx)`（長い方のバイト数だけ同時に送受信） |
| uart.pico | `uart_open(port, baud)`、`uart_write(port, d)`、`uart_read(port, buf)`（待たない。なければ 0） |
| adc.pico | `adc_read(ch)`（生の値） |
| pwm.pico | `pwm_set(ch, hz, duty)`（duty は 0〜65535、hz が 0 なら止める） |
| hal.pico | エラーの名前 `HAL_ERROR`（-1）・`HAL_NACK`（-2）・`HAL_TIMEOUT`（-3）・`HAL_RANGE`（-4） |

- 失敗はトラップにせず、負の値を返します（センサーが外れてもスクリプトは止まりません）。成功なら `i2c_*`・`spi_transfer`・`uart_*` は
  バイト数、`spi_config`・`uart_open`・`pwm_set` は 0 です。GPIO の関数は戻り値がなく、ない番号のピンは書いても何もせず、読むと `false` です。
- ピン・バス・チャンネルの番号はポートの番号のままです（NuttX は `/dev/gpioN` などの N。[`vm/port/nuttx/README.md`](../vm/port/nuttx/README.md)）。

### 割り込み・イベント（`std/event.pico`）

ボタンの割り込みやタイマーが起きたときに呼ばれる関数（ハンドラ）を登録します。`main` で登録して**戻ると**、あとはホストの
イベントのループが、出来事が起きるたびにハンドラを 1 つずつ最後まで呼びます（先取りはしません）。グローバル変数は呼び出しの間も残ります。

```pico
// with: std/gpio.pico
// with: std/event.pico
var presses: u32
var blinks: u32

fn on_button(t: u32) {               // t は出来事の時刻（micros()）
    presses += 1
}

fn blink(n: u32) {                   // n は溜まった回数（ふつうは 1）
    blinks += n
    gpio_write(25, blinks % 2 == 0)
}

export fn main() {
    gpio_mode(25, GPIO_OUTPUT)
    gpio_mode(14, GPIO_INPUT_PULLUP)
    on_gpio(14, EDGE_FALLING, on_button)
    every_ms(500, blink)
    // ここで戻る。あとは Ctrl-C で止めるまで、ハンドラが呼ばれ続ける
}
```

| 関数 | 内容 |
| --- | --- |
| `on_gpio(pin, edge, handler) -> i32` | ピンの変化（`EDGE_RISING`・`EDGE_FALLING`・`EDGE_BOTH`）で `handler(時刻)` を呼ぶ |
| `every_ms(ms, handler) -> i32` | `ms` ごとに `handler(溜まった回数)` を呼ぶ |
| `after_ms(ms, handler) -> i32` | `ms` 後に 1 回だけ `handler(1)` を呼ぶ（呼んだあとで登録は外れる） |
| `cancel(id)` | 登録を外す（積まれた出来事も呼ばれない） |
| `events_dropped() -> u32` | あふれて捨てた出来事の数 |

- ハンドラは引数 1 つ（`u32`）で戻り値のない関数です（`export fn` でなくてよい）。戻り値は登録の番号（0 以上）か負のエラー
  （`HAL_ERROR`＝同時に 8 個まで・ポートが用意していない・そのピンが割り込みに使えない、`HAL_RANGE`＝`ms` が 0・ピンの番号・`edge`）です。
- 割り込みの中では出来事をキュー（16 件）に積むだけで、ハンドラは通常の文脈で呼ばれます。ハンドラが遅れてキューが満杯になると、
  新しい出来事を捨てて `events_dropped()` に数えます。周期のタイマーはキューに 1 件しか積まず、遅れた回数を引数にまとめます。
- ループは、登録がすべてなくなる（`cancel`・`after_ms` の後）と終わります。Ctrl-C でも止まります（`pps_run` は終了コード 130）。
  ハンドラがトラップしたら、トラップの表示をして終わります。
- **`main` が戻らずに `loop` を回すスクリプトには、出来事は届きません**（溜まるだけで、ハンドラは呼ばれません）。待ちは `loop` ではなくタイマーのハンドラで書きます。
- NuttX の `pps multi` で複数のスクリプトを動かすときは、登録できるのは 1 番目のスクリプトだけです（ほかは `-1`）。
- 用意しているポート：NuttX（Kconfig の `PPS_EVENT`。GPIO の割り込みは `GPIO_INTERRUPT_PIN` のピン。RP2350 の Pico 2 では GPIO 14）、
  posix の `pps_run`（偽の機器。ピンの変化が出来事になる）、プレイグラウンド（ボタンのピン 8・9 とタイマー）。

## 13. ホストとのやりとり

```pico
export var speed: i32 = 100          // ホストが名前で読み書きできるグローバル
export var samples: [i16; 32]

export fn on_timer() {               // ホストが pps_find_export("on_timer") で呼ぶ
    samples[0] = speed as i16
}
```

- `export var` の型は `i32`・`u32`・`f32`・`bool`・中身が `i32`/`u32` の `enum`、配列、構造体です。
- ホストからの使い方は [`porting.md`](porting.md) §5 にあります。

## 14. トラップとデバッグ

| トラップ | 原因 |
| --- | --- |
| `PPS_E_BOUNDS` | 範囲外の添字、0 や型の合わない関数の値の呼び出し |
| `PPS_E_DIV0` | 整数の 0 での割り算・剰余 |
| `PPS_E_MEM` | 不正な参照（ホストが渡した値など）・ROM への書き込み |
| `PPS_E_STACK` | 値スタック・呼び出しスタック・ローカルの配列の置き場所（フレーム領域）が足りない（深い再帰など） |
| `PPS_E_TRAP` | `trap(n)`・`assert` |
| `PPS_E_STOPPED` | ホストが止める要求を出した（実機・`pps run` の Ctrl-C など。下の「止める」） |

`-g` を付けてコンパイルすると、デバッグ情報 `.ppd` ができます。`pps_run` はトラップした場所と呼び出し元をソースの位置で表示します：

```sh
pps run prog.pico std/std.pico      # pps run はいつも -g でコンパイルする
# trap: BOUNDS at pc=16
#   at get (prog.pico:5:5)
#   called from main (prog.pico:12:9)
```

マイコンが表示した pc は、`ppsdis prog.ppb --pc 16` でソースの位置にできます（[`spec/debug.md`](../spec/debug.md)）。
NuttX の実機には `pps upload prog.pico std/std.pico` で送って実行でき、トラップは手元の `.ppd` でソースの位置になります
（[`vm/port/nuttx/README.md`](../vm/port/nuttx/README.md)）。

**走り続けるスクリプトを止める**：`loop` から出ないスクリプトは、ホストが止める要求を出すと、次のループの周回か関数の呼び出しで
`PPS_E_STOPPED` のトラップとして止まります（位置とバックトレースはほかのトラップと同じ形で出ます）。`pps run` では Ctrl-C、
NuttX の NSH では Ctrl-C、`pps upload` では PC で Ctrl-C を押します（終了コードは 130）。`delay_ms` の中は待つのをやめて、次の周回で止まります。
ネイティブ関数の中ではすぐには止まりません。止めたあとも、グローバル変数はそのまま残り、`pps_call` を続けて呼べます。

### ジェネリクス（型の引数）

関数と構造体に型の引数を付けられます。使われた型の引数ごとに、コンパイラが具体的な関数・構造体を作ります（単相化）。
実行時の型情報は持たず、VM は変わりません。使われない具体化はモジュールに入りません。

```pico
struct Pair<A, B> { first: A, second: B }
struct Buf<T, const N: u32> { len: i32, data: [T; N] }       // const N: u32 は整数の引数

fn larger<T>(a: T, b: T) -> T {
    if a > b { return a }
    return b
}

fn total<T, const N: u32>(a: &[T; N], zero: T) -> T {
    var t = zero
    for i in 0..N { t += a[i] }
    return t
}

var nums: [i32; 3] = [4, 9, 2]
var buf: Buf<u8, 16>
var pair: Pair<u8, i16>

export fn main() {
    var big = larger(9, 3)              // T = i32（引数から決まる）
    var sum = total(&nums, 0)           // T = i32、N = 3
    buf.data[0] = 1
    pair.first = 4
}
```

- 型の引数は、呼び出しの引数の型から決まります（`larger::<i32>(..)` のような書き方はありません）。整数のリテラルは、ほかの引数で決まる型に合わせ、
  決まらなければ `i32` です。決まらない型の引数はエラーです。
- 型は `Name<i32, 16>` のように書きます（整数の定数の名前も使えます）。`const N: u32` の `N` は、本体の中では整数の定数として使えます。
- 型の引数に制約は書きません。具体化したあとの本体で型を調べるので、合わない型を渡すと、本体の中の位置でエラーになります。
  1 度も使われない雛形の本体は調べられません。
- `export fn` にはできません。ジェネリクスの構造体のリテラル（`Pair<u8, u8> { ... }`）は書けません（変数に代入してください）。

### 構造体の演算子（`op_eq`・`op_lt`・`op_index`）

構造体どうしの `==`・`!=`・`<`・`<=`・`>`・`>=` は、決まった名前の関数に書き換えられます。引数は参照です。
`!=` は `op_eq` の否定、`>`・`<=`・`>=` は `op_lt`（引数を入れ替えたり否定したりして）で作ります。
`a[i]`（`a` が構造体）は `op_index(&a, i)` になり、読み取りだけができます。足し算などの算術の上書きはありません
（集約型を値で返せないため。`add(&mut out, &a, &b)` のように書きます）。

```pico
struct Ver { major: u8, minor: u8 }
fn op_eq(a: &Ver, b: &Ver) -> bool { return a.major == b.major && a.minor == b.minor }
fn op_lt(a: &Ver, b: &Ver) -> bool {
    if a.major != b.major { return a.major < b.major }
    return a.minor < b.minor
}
var v1: Ver = Ver { major: 1, minor: 2 }
var v2: Ver = Ver { major: 1, minor: 10 }
var older = v1 < v2                      // op_lt(&v1, &v2)
```

### 固定長の `Vec`・`Map`（`std/collections.pico`）

Lua のテーブルの使いどころの多くは、大きさを型に書いた `Vec<T, N>`・`Map<K, V, N>` で書けます。領域は宣言した大きさで静的に決まり、
上限を超える追加は `false` か `Err(CollErr.Full)` を返します（トラップしません）。要素・キー・値は 1 セルの型です。

```pico
// with: std/collections.pico
var log: Vec<i32, 64>
var table: Map<u32, i32, 16>

export fn main() {
    vec_push(&mut log, 3)                         // 満杯なら false
    var first = unwrap_or(vec_get(&log, 0), -1)   // 範囲外なら Err(CollErr.OutOfRange)
    for i in 0..log.len { log.data[i] += 1 }      // len と data を直接読み書きできる
    table_demo()
}

fn table_demo() {
    map_set(&mut table, 7, 100)                   // キーがあれば置き換える。新しいキーで満杯なら false
    var v = unwrap_or(map_get(&table, 7), 0)      // なければ Err(CollErr.NotFound)
    map_remove(&mut table, 7)
}
```

- `Vec`：`vec_push`・`vec_pop`・`vec_get`・`vec_set`・`vec_insert`・`vec_remove_at`・`vec_clear`・`vec_len`・`vec_as_slice`・`vec_as_mut_slice`。
- `Map`：`map_set`・`map_get`・`map_has`・`map_remove`・`map_find`・`map_len`・`map_clear`。線形探索なので、`N` は 32 くらいまでを目安にしてください。
  ハッシュは入れていません。`str` のキーは、`fnv1a`（`std/crc.pico`）などの数にして使います（`str` の引数はフィールドに入れられないため）。
- **構造体・配列の要素**：構造体や配列は値で渡せないので、参照で受け渡す版を使います。`vec_push_ref(&mut v, &x)`・`vec_set_ref`・`vec_insert_ref`（`*x` をコピーして入れる）、
  `vec_at(&v, i)`・`vec_at_mut(&mut v, i)`（`Result<&T, CollErr>`。要素への参照）、`vec_pop_into(&mut v, &mut out)`、`map_set_ref(&mut m, k, &x)`・`map_at`・`map_at_mut`。
  `vec_remove_at`・`vec_clear`・`map_remove`・`map_find` などは、そのまま構造体の要素で使えます。返した参照は `Vec`・`Map` の領域の中を指すので、そのあとで追加・取り除きをすると、
  同じ位置に別の要素が来ます（古い参照になります）。`Map` のキーは 1 セルの型です。構造体を値で返す `Result<Pt, E>` は書けないので、`Result<&Pt, E>` か出力用の `&mut Pt` の引数を使います。
- Lua のテーブルと違い、配列と辞書を 1 つで兼ねることや、上限を超えて増やすことはできません。

### 失敗を値で返す（`Result`）

トラップはスクリプトを止めてしまうので、失敗してもよい処理は `Result<T, E>` で成功か失敗かを返します。例外のような巻き戻しはなく、
戻り値のただの 2 セル（タグと値）です。`T`・`E` は 1 セルの型（`bool`・整数・`f32`・`enum`・関数の値・参照）で、引数・ローカル・戻り値にだけ使えます
（グローバル変数・構造体のフィールド・配列の要素・ネイティブ関数の戻り値にはできません）。

```pico
enum Fault: u8 { NoDevice, Timeout }

fn read_temp(addr: i32) -> Result<i32, Fault> {
    if addr == 0 { return Err(Fault.NoDevice) }
    if addr > 100 { return Err(Fault.Timeout) }
    return Ok(addr * 10)
}

fn average(a: i32, b: i32) -> Result<i32, Fault> {
    var x = read_temp(a)?                 // Err ならここで return Err(...)
    return Ok((x + read_temp(b)?) / 2)    // 式の中にも書ける
}

fn report(r: Result<i32, Fault>) -> i32 {
    match r {
        Ok(v) => return v
        Err(e) => return -(e as i32) - 1
    }
}

export fn main() {
    var r = average(3, 5)
    var ok = is_ok(r)                       // is_err(r) も
    var t = unwrap_or(r, -1)                // Ok の値、Err なら -1
    var f = err_or(r, Fault.Timeout)        // Err の値、Ok なら Timeout
    report(r)
}
```

- `Ok(x)`・`Err(e)` は型が文脈（戻り値・引数・型を書いた変数）から決まるところにだけ書けます。`var x = Ok(1)` はエラーです。
- `e?` は、`e` が `Err` ならその場で同じ `Err` を返す書き方です。`e` の `Result` の `E` と、今の関数の戻り値の `E` が同じ型でなければなりません。
  `?` は、含まれる**文の先頭で**、現れた順に評価されます（`f(a(), g()?)` の `g()?` は `a()` より先）。
  `&&`・`||` の右側、`if` 式の枝、`while` の条件の中には書けません（毎回・必ず評価されないため。ループの中で変数に入れてください）。
- `match r { Ok(v) => ... Err(e) => ... }` は `Ok` と `Err` の両方の腕が要ります。`v`・`e` は腕の中のローカル変数です。
- `Result` を受け取らずに捨てても警告は出ません。`is_ok`・`unwrap_or` などで確かめるか `?` を付けてください。

### タスク（`task`・`yield`）

`task` は、ホストが `pps_task_run` で少しずつ動かす関数です。`yield` でいったん止まり、次に動かされたときは続きから走ります（ローカル変数は保たれる）。複数のタスクを待ちながら同時に進めたいときに使います。

```
export task blink() {
    var on = false
    loop {
        on = !on
        gpio_write(25, on)
        var t0 = millis()
        while millis() - t0 < 500 { yield }
    }
}
```

- `task NAME() { ... }`（`export task` も）。引数も戻り値もありません。`return` で終わります。
- `yield` は **task の本体の中**（`if`・ループの中はよい）にだけ書けます。task から呼ぶ普通の関数の中では書けません。待つ関数（`wait_ms`）は作れないので、`while millis() - t0 < ms { yield }` と書きます。
- task は関数として呼べず、関数の値にもできません。ローカルの配列・構造体は持てません（グローバルに置く）。
- 動かすのはホストです：`pps run x.pico --task blink --task other`（PC。ラウンドロビン。`main` はなくてもよい。`--rounds N` で周回の上限）、C なら `pps_task_init`・`pps_task_run`（`docs/porting.md`）。
- プレイグラウンドと NuttX の `pps` コマンドは、まだ task を動かせません（プレイグラウンドは、task があると画面に知らせます）。

### 警告

`pps build`・`pps check`・`pps run` は、エラーがなければ、使われないローカル変数（`var` のあと、同じ関数で名前が一度も出てこないもの）と、`return`・`break`・`continue`・`trap(..)` の直後の文（到達しない）に警告を出します。警告は標準エラーに `file:line:col: warning: ...` と出るだけで、コンパイルは成功します。使わない変数は、名前を `_` で始めると警告されません。

## 整形（`pps fmt`）

`pps fmt main.pico` は、字下げ（4 スペース）と空白をそろえて上書きします。`pps fmt --check` は直さずに、整形されていないファイルがあれば終了コード 1 で知らせます（CI 向け）。行の折り返しや結合はせず、桁をそろえるための余分な空白と、`(` の後ろにそろえて書いた行の字下げは残します。VS Code の拡張では「ドキュメントのフォーマット」で同じ整形が走ります。

## 15. ないもの

文字列の連結（`format` でバッファに書くことはできる。数値への変換は `std/str.pico` の `parse_i32` など）、ヒープ（`new`）、クロージャ（かわりに関数の値と状態への参照の組。§9）、可変長のテーブル（かわりに固定長の `Vec`・`Map`。§14）、スタックを持つコルーチン（かわりにスタックなしのタスク。§14）、例外（かわりに `Result` と `?`。§14）、64bit 整数はありません（DESIGN.md §1・§9）。配列・構造体を値として渡す・返すこともできません（参照で渡す）。
