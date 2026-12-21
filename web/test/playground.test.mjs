// プレイグラウンドの wasm（コンパイラと VM）のテスト（DESIGN.md §5.2、§8 P11）。先に sh web/build.sh で web/dist を作る。
//   node web/test/playground.test.mjs [DIST]
// - tests/e2e の .pico（ボードにあるネイティブだけを使うもの）を wasm でコンパイル・実行し、// expect:・// trap:・// where: と比べる
// - docs/language.md の例が board.pico と一緒にコンパイルでき、トラップの例以外はトラップせずに動く
// - ページの例（web/playground/examples.js）がすべてコンパイルでき、LED とボタンの例が tick で動く
// - コンパイルエラーの位置
import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, '..', '..');
const dist = process.argv[2] ?? path.join(root, 'web', 'dist');
const { loadCompiler, loadVM, parsePpd, describeTrap } = await import(path.join(dist, 'pps.js'));
const { EXAMPLES } = await import(path.join(dist, 'examples.js'));

const compiler = await loadCompiler(fs.readFileSync(path.join(dist, 'ppsc.wasm')));
const boardSrc = fs.readFileSync(path.join(dist, 'board.pico'), 'utf8');
const stdSrc = fs.readFileSync(path.join(dist, 'std.pico'), 'utf8');
const vmBytes = fs.readFileSync(path.join(dist, 'pps_vm.wasm'));
// ページはいつも std.pico と board.pico を一緒にコンパイルする
const LIBS = [{ name: 'std.pico', src: stdSrc }, { name: 'board.pico', src: boardSrc }];
// ページの VM のネイティブ：std.pico・board.pico と、数学の std/math_libm.pico（JavaScript の Math）、入力の std/io.pico
const mathLibmSrc = fs.readFileSync(path.join(root, 'std', 'math_libm.pico'), 'utf8');
const ioSrc = fs.readFileSync(path.join(root, 'std', 'io.pico'), 'utf8');
const gpioSrc = fs.readFileSync(path.join(root, 'std', 'gpio.pico'), 'utf8');
const eventSrc = fs.readFileSync(path.join(root, 'std', 'event.pico'), 'utf8');
const BOARD_NATIVES = new Set([...(stdSrc + boardSrc + mathLibmSrc + ioSrc + gpioSrc + eventSrc).matchAll(/^extern fn (\w+)/gm)].map((m) => m[1]));

// ボード：出力を集め、LED を覚え、ボタンは buttons の値、read_byte は input（文字列）を 1 バイトずつ返す
function makeBoard(input = '') {
    const b = { text: '', leds: Array(8).fill(false), buttons: [false, false], t0: performance.now() };
    const inBytes = new TextEncoder().encode(input);
    let inPos = 0;
    b.readByte = () => (inPos < inBytes.length ? inBytes[inPos++] : -1);
    b.micros = () => Math.floor((performance.now() - b.t0) * 1000);
    b.write = (s) => {
        b.text += s;
    };
    // 出力の行（最後の改行の後ろが空なら数えない）
    Object.defineProperty(b, 'out', {
        get() {
            const l = b.text.split('\n');
            if (l[l.length - 1] === '') l.pop();
            return l;
        },
    });
    b.millis = () => Math.floor(performance.now() - b.t0);
    b.led = (n, on) => {
        if (n < 8) b.leds[n] = on;
    };
    b.button = (n) => !!b.buttons[n];
    b.ledState = (n) => !!b.leds[n];
    b.delay = (ms) => {
        const end = performance.now() + ms;
        while (performance.now() < end);
    };
    return b;
}

function directives(src, key) {
    return [...src.matchAll(new RegExp(`^// ${key}: ?(.*)$`, 'gm'))].map((m) => m[1].trimEnd());
}

let checked = 0;

// ---- tests/e2e ----
const e2eDir = path.join(root, 'tests', 'e2e');
let e2eRun = 0;
for (const name of fs.readdirSync(e2eDir).filter((f) => f.endsWith('.pico')).sort()) {
    const src = fs.readFileSync(path.join(e2eDir, name), 'utf8');
    const reqs = directives(src, 'requires').filter((r) => r !== 'f32' && r !== 'libm'); // ページの VM は f32 と数学のネイティブあり
    if (reqs.length || ['args', 'load'].some((k) => directives(src, k).length)) continue;
    // // with: の std/std.pico はページの std.pico と board.pico に置き換える（std_f32.pico の write_f32・fmt_f32 はボードにある）
    const files = [{ name, src }];
    let usesStd = false;
    for (const w of directives(src, 'with')) {
        if (w.endsWith('std/std.pico')) usesStd = true;
        else if (!w.endsWith('std/std_f32.pico')) files.push({ name: w, src: fs.readFileSync(path.join(e2eDir, w), 'utf8') });
    }
    if (usesStd) files.push(...LIBS);
    const externs = files.flatMap((f) => [...f.src.matchAll(/^\s*extern fn (\w+)/gm)].map((m) => m[1]));
    if (externs.some((e) => !BOARD_NATIVES.has(e))) continue;

    const r = compiler.compile(files);
    assert.ok(r.ok, `${name}: ${JSON.stringify(r.error)}`);
    const stdin = directives(src, 'stdin');
    const board = makeBoard(stdin.map((l) => l.replaceAll('\\r', '\r') + '\n').join(''));
    const vm = await loadVM(vmBytes, board);
    const ppd = parsePpd(r.ppd);
    let st = vm.load(r.ppb);
    if (st === 'OK') {
        const f = vm.find('main');
        assert.ok(f >= 0, `${name}: no main`);
        st = vm.call(f);
    }
    assert.deepEqual(board.out, directives(src, 'expect'), `${name}: output`);
    const wantTrap = directives(src, 'trap')[0] ?? 'OK';
    assert.equal(st, wantTrap, `${name}: status`);
    const where = directives(src, 'where');
    if (where.length) {
        assert.deepEqual(describeTrap(st, vm.trap(), ppd).slice(1).map((l) => l.trim()), where, `${name}: where`);
    }
    e2eRun++;
}
assert.ok(e2eRun >= 15, `only ${e2eRun} e2e tests ran`);
checked += e2eRun;

// ---- docs/language.md の例 ----
function picoBlocks(md) {
    const blocks = [];
    let cur = null;
    for (const line of md.split('\n')) {
        if (cur === null && line.trimEnd() === '```pico') cur = [];
        else if (cur !== null && line.trimEnd() === '```') {
            blocks.push(cur.join('\n'));
            cur = null;
        } else if (cur !== null) cur.push(line);
    }
    return blocks;
}
const guide = picoBlocks(fs.readFileSync(path.join(root, 'docs', 'language.md'), 'utf8'));
let guideRun = 0;
for (const [i, src] of guide.entries()) {
    // `// with: std/math.pico` などの行がある例は、その標準のライブラリも渡す（ページの app.js と同じ）
    const extra = ['math.pico', 'math_f32.pico', 'math_libm.pico', 'str.pico', 'bits.pico', 'crc.pico', 'time.pico', 'io.pico', 'gpio.pico', 'i2c.pico', 'spi.pico', 'uart.pico', 'adc.pico', 'pwm.pico', 'hal.pico', 'event.pico', 'collections.pico']
        .filter((n) => directives(src, 'with').some((w) => w.split('/').pop() === n))
        .map((n) => ({ name: n, src: fs.readFileSync(path.join(root, 'std', n), 'utf8') }));
    const r = compiler.compile([{ name: 'example.pico', src }, ...LIBS, ...extra]);
    assert.ok(r.ok, `docs/language.md example ${i + 1}: ${JSON.stringify(r.error)}`);
    const externs = [src, ...extra.map((x) => x.src)].flatMap((t) => [...t.matchAll(/^\s*extern fn (\w+)/gm)].map((m) => m[1]));
    if (externs.some((e) => !BOARD_NATIVES.has(e))) continue; // ボードにないネイティブの例（i2c_write など）
    const board = makeBoard();
    const vm = await loadVM(vmBytes, board);
    let st = vm.load(r.ppb);
    const f = vm.find('main');
    if (st === 'OK' && f >= 0) st = vm.call(f);
    if (!/trap|assert|\[5\]/.test(src)) assert.equal(st, 'OK', `docs/language.md example ${i + 1}: ${st}`);
    guideRun++;
}
assert.ok(guideRun >= 8, `only ${guideRun} guide examples ran`);
checked += guideRun;

// ---- ページの例 ----
for (const ex of EXAMPLES) {
    const extra = ['io.pico', 'time.pico', 'str.pico', 'gpio.pico', 'hal.pico', 'event.pico']
        .filter((n) => directives(ex.src, 'with').some((w) => w.split('/').pop() === n))
        .map((n) => ({ name: n, src: fs.readFileSync(path.join(root, 'std', n), 'utf8') }));
    const r = compiler.compile([{ name: 'main.pico', src: ex.src }, ...LIBS, ...extra]);
    assert.ok(r.ok, `example '${ex.name}': ${JSON.stringify(r.error)}`);
    const board = makeBoard(ex.input ?? '');
    const vm = await loadVM(vmBytes, board);
    assert.equal(vm.load(r.ppb), 'OK', ex.name);
    const main = vm.find('main');
    const tick = vm.find('tick');
    assert.ok(main >= 0 || tick >= 0, `example '${ex.name}': no main or tick`);
    let st = main >= 0 ? vm.call(main) : 'OK';
    if (ex.events) {
        // main の後は、イベントのループ（worker.js と同じ）：タイマーのハンドラと、ボタンの変化のハンドラが呼ばれる
        assert.ok(vm.eventActive(), `example '${ex.name}': no events registered`);
        let pressed = false;
        const t0 = performance.now();
        while (st === 'OK' && performance.now() - t0 < 1500 && !(board.leds[0] && board.leds[1])) {
            if (performance.now() - t0 > 400 && !pressed) {
                pressed = true;
                board.buttons[0] = true;
                vm.eventGpio(8, true);
            }
            const r = vm.eventStep();
            st = r.status;
            if (r.state === 'idle') await new Promise((res) => setTimeout(res, Math.max(r.wait, 1)));
        }
        assert.ok(board.leds[1], `example '${ex.name}': button did not toggle LEDs`);
    }
    for (let k = 0; st === 'OK' && tick >= 0 && k < 50; k++) {
        if (k === 20) board.buttons[0] = true;
        st = vm.call(tick);
    }
    assert.equal(st, ex.trap ?? 'OK', `example '${ex.name}': ${st} ${board.out.join('|')}`);
    if (ex.expect) assert.deepEqual(board.out.slice(0, ex.expect.length), ex.expect, `example '${ex.name}': output`);
    if (ex.leds) assert.ok(board.leds.some((x) => x), `example '${ex.name}': no LED turned on`);
    checked++;
}

// ---- tests/e2e のイベントのテスト（std/event.pico）を、イベントのループ（worker.js と同じ手順）で ----
{
    for (const name of ['event_timer.pico']) {
        const src = fs.readFileSync(path.join(e2eDir, name), 'utf8');
        const files = [{ name, src }, ...LIBS, { name: 'event.pico', src: eventSrc }];
        const r = compiler.compile(files);
        assert.ok(r.ok, `${name}: ${JSON.stringify(r.error)}`);
        const board = makeBoard();
        const vm = await loadVM(vmBytes, board);
        assert.equal(vm.load(r.ppb), 'OK');
        assert.equal(vm.call(vm.find('main')), 'OK');
        for (let k = 0; k < 10000; k++) {
            const s = vm.eventStep();
            assert.equal(s.status, 'OK', `${name}: ${s.status}`);
            if (s.state === 'done') break;
            if (s.state === 'idle') await new Promise((res) => setTimeout(res, Math.max(s.wait, 1)));
        }
        assert.deepEqual(board.out, directives(src, 'expect'), `${name}: output`);
        checked++;
    }
}

// ---- コンパイルエラーの位置とトラップの表示 ----
{
    const r = compiler.compile([{ name: 'main.pico', src: 'export fn main() {\n    led_set(9, 1)\n}\n' }, ...LIBS]);
    assert.equal(r.ok, false);
    assert.equal(r.error.file, 'main.pico');
    assert.equal(r.error.line, 2);
    assert.match(r.error.message, /mismatched types|expected bool/);
    // 複数のエラー（DESIGN.md §5）：配列で見つけた順。エラーになった変数を使う文のエラーは重ねて出さない
    const m = compiler.compile([
        { name: 'main.pico', src: 'export fn main() {\n    var x: bool = 1\n    var y = x + 1\n    led_set(true, 1)\n}\n' },
        ...LIBS,
    ]);
    assert.equal(m.ok, false);
    assert.deepEqual(m.errors.map((e) => [e.file, e.line]), [['main.pico', 2], ['main.pico', 4]]);
    assert.deepEqual(m.error, m.errors[0]);
    const t = compiler.compile([
        { name: 'main.pico', src: 'var a: [u8; 2]\n\nfn f(i: u8) -> u8 {\n    return a[i]\n}\n\nexport fn main() {\n    println(f(3))\n}\n' },
        ...LIBS,
    ]);
    assert.ok(t.ok);
    const board = makeBoard();
    const vm = await loadVM(vmBytes, board);
    assert.equal(vm.load(t.ppb), 'OK');
    const st = vm.call(vm.find('main'));
    assert.deepEqual(describeTrap(st, vm.trap(), parsePpd(t.ppd)).slice(1), [
        '  at f (main.pico:4:5)',
        '  called from main (main.pico:8:5)',
    ]);
    assert.equal(vm.find('nope'), -1);
    checked += 2;
}

console.log(`playground ok (${checked} checks: ${e2eRun} e2e, ${guideRun} guide examples, ${EXAMPLES.length} page examples)`);
