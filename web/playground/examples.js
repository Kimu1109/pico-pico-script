// プレイグラウンドの例（DESIGN.md §5.2）。どれも std.pico・board.pico と一緒にコンパイルする（web/test/playground.test.mjs が確かめる）。
// expect：出力の先頭、leds：LED が点くこと、trap：止まるときの状態
export const EXAMPLES = [
    {
        name: 'はじめてのプログラム',
        expect: ['hello, pico', '55'],
        src: `// export fn main をはじめに 1 回呼びます
export fn main() {
    println("hello, pico")
    var sum = 0
    for i in 1..=10 {
        sum += i
    }
    println(sum)
}
`,
    },
    {
        name: 'LED の点滅（tick）',
        leds: true,
        src: `// export fn tick があると、10 ms ごとに呼び続けます（「停止」で止まる）
var ticks: u32
var on: bool

export fn tick() {
    ticks += 1
    if ticks % 25 == 0 {      // 250 ms ごと
        on = !on
        led_set(0, on)
        led_set(1, !on)
    }
}
`,
    },
    {
        name: 'ボタンで LED',
        leds: true,
        src: `// 画面のボタン 0・1 を押すと LED が変わります
var pos: u8
var last: bool

export fn tick() {
    var b = button_read(0)
    if b && !last {           // 押した瞬間だけ
        led_set(pos, false)
        pos = (pos + 1) % 8
        led_set(pos, true)
        println("move")
    }
    last = b
    led_set(7, button_read(1))
}

export fn main() {
    led_set(0, true)
}
`,
    },
    {
        name: '2 進数で LED',
        leds: true,
        expect: [
            '181 = 0b10110101',
            '182 = 0b10110110',
        ],
        src: `// 数を 2 進数で LED に表示します（LED 0 が一番下の桁、LED 7 が一番上の桁）
// ボタン 0 を押すたびに 1 増え、ボタン 1 で最初の数に戻ります（255 の次は 0）
const START: u8 = 181              // 181 = 0b10110101
var value: u8 = START
var last0: bool
var last1: bool

fn show(v: u8) {
    print(v, " = 0b")
    var bit: u8 = 8
    while bit > 0 {
        bit -= 1
        var b = (v >> bit) & 1     // 上の桁から 1 ビットずつ
        led_set(bit, b == 1)
        print(b)
    }
    println()
}

export fn main() {
    show(value)
}

export fn tick() {
    var b0 = button_read(0)
    var b1 = button_read(1)
    if b0 && !last0 {              // 押した瞬間だけ
        value += 1                 // u8 なので 255 + 1 は 0 に戻る
        show(value)
    }
    if b1 && !last1 {
        value = START
        show(value)
    }
    last0 = b0
    last1 = b1
}
`,
    },
    {
        name: '信号機（enum と match）',
        leds: true,
        src: `enum Light: u8 { Red, Green, Yellow }

const WAIT: [u32; 3] = [100, 120, 30]    // 状態ごとの時間（tick の回数、ROM の表）

var light: Light = Light.Red
var count: u32

fn show() {
    led_set(0, light == Light.Red)
    led_set(1, light == Light.Yellow)
    led_set(2, light == Light.Green)
}

export fn main() {
    show()
}

export fn tick() {
    count += 1
    if count < WAIT[light as u8] {
        return
    }
    count = 0
    match light {
        Light.Red => light = Light.Green
        Light.Green => light = Light.Yellow
        Light.Yellow => light = Light.Red
    }
    show()
}
`,
    },
    {
        name: 'ナイトライダー（delay_ms）',
        leds: true,
        expect: ['done'],
        src: `// delay_ms で待ちながら LED を流します（待つ間は画面のボタンを読めません）
export fn main() {
    for round in 0..2 {
        for i in 0..8 {
            led_set(i as u8, true)
            delay_ms(40)
            led_set(i as u8, false)
        }
    }
    led_set(0, true)
    println("done")
}
`,
    },
    {
        name: 'GPIO（std/gpio.pico）',
        leds: true,
        src: `// with: std/gpio.pico
// ボードの入出力の共通の宣言 std/gpio.pico。ここではピン 0〜7 が LED、8・9 がボタン 0・1 です
// （マイコンでは、ポートのピンの番号のまま。同じスクリプトが NuttX の /dev/gpioN でも動きます）
var on = false
var last = false

export fn main() {
    for p in 0..8 {
        gpio_mode(p as u8, GPIO_OUTPUT)
    }
    gpio_mode(8, GPIO_INPUT_PULLUP)
    gpio_write(0, true)
}

// ボタン 0 を押すたびに LED 1〜7 を切り替える
export fn tick() {
    var b = gpio_read(8)
    if b && !last {
        on = !on
        for p in 1..8 {
            gpio_write(p as u8, on)
        }
    }
    last = b
}
`,
    },
    {
        name: 'イベント（std/event.pico）',
        leds: true,
        events: true,
        src: `// with: std/gpio.pico
// with: std/event.pico
// 割り込み・イベント（std/event.pico）。main はハンドラを登録して戻り、あとはイベントのループが、出来事が起きるたびに
// ハンドラを呼びます。LED 0 は 300 ms ごとに点滅し、ボタン 0（ピン 8。ここでは押すと true）で LED 1〜7 が切り替わります
var blink_on = false
var all_on = false

fn on_blink(n: u32) {
    blink_on = !blink_on
    gpio_write(0, blink_on)
}

fn on_button(t: u32) {
    all_on = !all_on
    for p in 1..8 {
        gpio_write(p as u8, all_on)
    }
}

export fn main() {
    for p in 0..8 {
        gpio_mode(p as u8, GPIO_OUTPUT)
    }
    gpio_mode(8, GPIO_INPUT)
    every_ms(300, on_blink)
    on_gpio(8, EDGE_RISING, on_button)
}
`,
    },
    {
        name: '入力（read_byte）',
        input: 'Pico\n',
        expect: ['名前を入力欄に書いて Enter', 'こんにちは、Pico さん'],
        src: `// with: std/io.pico
// 下の入力欄に書いて Enter で送ると、tick の合間に届きます（read_byte は待たずに -1 を返す）
var name: [u8; 32]
var n = 0

export fn main() {
    println("名前を入力欄に書いて Enter")
}

export fn tick() {
    loop {
        var c = read_byte()
        if c < 0 {
            break
        }
        if c == 10 {
            println("こんにちは、", name[0..n], " さん")
            n = 0
        } else if n < name.len {
            name[n] = c as u8
            n += 1
        }
    }
}
`,
    },
    {
        name: '構造体と参照',
        expect: ['3', '42'],
        src: `struct Ball { x: i16, vx: i16 }

var balls: [Ball; 3] = [Ball { x: 0, vx: 1 }, Ball { x: 5, vx: -2 }, Ball { x: 9, vx: 3 }]

fn step(b: &mut Ball) {
    b.x += b.vx
    if b.x < 0 || b.x > 7 {
        b.vx = -b.vx
    }
}

fn total(xs: &[i32]) -> i32 {
    var s = 0
    for i in 0..xs.len {
        s += xs[i]
    }
    return s
}

export fn main() {
    println(balls.len)
    println(total(&[10, 20, 12]))
}

export fn tick() {
    for i in 0..balls.len {
        led_set(balls[i].x as u8, false)
        step(&mut balls[i])
        led_set(balls[i].x as u8, true)
    }
}
`,
    },
    {
        name: '関数の値',
        expect: ['42', '9'],
        src: `fn add(a: i32, b: i32) -> i32 { return a + b }
fn mul(a: i32, b: i32) -> i32 { return a * b }

const OPS: [fn(i32, i32) -> i32; 2] = [add, mul]

fn apply(f: fn(i32, i32) -> i32, x: i32, y: i32) -> i32 {
    return f(x, y)
}

export fn main() {
    println(apply(add, 40, 2))
    println(OPS[1](3, 3))
}
`,
    },
    {
        name: '書式と format・if 式',
        expect: ['  1 0x01 00000001 odd', '  2 0x02 00000010 even', '  3 0x03 00000011 odd', 'line: t=23.46 n=-0042', 'found 1 2'],
        src: `// {式:書式} で幅・0 埋め・16 進・2 進・小数の桁数を指定できます
var line: [u8; 32]
var grid: [[u8; 4]; 3]

export fn main() {
    for i in 1..=3 {
        var kind = if i % 2 == 0 { "even" } else { "odd" }   // if 式
        println(f"{i:3} 0x{i:02x} {i:08b} {kind}")
    }
    // format は決まった大きさのバッファに書き、書いた部分を str で返す
    var t: f32 = 23.456
    var s = format(&mut line, f"t={t:.2} n={-42:05}")
    println("line: ", s)
    // ラベル付きの break で外側のループを抜ける
    grid[1][2] = 9
    rows: for y in 0..3 {
        for x in 0..4 {
            if grid[y][x] != 0 {
                println(f"found {y} {x}")
                break rows
            }
        }
    }
}
`,
    },
    {
        name: '円周率を 400 桁（多倍長）',
        expect: [
            '3.',
            '1415926535 8979323846 2643383279 5028841971 6939937510',
            '5820974944 5923078164 0628620899 8628034825 3421170679',
            '8214808651 3282306647 0938446095 5058223172 5359408128',
            '4811174502 8410270193 8521105559 6446229489 5493038196',
            '4428810975 6659334461 2847564823 3786783165 2712019091',
            '4564856692 3460348610 4543266482 1339360726 0249141273',
            '7245870066 0631558817 4881520920 9628292540 9171536436',
            '7892590360 0113305305 4882046652 1384146951 9415116094',
        ],
        src: `// 円周率を 400 桁：マチンの公式 π = 16·atan(1/5) − 4·atan(1/239)
// atan(1/x) = 1/x − 1/(3x³) + 1/(5x⁵) − …（項が 0 になるまで足す）
// 作業用の配列はローカルに置けます（関数の呼び出しの間だけ RAM を使う）

// pi += coef · atan(1/x)（minus なら引く）
fn add_atan(pi: &mut [u32], x: u32, coef: u32, minus: bool) {
    var term: [u32; N]
    var tmp: [u32; N]
    set_int(&mut term, coef)
    div_small(&mut term, x)            // coef / x
    var k: u32 = 0
    var neg = minus
    while !is_zero(&term) {
        div_to(&mut tmp, &term, 2 * k + 1)
        if neg { sub(pi, &tmp) } else { add(pi, &tmp) }
        div_small(&mut term, x * x)
        k += 1
        neg = !neg
    }
}

export fn main() {
    var t0 = millis()
    var pi: [u32; N]                   // ローカルの配列は 0 で始まる
    add_atan(&mut pi, 5, 16, false)
    add_atan(&mut pi, 239, 4, true)
    print_number(&pi, 400)
    println(f"({millis() - t0} ms)")
}

// ---- 1 万進法の多倍長の固定小数点数（a[0] が整数部、a[1] から小数部を 4 桁ずつ） ----
const N = 104                      // 整数部 1 + 小数部 103（412 桁。最後の数桁は切り捨ての誤差の余裕）
const BASE: u32 = 10000

fn set_int(a: &mut [u32], v: u32) {
    for i in 0..a.len { a[i] = 0 }
    a[0] = v
}

// a = a / d（d は小さい数）
fn div_small(a: &mut [u32], d: u32) {
    var r: u32 = 0
    for i in 0..a.len {
        var x = r * BASE + a[i]
        a[i] = x / d
        r = x % d
    }
}

// dst = src / d
fn div_to(dst: &mut [u32], src: &[u32], d: u32) {
    var r: u32 = 0
    for i in 0..src.len {
        var x = r * BASE + src[i]
        dst[i] = x / d
        r = x % d
    }
}

// a = a + b
fn add(a: &mut [u32], b: &[u32]) {
    var carry: u32 = 0
    var i = a.len - 1
    while i >= 0 {
        var x = a[i] + b[i] + carry
        carry = x / BASE
        a[i] = x % BASE
        i -= 1
    }
}

// a = a - b（a >= b）
fn sub(a: &mut [u32], b: &[u32]) {
    var borrow: u32 = 0
    var i = a.len - 1
    while i >= 0 {
        var y = b[i] + borrow
        if a[i] >= y {
            a[i] = a[i] - y
            borrow = 0
        } else {
            a[i] = a[i] + BASE - y
            borrow = 1
        }
        i -= 1
    }
}

fn is_zero(a: &[u32]) -> bool {
    for i in 0..a.len {
        if a[i] != 0 { return false }
    }
    return true
}

// 小数部を 10 桁ごとに空白、50 桁ごとに改行して書く
var count: i32

fn put_digit(d: u32) {
    print(d)
    count += 1
    if count % 50 == 0 {
        println()
    } else if count % 10 == 0 {
        print(" ")
    }
}

fn print_number(a: &[u32], digits: i32) {
    println(a[0], ".")
    count = 0
    var i = 1
    while count < digits {
        var v = a[i]
        put_digit(v / 1000)
        put_digit(v / 100 % 10)
        put_digit(v / 10 % 10)
        put_digit(v % 10)
        i += 1
    }
}
`,
    },
    {
        name: 'ネイピア数 e を 400 桁（多倍長）',
        expect: [
            '2.',
            '7182818284 5904523536 0287471352 6624977572 4709369995',
            '9574966967 6277240766 3035354759 4571382178 5251664274',
            '2746639193 2003059921 8174135966 2904357290 0334295260',
            '5956307381 3232862794 3490763233 8298807531 9525101901',
            '1573834187 9307021540 8914993488 4167509244 7614606680',
            '8226480016 8477411853 7423454424 3710753907 7744992069',
            '5517027618 3860626133 1384583000 7520449338 2656029760',
            '6737113200 7093287091 2744374704 7230696977 2093101416',
        ],
        src: `// ネイピア数 e を 400 桁：e = 1/0! + 1/1! + 1/2! + …（項が 0 になるまで足す）
export fn main() {
    var t0 = millis()
    var e: [u32; N]                    // ローカルの配列は 0 で始まる
    var term: [u32; N]
    set_int(&mut term, 1)              // 1/0!
    var k: u32 = 1
    while !is_zero(&term) {
        add(&mut e, &term)
        div_small(&mut term, k)        // 1/k! = 1/(k-1)! ÷ k
        k += 1
    }
    print_number(&e, 400)
    println(f"({k - 1} 項、{millis() - t0} ms)")
}

// ---- 1 万進法の多倍長の固定小数点数（a[0] が整数部、a[1] から小数部を 4 桁ずつ） ----
const N = 104                      // 整数部 1 + 小数部 103（412 桁。最後の数桁は切り捨ての誤差の余裕）
const BASE: u32 = 10000

fn set_int(a: &mut [u32], v: u32) {
    for i in 0..a.len { a[i] = 0 }
    a[0] = v
}

// a = a / d（d は小さい数）
fn div_small(a: &mut [u32], d: u32) {
    var r: u32 = 0
    for i in 0..a.len {
        var x = r * BASE + a[i]
        a[i] = x / d
        r = x % d
    }
}

// dst = src / d
fn div_to(dst: &mut [u32], src: &[u32], d: u32) {
    var r: u32 = 0
    for i in 0..src.len {
        var x = r * BASE + src[i]
        dst[i] = x / d
        r = x % d
    }
}

// a = a + b
fn add(a: &mut [u32], b: &[u32]) {
    var carry: u32 = 0
    var i = a.len - 1
    while i >= 0 {
        var x = a[i] + b[i] + carry
        carry = x / BASE
        a[i] = x % BASE
        i -= 1
    }
}

// a = a - b（a >= b）
fn sub(a: &mut [u32], b: &[u32]) {
    var borrow: u32 = 0
    var i = a.len - 1
    while i >= 0 {
        var y = b[i] + borrow
        if a[i] >= y {
            a[i] = a[i] - y
            borrow = 0
        } else {
            a[i] = a[i] + BASE - y
            borrow = 1
        }
        i -= 1
    }
}

fn is_zero(a: &[u32]) -> bool {
    for i in 0..a.len {
        if a[i] != 0 { return false }
    }
    return true
}

// 小数部を 10 桁ごとに空白、50 桁ごとに改行して書く
var count: i32

fn put_digit(d: u32) {
    print(d)
    count += 1
    if count % 50 == 0 {
        println()
    } else if count % 10 == 0 {
        print(" ")
    }
}

fn print_number(a: &[u32], digits: i32) {
    println(a[0], ".")
    count = 0
    var i = 1
    while count < digits {
        var v = a[i]
        put_digit(v / 1000)
        put_digit(v / 100 % 10)
        put_digit(v / 10 % 10)
        put_digit(v % 10)
        i += 1
    }
}
`,
    },
    {
        name: 'トラップとバックトレース',
        trap: 'BOUNDS',
        expect: ['0', '1'],
        src: `// 範囲外の添字はトラップになり、止まった場所と呼び出し元を表示します
var table: [i32; 2] = [0, 1]

fn get(i: i32) -> i32 {
    return table[i]
}

fn show(i: i32) {
    println(get(i))
}

export fn main() {
    for i in 0..3 {
        show(i)
    }
}
`,
    },
];
