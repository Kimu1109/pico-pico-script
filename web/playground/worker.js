// worker.js — プレイグラウンドでスクリプトを動かす Web Worker（DESIGN.md §5.2）。
// 無限ループでもページが固まらないよう、VM はここで動かす。止めるときはページが Worker ごと terminate する。
//
// ページ → Worker：{type:'run', ppb, ppd, input} / {type:'button', n, down} / {type:'input', text}
//   input・text は入力欄の行（改行付き）。read_byte が 1 バイトずつ返す。VM が main や delay_ms で動いているあいだは
//   メッセージを受け取れないので、届くのは tick の合間（実行前に書いた行は run と一緒に渡る）
// Worker → ページ：{type:'out', lines} / {type:'led', n, on} / {type:'state', state: 'main'|'tick'|'done'}
//                 / {type:'trap', lines} / {type:'error', text}
import { loadVM, parsePpd, describeTrap } from './pps.js';

const TICK_MS = 10;
const buttons = [false, false];
const leds = Array(8).fill(false); // gpio_read で LED のピンを読むとき
const enc = new TextEncoder();
let input = new Uint8Array(0); // まだ読まれていない入力
let inPos = 0;
function addInput(text) {
    const b = enc.encode(text);
    const rest = input.subarray(inPos);
    input = new Uint8Array(rest.length + b.length);
    input.set(rest);
    input.set(b, rest.length);
    inPos = 0;
}
let pending = [];
let partial = ''; // 改行がまだ来ていない行
let t0 = performance.now();

// done：最後なので、改行のない行も出す
function flush(done = false) {
    if (done && partial) {
        pending.push(partial);
        partial = '';
    }
    if (pending.length) {
        postMessage({ type: 'out', lines: pending });
        pending = [];
    }
}
setInterval(flush, 50);

const board = {
    write: (s) => {
        const lines = (partial + s).split('\n');
        partial = lines.pop();
        pending.push(...lines);
        if (pending.length >= 200) flush();
    },
    millis: () => Math.floor(performance.now() - t0),
    micros: () => Math.floor((performance.now() - t0) * 1000),
    readByte: () => (inPos < input.length ? input[inPos++] : -1),
    led: (n, on) => {
        if (n < 8) {
            leds[n] = on;
            postMessage({ type: 'led', n, on });
        }
    },
    ledState: (n) => !!leds[n],
    button: (n) => !!buttons[n],
    delay: (ms) => {
        flush();
        const end = performance.now() + Math.min(ms, 60000);
        while (performance.now() < end);
    },
};

function stopped(status, vm, ppd) {
    flush(true);
    postMessage({ type: 'trap', lines: describeTrap(status, vm.trap(), ppd) });
}

async function run(ppb, ppdText) {
    const bytes = await (await fetch('pps_vm.wasm')).arrayBuffer();
    const vm = await loadVM(bytes, board);
    const ppd = parsePpd(ppdText);
    t0 = performance.now();
    const st = vm.load(ppb);
    if (st !== 'OK') return stopped(st, vm, ppd);
    const main = vm.find('main');
    const tick = vm.find('tick');
    if (main < 0 && tick < 0) {
        postMessage({ type: 'error', text: 'export fn main も export fn tick もありません' });
        return;
    }
    if (main >= 0) {
        postMessage({ type: 'state', state: 'main' });
        const r = vm.call(main);
        if (r !== 'OK') return stopped(r, vm, ppd);
    }
    if (tick < 0) {
        flush(true);
        postMessage({ type: 'state', state: 'done' });
        return;
    }
    postMessage({ type: 'state', state: 'tick' });
    const loop = () => {
        const r = vm.call(tick);
        if (r !== 'OK') return stopped(r, vm, ppd);
        setTimeout(loop, TICK_MS);
    };
    loop();
}

onmessage = (e) => {
    const m = e.data;
    if (m.type === 'run') {
        if (m.input) addInput(m.input);
        run(m.ppb, m.ppd).catch((err) => postMessage({ type: 'error', text: String(err) }));
    } else if (m.type === 'button') {
        buttons[m.n] = m.down;
    } else if (m.type === 'input') {
        addInput(m.text);
    }
};
