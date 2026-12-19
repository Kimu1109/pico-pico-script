// TextMate 文法（syntaxes/pico.tmLanguage.json）のテスト（DESIGN.md §5.1、P10）
// - 決めた例のトークンが期待するスコープになる
// - docs/language.md・README.md・tests/e2e の .pico をすべて色付けでき、invalid にならない
'use strict';

const fs = require('fs');
const path = require('path');
const assert = require('assert');
const vsctm = require('vscode-textmate');
const oniguruma = require('vscode-oniguruma');

const root = path.join(__dirname, '..', '..', '..');
const grammarPath = path.join(__dirname, '..', 'syntaxes', 'pico.tmLanguage.json');

async function loadGrammar() {
    const wasm = fs.readFileSync(require.resolve('vscode-oniguruma/release/onig.wasm')).buffer;
    await oniguruma.loadWASM(wasm);
    const registry = new vsctm.Registry({
        onigLib: Promise.resolve({
            createOnigScanner: (p) => new oniguruma.OnigScanner(p),
            createOnigString: (s) => new oniguruma.OnigString(s),
        }),
        loadGrammar: async () => vsctm.parseRawGrammar(fs.readFileSync(grammarPath, 'utf8'), grammarPath),
    });
    return registry.loadGrammar('source.pico');
}

// テキストを [文字列, 一番内側のスコープ] の列にする
function tokenize(grammar, text) {
    let stack = vsctm.INITIAL;
    const out = [];
    for (const line of text.split('\n')) {
        const r = grammar.tokenizeLine(line, stack);
        for (const t of r.tokens) {
            const s = line.slice(t.startIndex, t.endIndex);
            if (s.trim() !== '') out.push([s, t.scopes[t.scopes.length - 1], t.scopes]);
        }
        stack = r.ruleStack;
    }
    return out;
}

function scopeOf(tokens, text, nth = 0) {
    const hits = tokens.filter(([s]) => s.trim() === text);
    assert.ok(hits.length > nth, `token '${text}' not found`);
    return hits[nth][1];
}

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

async function main() {
    const g = await loadGrammar();
    const src = [
        '// with: ../std/std.pico',
        '/* block */',
        'extern fn gpio_write(pin: u8, on: bool)',
        'struct Point { x: i32, y: i32 }',
        'enum Color: u8 { Red, Green = 5 }',
        'const LIMIT: u32 = 0x7F + 0b1010 + 1_000',
        'var table: [f32; 2] = [1.5, 2.5e-3]',
        'export fn main() -> i32 {',
        '    var s = "a\\n\\x41" ; var c = \'\\n\'',
        '    for i in 0..=10 { if i >= 3 && !false { break } }',
        '    match c { 1 => { } else => { } }',
        '    var k = min(abs(-3), 4) as u16',
        '    k <<= 2',
        '    gpio_write(25, true)',
        '    println(f"t={{k}} {LIMIT + 1} ok {k:04x}")',
        '    outer: while true { loop { break outer } }',
        '    var z = if k > 0 { format(&mut buf, k) } else { s }',
        '    return 0',
        '}',
    ].join('\n');
    const t = tokenize(g, src);
    const want = {
        'with': 'keyword.other.directive.pico',
        'block': 'comment.block.pico',
        'extern': 'storage.modifier.pico',
        'gpio_write': 'entity.name.function.pico',
        'u8': 'support.type.primitive.pico',
        'Point': 'entity.name.type.pico',
        'Color': 'entity.name.type.pico',
        'LIMIT': 'variable.other.constant.pico',
        '0x7F': 'constant.numeric.hex.pico',
        '0b1010': 'constant.numeric.binary.pico',
        '1_000': 'constant.numeric.decimal.pico',
        '2.5e-3': 'constant.numeric.float.pico',
        'table': 'variable.other.declaration.pico',
        'export': 'storage.modifier.pico',
        'main': 'entity.name.function.pico',
        '->': 'keyword.operator.arrow.pico',
        '\\n': 'constant.character.escape.pico',
        '\\x41': 'constant.character.escape.pico',
        'for': 'keyword.control.pico',
        'in': 'keyword.control.pico',
        '..=': 'keyword.operator.range.pico',
        '>=': 'keyword.operator.comparison.pico',
        '&&': 'keyword.operator.logical.pico',
        'false': 'constant.language.boolean.pico',
        'match': 'keyword.control.pico',
        '=>': 'keyword.operator.arrow.pico',
        'min': 'support.function.builtin.pico',
        'abs': 'support.function.builtin.pico',
        'as': 'keyword.operator.cast.pico',
        '<<=': 'keyword.operator.assignment.pico',
        'return': 'keyword.control.pico',
        'println': 'support.function.builtin.pico',
        'f"': 'string.quoted.double.format.pico',
        '{{': 'constant.character.escape.pico',
        't=': 'string.quoted.double.format.pico',
        ':04x': 'constant.other.format-spec.pico',
        'outer': 'entity.name.label.pico',
        'format': 'support.function.builtin.pico',
    };
    for (const [text, scope] of Object.entries(want)) {
        assert.strictEqual(scopeOf(t, text), scope, `scope of '${text}'`);
    }
    assert.strictEqual(scopeOf(t, 'gpio_write', 1), 'entity.name.function.call.pico');
    assert.strictEqual(scopeOf(t, "'"), 'constant.character.pico');
    assert.ok(t.some(([s, sc]) => s === '"' && sc === 'string.quoted.double.pico'));
    // f"..." の { } の中は式として色付けする
    assert.ok(t.some(([s, , scopes]) => s === 'LIMIT' && scopes.includes('meta.embedded.expression.pico')));
    // break の後のラベル
    assert.strictEqual(scopeOf(t, 'outer', 1), 'entity.name.label.pico');

    // 文書と e2e の .pico がすべて色付けでき、invalid（不正なエスケープなど）がない
    const sources = [];
    for (const md of ['docs/language.md', 'README.md']) {
        picoBlocks(fs.readFileSync(path.join(root, md), 'utf8')).forEach((b, i) => sources.push([`${md} #${i + 1}`, b]));
    }
    for (const dir of ['tests/e2e', 'tests/e2e/inc', 'std']) {
        for (const f of fs.readdirSync(path.join(root, dir))) {
            if (f.endsWith('.pico')) sources.push([`${dir}/${f}`, fs.readFileSync(path.join(root, dir, f), 'utf8')]);
        }
    }
    assert.ok(sources.length >= 30, `only ${sources.length} sources`);
    for (const [name, text] of sources) {
        const bad = tokenize(g, text).filter(([, , scopes]) => scopes.some((s) => s.startsWith('invalid')));
        assert.deepStrictEqual(bad.map(([s]) => s), [], `${name}: invalid tokens`);
        // 文字列・コメントがその行で閉じる（次の行に持ち越さない）
        let stack = vsctm.INITIAL;
        text.split('\n').forEach((line, i) => {
            const r = g.tokenizeLine(line, stack);
            stack = r.ruleStack;
            // 行末の閉じ引用符も文字列のスコープなので、次の行（空の行）に文字列が持ち越されるかで調べる
            const next = g.tokenizeLine('', stack).tokens[0];
            if (next && next.scopes.some((s) => s.startsWith('string.quoted'))) {
                assert.fail(`${name}:${i + 1}: unterminated string`);
            }
        });
    }
    console.log(`grammar ok (${Object.keys(want).length} scopes, ${sources.length} sources)`);
}

main().catch((e) => {
    console.error(e);
    process.exit(1);
});
