// プレイグラウンドの例（DESIGN.md §5.2）。どれも board.pico と一緒にコンパイルする（web/test/playground.test.mjs が確かめる）。
// expect：出力の先頭、leds：LED が点くこと、trap：止まるときの状態
export const EXAMPLES = [
    {
        name: 'はじめてのプログラム',
        expect: ['hello, pico', '55'],
        src: `// export fn main をはじめに 1 回呼びます
export fn main() {
    print_str("hello, pico")
    var sum = 0
    for i in 1..=10 {
        sum += i
    }
    print_i32(sum)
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
        print_str("move")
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
    print_str("done")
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
    print_i32(balls.len)
    print_i32(total(&[10, 20, 12]))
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
    print_i32(apply(add, 40, 2))
    print_i32(OPS[1](3, 3))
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
    print_i32(get(i))
}

export fn main() {
    for i in 0..3 {
        show(i)
    }
}
`,
    },
];
