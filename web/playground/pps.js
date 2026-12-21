// pps.js — wasm のコンパイラ（ppsc.wasm）と VM（pps_vm.wasm）を JavaScript から使う（DESIGN.md §5.2）。
// ブラウザ（worker.js）と Node（web/test/playground.test.mjs）の両方から使う ES モジュール。

const enc = new TextEncoder();
const dec = new TextDecoder();

// pps_status（vm/include/pps_opcodes.h）の名前
export const STATUS = ['OK', 'TRAP', 'DIV0', 'MEM', 'BOUNDS', 'OOM', 'STACK', 'BADMOD', 'STOPPED'];
export const NO_PC = 0xffffffff;

/** ppsc.wasm を読み、compile(files) を返す。files は [{name, src}] */
export async function loadCompiler(bytes) {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    const x = instance.exports;
    return {
        compile(files) {
            const input = enc.encode(JSON.stringify({ files }));
            const p = x.alloc(input.length);
            new Uint8Array(x.memory.buffer, p, input.length).set(input);
            const n = x.compile(p, input.length);
            x.dealloc(p, input.length);
            const out = JSON.parse(dec.decode(new Uint8Array(x.memory.buffer, x.result_ptr(), n)));
            if (out.ok) {
                out.ppb = Uint8Array.from(atob(out.ppb), (c) => c.charCodeAt(0));
            }
            return out;
        },
    };
}

/** f32 を C の printf("%g") と同じ形にする（有効数字 6 桁、末尾の 0 は消す） */
export function formatG(x) {
    if (Number.isNaN(x)) return 'nan';
    if (!Number.isFinite(x)) return x < 0 ? '-inf' : 'inf';
    if (x === 0) return Object.is(x, -0) ? '-0' : '0';
    const [m, e] = x.toExponential(5).split('e');
    const exp = parseInt(e, 10);
    const trim = (s) => (s.includes('.') ? s.replace(/0+$/, '').replace(/\.$/, '') : s);
    if (exp < -4 || exp >= 6) {
        return `${trim(m)}e${exp < 0 ? '-' : '+'}${String(Math.abs(exp)).padStart(2, '0')}`;
    }
    return trim(x.toFixed(5 - exp));
}

// 数学のネイティブ（std/math_libm.pico、web/vm/include/math.h）：double で計算して float に丸める。
// C の float 版と違うところ（roundf の半分、powf の 1 と ±1、ldexpf の大きな n）は合わせる
const f = Math.fround;
const MATH_IMPORTS = {
    sqrtf: (x) => f(Math.sqrt(x)), cbrtf: (x) => f(Math.cbrt(x)), hypotf: (x, y) => f(Math.hypot(x, y)),
    floorf: Math.floor, ceilf: Math.ceil, truncf: Math.trunc,
    roundf: (x) => (Number.isFinite(x) ? Math.sign(x) * Math.floor(Math.abs(x) + 0.5) : x),  // 半分は 0 から遠い方
    fmodf: (x, y) => x % y,                                         // JavaScript の % は誤差なしの fmod
    ldexpf: (x, n) => f(x * 2 ** Math.max(-400, Math.min(400, n))), // float × 2^±400 は double に収まる
    expf: (x) => f(Math.exp(x)), expm1f: (x) => f(Math.expm1(x)), exp2f: (x) => f(2 ** x),
    logf: (x) => f(Math.log(x)), log1pf: (x) => f(Math.log1p(x)), log2f: (x) => f(Math.log2(x)), log10f: (x) => f(Math.log10(x)),
    powf: (x, y) => (x === 1 || (x === -1 && (y === Infinity || y === -Infinity)) ? 1 : f(x ** y)),
    sinf: (x) => f(Math.sin(x)), cosf: (x) => f(Math.cos(x)), tanf: (x) => f(Math.tan(x)),
    asinf: (x) => f(Math.asin(x)), acosf: (x) => f(Math.acos(x)), atanf: (x) => f(Math.atan(x)), atan2f: (y, x) => f(Math.atan2(y, x)),
    sinhf: (x) => f(Math.sinh(x)), coshf: (x) => f(Math.cosh(x)), tanhf: (x) => f(Math.tanh(x)),
};

/**
 * pps_vm.wasm を読む。board はネイティブ関数の中身：
 *   { write(text)（改行しない）, millis() -> number, micros() -> number, led(n, on), button(n) -> bool, delay(ms),
 *     readByte() -> number（入力の 1 バイト、なければ -1） }
 */
export async function loadVM(bytes, board) {
    let mem = null;
    // str はポインタと長さ（NUL 終端はない）
    const str = (p, n) => dec.decode(new Uint8Array(mem.buffer, p, n >>> 0));
    const imports = {
        board: {
            write_str: (p, n) => board.write(str(p, n)),
            write_f32: (v) => board.write(formatG(v)),
            // format の f32（桁数の指定なし）：buf[p..] に書き、次の位置を返す。入りきらない分は捨てる
            fmt_f32: (buf, len, p, v) => {
                len >>>= 0;
                if (p < 0 || p >= len) return p;
                const b = enc.encode(formatG(v));
                const n = Math.min(b.length, len - p);
                new Uint8Array(mem.buffer, buf + p, n).set(b.subarray(0, n));
                return p + n;
            },
            millis: () => board.millis() >>> 0,
            micros: () => board.micros() >>> 0,
            read_byte: () => board.readByte() | 0,
            // std/gpio.pico：ピン 0〜7 は LED、8・9 はボタン（それ以外は書いても何もせず、読むと false）
            gpio_mode: () => {},
            gpio_write: (pin, on) => {
                if (pin < 8) board.led(pin, !!on);
            },
            gpio_read: (pin) => (pin < 8 ? (board.ledState?.(pin) ? 1 : 0) : pin < 10 ? (board.button(pin - 8) ? 1 : 0) : 0),
            led_set: (n, on) => board.led(n, !!on),
            button_read: (n) => (board.button(n) ? 1 : 0),
            delay_ms: (ms) => board.delay(ms >>> 0),
        },
    };
    const { instance } = await WebAssembly.instantiate(bytes, { ...imports, math: MATH_IMPORTS });
    const x = instance.exports;
    mem = x.memory;
    return {
        /** モジュールをロードして __init を実行する。戻り値は状態の名前 */
        load(ppb) {
            if (ppb.length > x.web_module_max()) return 'BADMOD';
            new Uint8Array(mem.buffer, x.web_module_buf(), ppb.length).set(ppb);
            return STATUS[x.web_load(ppb.length)] ?? '?';
        },
        /** export fn の番号（なければ -1） */
        find(name) {
            const b = enc.encode(name + '\0');
            if (b.length > x.web_name_max()) return -1;
            new Uint8Array(mem.buffer, x.web_name_buf(), b.length).set(b);
            return x.web_find();
        },
        call(func) {
            return STATUS[x.web_call(func)] ?? '?';
        },
        /** main が戻った後に、登録したイベントのハンドラ（std/event.pico）が残っているか */
        eventActive() {
            return x.web_event_active() > 0;
        },
        /**
         * イベントのループの 1 回分（待たずに戻る）。{status, state: 'ran'|'idle'|'done', wait（idle のとき待つ ms）, inHandler}
         * ran のときはすぐもう 1 回、idle は wait ms 後に呼ぶ
         */
        eventStep() {
            const st = STATUS[x.web_event_step()] ?? '?';
            return { status: st, state: ['ran', 'idle', 'done'][x.web_event_state()], wait: x.web_event_wait(), inHandler: !!x.web_event_in_handler() };
        },
        /** 画面のボタン（ピン 8・9）が変わった */
        eventGpio(pin, level) {
            x.web_event_gpio(pin, level ? 1 : 0);
        },
        /** 直近のトラップ：{pc, arg, callers: [pc...]}（callers は近い順） */
        trap() {
            const callers = [];
            const depth = x.web_trap_depth();
            for (let lv = 1; lv < depth; lv++) {
                const pc = x.web_trap_caller_pc(lv) >>> 0;
                if (pc === NO_PC) break;
                callers.push(pc);
            }
            return { pc: x.web_trap_pc() >>> 0, arg: x.web_trap_arg(), callers };
        },
    };
}

/** .ppd（spec/debug.md）を読み、pc → "関数 (ファイル:行:列)" を引けるようにする */
export function parsePpd(text) {
    const files = [];
    const funcs = [];
    const lines = [];
    for (const l of text.split('\n')) {
        const w = l.split(' ');
        if (w[0] === 'file') files[Number(w[1])] = w.slice(2).join(' ');
        else if (w[0] === 'func') funcs.push({ pc: parseInt(w[2], 16), name: w.slice(3).join(' ') });
        else if (w[0] === 'line') lines.push({ pc: parseInt(w[1], 16), file: Number(w[2]), line: Number(w[3]), col: Number(w[4]) });
    }
    const last = (arr, pc) => {
        let r = null;
        for (const e of arr) if (e.pc <= pc) r = e;
        return r;
    };
    return {
        files,
        /** pc の場所：{func, file, line, col}（分からなければ null の項目） */
        lookup(pc) {
            const f = last(funcs, pc);
            const l = last(lines, pc);
            return {
                func: f ? f.name : null,
                file: l ? files[l.file] : null,
                line: l ? l.line : null,
                col: l ? l.col : null,
            };
        },
        describe(pc) {
            const w = this.lookup(pc);
            const where = w.file ? ` (${w.file}:${w.line}:${w.col})` : '';
            return (w.func ?? `pc=${pc}`) + where;
        },
    };
}

/** トラップの説明（pps_run と同じ形）：["trap: BOUNDS at pc=52", "  at get (a.pico:5:5)", "  called from ..."] */
export function describeTrap(status, trap, ppd) {
    const out = [`trap: ${status} at pc=${trap.pc}` + (status === 'TRAP' ? ` arg=${trap.arg}` : '')];
    if (ppd) {
        out.push(`  at ${ppd.describe(trap.pc)}`);
        for (const pc of trap.callers) out.push(`  called from ${ppd.describe(pc)}`);
    } else {
        for (const pc of trap.callers) out.push(`  called from pc=${pc}`);
    }
    return out;
}
