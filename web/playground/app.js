// app.js — プレイグラウンドのページ（DESIGN.md §5.2）
// - 入力のたびに wasm のコンパイラでコンパイルし、エラーの行に印を付ける（std.pico・board.pico といつも一緒に。
//   `// with: std/math.pico` などと書いた標準のライブラリ（math・math_f32・math_libm・str・bits・crc・time・io・gpio・hal の .pico）も渡す）
// - 実行は Web Worker（worker.js）。停止は Worker ごと terminate
// - ソースは localStorage に保存し、「共有」で URL（#code=…）にする
import { loadCompiler } from './pps.js';
import { EXAMPLES } from './examples.js';
import { Editor } from './editor.js';

const $ = (id) => document.getElementById(id);
const STORE_KEY = 'pps-playground-src';

const ui = {
    status: $('status'),
    run: $('run'),
    stop: $('stop'),
    share: $('share'),
    examples: $('examples'),
    out: $('tab-out'),
    dis: $('tab-dis'),
    board: $('tab-board'),
    runstate: $('runstate'),
    inform: $('inform'),
    input: $('input'),
    leds: $('leds'),
};

let compiler = null;
let boardSrc = '';
let stdSrc = '';
// `// with:` で選べる標準のライブラリ（名前 → ソース）。math_libm.pico のネイティブは JavaScript の Math（pps.js）
const MATH_LIBS = ['math.pico', 'math_f32.pico', 'math_libm.pico', 'str.pico', 'bits.pico', 'crc.pico', 'time.pico', 'io.pico', 'gpio.pico', 'hal.pico', 'event.pico', 'collections.pico'];
const mathSrc = {};

// ソースの `// with: …/NAME` のうち、ページにある標準のライブラリ
function withLibs(src) {
    const names = [...src.matchAll(/^\s*\/\/\s*with:\s*(\S+)/gm)].map((m) => m[1].split('/').pop());
    return MATH_LIBS.filter((n) => names.includes(n) && mathSrc[n] !== undefined).map((n) => ({ name: n, src: mathSrc[n] }));
}
let last = null; // 最後のコンパイルの結果
let worker = null;
let pendingInput = ''; // 実行前に入力欄で送った行（次の run と一緒に渡す）
let timer = 0;

// ---- LED ----
const leds = [];
for (let i = 0; i < 8; i++) {
    const d = document.createElement('div');
    d.className = 'led';
    d.innerHTML = `<i></i>${i}`;
    ui.leds.appendChild(d);
    leds.push(d);
}
function setLed(n, on) {
    leds[n]?.classList.toggle('on', on);
}
function clearLeds() {
    leds.forEach((d) => d.classList.remove('on'));
}

// ---- 出力 ----
function print(text, cls) {
    const atBottom = ui.out.scrollTop + ui.out.clientHeight >= ui.out.scrollHeight - 4;
    const span = document.createElement('span');
    if (cls) span.className = cls;
    span.textContent = text + '\n';
    ui.out.appendChild(span);
    // 出力が多すぎるときは古いものから捨てる
    while (ui.out.childNodes.length > 5000) ui.out.removeChild(ui.out.firstChild);
    if (atBottom) ui.out.scrollTop = ui.out.scrollHeight;
    return span;
}

/** 「main.pico:4:5」のような位置をクリックできる行にする */
function printWhere(text, cls) {
    const span = print(text, cls);
    const m = /main\.pico:(\d+):(\d+)/.exec(text);
    if (m) {
        span.classList.add('out-err');
        span.title = 'クリックでその行へ';
        span.addEventListener('click', () => editor.goto(Number(m[1]), Number(m[2])));
    }
}

function setRunState(text, cls) {
    ui.runstate.textContent = text;
    ui.runstate.className = 'runstate' + (cls ? ' ' + cls : '');
}

// ---- コンパイル ----
// task（docs/language.md §14）は、ホストが pps_task_run で動かす関数。ここでは main しか呼ばないので、動かせないことを知らせる
const TASK_RE = /^\s*(?:export\s+)?task\s+[A-Za-z_]/m;
const TASK_NOTE = 'このプレイグラウンドは task を動かせません（main だけを呼びます）';

function compileNow() {
    if (!compiler) return null;
    const t = performance.now();
    const r = compiler.compile([
        { name: 'main.pico', src: editor.value },
        { name: 'std.pico', src: stdSrc },
        { name: 'board.pico', src: boardSrc },
        ...withLibs(editor.value),
    ]);
    const ms = (performance.now() - t).toFixed(1);
    last = r;
    if (r.ok) {
        const hasTask = TASK_RE.test(editor.value);
        ui.status.textContent = `OK：${r.size} バイト（${ms} ms）` + (hasTask ? `　※${TASK_NOTE}` : '');
        ui.status.className = 'status ok';
        ui.status.title = hasTask ? TASK_NOTE : '';
        ui.dis.textContent = r.disasm;
        editor.markErrors([]);
    } else {
        // エラーは複数（DESIGN.md §5）。状態の行には最初のものと数を出し、すべての行に印を付ける
        const e = r.error;
        const more = r.errors.length > 1 ? `（ほか ${r.errors.length - 1} 件）` : '';
        ui.status.textContent = `${e.file}:${e.line}:${e.col}: ${e.message}${more}`;
        ui.status.className = 'status err';
        ui.status.title = 'クリックで最初のエラーの行へ';
        editor.markErrors(r.errors.filter((x) => x.file === 'main.pico').map((x) => x.line));
    }
    return r;
}

function scheduleCompile() {
    clearTimeout(timer);
    timer = setTimeout(compileNow, 250);
}

// ---- 実行 ----
function stop(reason) {
    if (worker) {
        worker.terminate();
        worker = null;
        if (reason) print(reason, 'out-sys');
    }
    ui.run.disabled = !compiler;
    ui.stop.disabled = true;
    if (ui.runstate.classList.contains('running')) setRunState('停止中');
}

function run() {
    clearTimeout(timer);
    const r = compileNow();
    if (!r) return;
    stop();
    ui.out.textContent = '';
    clearLeds();
    showTab('out');
    if (!r.ok) {
        for (const e of r.errors) printWhere(`${e.file}:${e.line}:${e.col}: error: ${e.message}`, 'out-trap');
        return;
    }
    if (TASK_RE.test(editor.value)) print(`— ${TASK_NOTE}`, 'out-sys');
    worker = new Worker('worker.js', { type: 'module' });
    worker.onmessage = (ev) => {
        const m = ev.data;
        if (m.type === 'out') m.lines.forEach((l) => print(l));
        else if (m.type === 'led') setLed(m.n, m.on);
        else if (m.type === 'state') {
            if (m.state === 'tick') setRunState('実行中（tick）', 'running');
            else if (m.state === 'main') setRunState('実行中（main）', 'running');
            else {
                print('— 終わりました（main から戻った）', 'out-sys');
                setRunState('終了');
                stop();
            }
        } else if (m.type === 'trap') {
            m.lines.forEach((l, i) => printWhere(l, i === 0 ? 'out-trap' : 'out-trap'));
            setRunState('トラップ', 'trap');
            stop();
        } else if (m.type === 'error') {
            print(m.text, 'out-trap');
            stop();
        }
    };
    worker.onerror = (e) => {
        print(`worker: ${e.message}`, 'out-trap');
        stop();
    };
    ui.run.disabled = false;
    ui.stop.disabled = false;
    setRunState('実行中', 'running');
    pressed.forEach((down, n) => worker.postMessage({ type: 'button', n, down }));
    worker.postMessage({ type: 'run', ppb: r.ppb, ppd: r.ppd, input: pendingInput });
    pendingInput = '';
}

// ---- 入力欄（std/io.pico の read_byte が読む）。実行していなければ、次の実行に渡す ----
ui.inform.addEventListener('submit', (e) => {
    e.preventDefault();
    const line = ui.input.value;
    ui.input.value = '';
    print(`> ${line}`, 'out-sys');
    if (worker) worker.postMessage({ type: 'input', text: line + '\n' });
    else pendingInput += line + '\n';
});

// ---- ボタン（マウス・タッチ・キーボードの 0 と 1） ----
const pressed = [false, false];
function press(n, down) {
    if (pressed[n] === down) return;
    pressed[n] = down;
    document.querySelector(`.hwbtn[data-n="${n}"]`).classList.toggle('down', down);
    worker?.postMessage({ type: 'button', n, down });
}
document.querySelectorAll('.hwbtn').forEach((b) => {
    const n = Number(b.dataset.n);
    b.addEventListener('pointerdown', (e) => {
        b.setPointerCapture(e.pointerId);
        press(n, true);
    });
    b.addEventListener('pointerup', () => press(n, false));
    b.addEventListener('pointercancel', () => press(n, false));
});
document.addEventListener('keydown', (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
        e.preventDefault();
        run();
    } else if (e.key === 'Escape' && worker) {
        stop('— 停止しました');
    } else if ((e.key === '0' || e.key === '1') && document.activeElement !== editor.ta && !e.repeat) {
        press(Number(e.key), true);
    }
});
document.addEventListener('keyup', (e) => {
    if (e.key === '0' || e.key === '1') press(Number(e.key), false);
});

// ---- タブ ----
function showTab(name) {
    document.querySelectorAll('.tabs button').forEach((b) => b.classList.toggle('active', b.dataset.tab === name));
    document.querySelectorAll('.pane').forEach((p) => p.classList.toggle('active', p.id === `tab-${name}`));
}
document.querySelectorAll('.tabs button').forEach((b) => b.addEventListener('click', () => showTab(b.dataset.tab)));

// ---- 共有（URL の #code= に UTF-8 の base64url）----
function encodeSrc(s) {
    const b = new TextEncoder().encode(s);
    let bin = '';
    b.forEach((x) => (bin += String.fromCharCode(x)));
    return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}
function decodeSrc(s) {
    const bin = atob(s.replace(/-/g, '+').replace(/_/g, '/'));
    return new TextDecoder().decode(Uint8Array.from(bin, (c) => c.charCodeAt(0)));
}
ui.share.addEventListener('click', async () => {
    const url = `${location.origin}${location.pathname}#code=${encodeSrc(editor.value)}`;
    history.replaceState(null, '', url);
    try {
        await navigator.clipboard.writeText(url);
        ui.share.textContent = 'コピーしました';
    } catch {
        ui.share.textContent = 'URL を更新しました';
    }
    setTimeout(() => (ui.share.textContent = '共有'), 1500);
});

// ---- 例 ----
EXAMPLES.forEach((ex, i) => {
    const o = document.createElement('option');
    o.value = String(i);
    o.textContent = ex.name;
    ui.examples.appendChild(o);
});
ui.examples.addEventListener('change', () => {
    stop();
    editor.value = EXAMPLES[Number(ui.examples.value)].src;
    history.replaceState(null, '', location.pathname);
    compileNow();
});

ui.status.addEventListener('click', () => {
    if (last && !last.ok && last.error.file === 'main.pico') editor.goto(last.error.line, last.error.col);
});
ui.run.addEventListener('click', run);
ui.stop.addEventListener('click', () => stop('— 停止しました'));

// ---- 起動 ----
const editor = new Editor($('editor'), (src) => {
    try {
        localStorage.setItem(STORE_KEY, src);
    } catch {
        /* 保存できなくてもよい */
    }
    scheduleCompile();
});

function initialSource() {
    const m = /#code=([A-Za-z0-9_-]+)/.exec(location.hash);
    if (m) {
        try {
            return decodeSrc(m[1]);
        } catch {
            /* 壊れた URL は無視する */
        }
    }
    try {
        const s = localStorage.getItem(STORE_KEY);
        if (s) return s;
    } catch {
        /* ignore */
    }
    return EXAMPLES[0].src;
}

editor.value = initialSource();
ui.run.disabled = true;
try {
    const [wasm, board, std, ...math] = await Promise.all([
        fetch('ppsc.wasm').then((r) => r.arrayBuffer()),
        fetch('board.pico').then((r) => r.text()),
        fetch('std.pico').then((r) => r.text()),
        ...MATH_LIBS.map((n) => fetch(n).then((r) => r.text())),
    ]);
    MATH_LIBS.forEach((n, i) => (mathSrc[n] = math[i]));
    boardSrc = board;
    stdSrc = std;
    ui.board.textContent = `${board}\n// ---- std.pico ----\n${std}`;
    compiler = await loadCompiler(wasm);
    ui.run.disabled = false;
    compileNow();
} catch (e) {
    ui.status.textContent = `読み込めません：${e}`;
    ui.status.className = 'status err';
}
