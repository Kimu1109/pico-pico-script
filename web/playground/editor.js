// editor.js — プレイグラウンドの軽いエディタ（DESIGN.md §5.2）：textarea に色付けした pre を重ね、行番号とエラーの行の印を付ける。
// 外部のライブラリは使わない。色付けの規則は VS Code の文法（editors/vscode/syntaxes/pico.tmLanguage.json）に合わせる。

const KEYWORDS = new Set(['if', 'else', 'while', 'loop', 'for', 'in', 'break', 'continue', 'return', 'match']);
const STORAGE = new Set(['fn', 'struct', 'enum', 'const', 'var', 'extern', 'export', 'mut', 'as']);
const TYPES = new Set(['bool', 'i8', 'u8', 'i16', 'u16', 'i32', 'u32', 'f32', 'str']);
const BUILTINS = new Set(['min', 'max', 'abs', 'assert', 'trap', 'f32_bits', 'f32_from_bits']);
const CONSTS = new Set(['true', 'false']);

const TOKEN = new RegExp(
    [
        String.raw`(?<comment>//.*|/\*[\s\S]*?(?:\*/|$))`,
        String.raw`(?<string>"(?:\\.|[^"\\\n])*"?)`,
        String.raw`(?<char>'(?:\\x[0-9A-Fa-f]{2}|\\.|[^'\\\n])')`,
        String.raw`(?<number>\b(?:0x[0-9A-Fa-f_]+|0b[01_]+|[0-9][0-9_]*(?:\.[0-9][0-9_]*(?:[eE][+-]?[0-9]+)?)?)\b)`,
        String.raw`(?<ident>[A-Za-z_][A-Za-z0-9_]*)`,
    ].join('|'),
    'g'
);

function esc(s) {
    return s.replace(/[&<>]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' })[c]);
}

/** ソースを色付けした HTML にする */
export function highlight(src) {
    let out = '';
    let last = 0;
    let prevWord = '';
    for (const m of src.matchAll(TOKEN)) {
        out += esc(src.slice(last, m.index));
        last = m.index + m[0].length;
        const g = m.groups;
        let cls = null;
        if (g.comment !== undefined) cls = /^\/\/\s*with:/.test(g.comment) ? 'directive' : 'comment';
        else if (g.string !== undefined) cls = 'string';
        else if (g.char !== undefined) cls = 'string';
        else if (g.number !== undefined) cls = 'number';
        else {
            const w = g.ident;
            if (KEYWORDS.has(w)) cls = 'keyword';
            else if (STORAGE.has(w)) cls = 'storage';
            else if (TYPES.has(w)) cls = 'type';
            else if (CONSTS.has(w)) cls = 'number';
            else if (prevWord === 'fn') cls = 'fn-name';
            else if (prevWord === 'struct' || prevWord === 'enum') cls = 'type-name';
            else if (BUILTINS.has(w) && /^\s*\(/.test(src.slice(last))) cls = 'builtin';
            else if (/^\s*\(/.test(src.slice(last))) cls = 'call';
            prevWord = w;
        }
        if (g.ident === undefined) prevWord = '';
        out += cls ? `<span class="t-${cls}">${esc(m[0])}</span>` : esc(m[0]);
    }
    return out + esc(src.slice(last));
}

/** textarea・色付けの pre・行番号を組にしたエディタ */
export class Editor {
    constructor(root, onChange) {
        this.root = root;
        this.onChange = onChange;
        /** エラーのある行（1 から） */
        this.errorLines = new Set();
        root.classList.add('editor');
        root.innerHTML =
            '<div class="gutter" aria-hidden="true"></div>' +
            '<div class="code"><pre class="hl" aria-hidden="true"></pre>' +
            '<textarea spellcheck="false" autocapitalize="off" autocomplete="off" aria-label="ソース"></textarea></div>';
        this.gutter = root.querySelector('.gutter');
        this.hl = root.querySelector('.hl');
        this.ta = root.querySelector('textarea');
        this.ta.addEventListener('input', () => this.changed());
        this.ta.addEventListener('scroll', () => this.sync());
        this.ta.addEventListener('keydown', (e) => this.key(e));
    }

    get value() {
        return this.ta.value;
    }

    set value(v) {
        this.ta.value = v;
        this.ta.scrollTop = 0;
        this.changed();
    }

    changed() {
        this.render();
        this.onChange(this.ta.value);
    }

    render() {
        const src = this.ta.value;
        // 末尾の改行の後ろの行も高さを持たせる
        this.hl.innerHTML = highlight(src) + '\n';
        const n = src.split('\n').length;
        let g = '';
        for (let i = 1; i <= n; i++) g += `<div class="${this.errorLines.has(i) ? 'err' : ''}">${i}</div>`;
        this.gutter.innerHTML = g;
        this.sync();
    }

    sync() {
        this.hl.style.transform = `translate(${-this.ta.scrollLeft}px, ${-this.ta.scrollTop}px)`;
        this.gutter.style.transform = `translateY(${-this.ta.scrollTop}px)`;
    }

    /** エラーの行の印（空の配列で消す） */
    markErrors(lines) {
        const s = new Set(lines);
        if (s.size !== this.errorLines.size || [...s].some((l) => !this.errorLines.has(l))) {
            this.errorLines = s;
            this.render();
        }
    }

    /** 行・列（1 から）にカーソルを置く */
    goto(line, col) {
        const lines = this.ta.value.split('\n');
        let p = 0;
        for (let i = 0; i < line - 1 && i < lines.length; i++) p += lines[i].length + 1;
        p += Math.max(0, col - 1);
        this.ta.focus();
        this.ta.setSelectionRange(p, p);
        const lh = parseFloat(getComputedStyle(this.ta).lineHeight) || 20;
        this.ta.scrollTop = Math.max(0, (line - 5) * lh);
    }

    key(e) {
        const ta = this.ta;
        const { selectionStart: s, selectionEnd: t, value: v } = ta;
        if (e.key === 'Tab' && !e.ctrlKey && !e.metaKey && !e.altKey) {
            e.preventDefault();
            const ls = v.lastIndexOf('\n', s - 1) + 1;
            if (e.shiftKey) {
                // 行頭の空白を最大 4 つ消す
                const m = /^ {1,4}/.exec(v.slice(ls));
                if (m) this.edit(ls, ls + m[0].length, '', Math.max(ls, s - m[0].length));
            } else if (s === t) {
                this.edit(s, t, '    ', s + 4);
            } else {
                // 選んだ行をまとめて字下げ
                const le = v.indexOf('\n', t - 1) === -1 ? v.length : v.indexOf('\n', t - 1);
                const block = v.slice(ls, le).replace(/^/gm, '    ');
                this.edit(ls, le, block, ls, ls + block.length);
            }
        } else if (e.key === 'Enter' && !e.isComposing) {
            // 前の行の字下げを引き継ぎ、{ の後なら 1 段深くする
            const ls = v.lastIndexOf('\n', s - 1) + 1;
            const indent = /^\s*/.exec(v.slice(ls, s))[0];
            const extra = /\{\s*$/.test(v.slice(ls, s)) ? '    ' : '';
            e.preventDefault();
            const ins = '\n' + indent + extra;
            this.edit(s, t, ins, s + ins.length);
        } else if (e.key === '}' && s === t) {
            // 空白だけの行で } を打ったら 1 段浅くする
            const ls = v.lastIndexOf('\n', s - 1) + 1;
            if (/^ {4,}$/.test(v.slice(ls, s))) {
                e.preventDefault();
                this.edit(s - 4, s, '}', s - 3);
            }
        }
    }

    /** [a, b) を text に置き換える（元に戻す操作が効くよう execCommand を優先する） */
    edit(a, b, text, selA, selB = selA) {
        const ta = this.ta;
        ta.setSelectionRange(a, b);
        let ok = false;
        try {
            ok = document.execCommand('insertText', false, text);
        } catch {
            ok = false;
        }
        if (!ok) {
            ta.setRangeText(text, a, b, 'end');
            this.changed();
        }
        ta.setSelectionRange(selA, selB);
    }
}
