//! ppsbind — `extern fn` 宣言ファイルから C のグルーコードを生成する（DESIGN.md §6.1）
//!
//! 入力は `.pico` ファイル（スクリプトのコンパイルにもそのまま使う宣言ファイル）。生成するもの：
//! - 関数ごとの `static` なサンク（`pps_native_fn` の形。`pps_bind.h` の変換ヘルパーを使う）
//! - name_hash の昇順に並べた `const pps_native_def TABLE[]` と、個数 `const uint16_t TABLE_count`
//!   （`name` は NULL、name_hash と sig はここで計算した定数）
//!
//! 宣言ファイルの中の指示（どちらも行コメント）：
//! - `// ppsbind-include: "x.h"`（または `<x.h>`）：生成する C ファイルに `#include` を足す
//! - `extern fn f(...)   // ppsbind: [CNAME] [-> pps_status]`：宣言の1行目の末尾に書く。
//!   CNAME は呼ぶ C の関数名（省略時はスクリプトと同じ名前）。`-> pps_status` は、戻り値のない関数で
//!   C の関数が `pps_status` を返し、サンクがそれをそのまま返すこと（`PPS_OK` 以外でスクリプトを止める）。

use std::fmt::Write as _;

use ppstools::module::fnv1a;

use crate::compile::{native_sig, ExternDecl};
use crate::types::Ty;

/// 入力ファイル1つ
pub struct Input {
    pub name: String,
    pub src: String,
}

pub struct Options {
    /// 登録表の名前（C の識別子）
    pub table: String,
    /// `--header` で出すヘッダのファイル名（C ファイルから `#include` する名前）
    pub header: Option<String>,
}

pub struct Generated {
    pub c: String,
    pub h: Option<String>,
}

struct Binding {
    ext: ExternDecl,
    cname: String,
    status: bool,
    hash: u32,
    sig: u16,
}

fn is_c_ident(s: &str) -> bool {
    let mut cs = s.chars();
    matches!(cs.next(), Some(c) if c == '_' || c.is_ascii_alphabetic())
        && cs.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// 行の中の `// KEY:` の後ろ（文字列リテラルの中は見ない簡単な走査）
fn comment_directive<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let mut in_str = false;
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => in_str = !in_str,
            b'\\' if in_str => i += 1,
            b'/' if !in_str && b.get(i + 1) == Some(&b'/') => {
                let c = line[i + 2..].trim_start();
                return c.strip_prefix(key).and_then(|r| r.strip_prefix(':')).map(str::trim);
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn suffix(t: &Ty) -> &'static str {
    match t.repr() {
        Ty::Bool => "bool",
        Ty::I8 => "i8",
        Ty::U8 => "u8",
        Ty::I16 => "i16",
        Ty::U16 => "u16",
        Ty::I32 => "i32",
        Ty::U32 => "u32",
        Ty::F32 => "f32",
        _ => unreachable!("not a native type"),
    }
}

/// `file:line: error: msg`
fn at(inputs: &[Input], file: u16, line: u32, msg: impl std::fmt::Display) -> String {
    format!("{}:{line}: error: {msg}", inputs[file as usize].name)
}

pub fn generate(inputs: &[Input], opt: &Options) -> Result<Generated, String> {
    if !is_c_ident(&opt.table) {
        return Err(format!("table name '{}' is not a C identifier", opt.table));
    }
    let srcs: Vec<&str> = inputs.iter().map(|i| i.src.as_str()).collect();
    let names: Vec<&str> = inputs.iter().map(|i| i.name.as_str()).collect();
    let out = crate::compile_sources(&srcs).map_err(|d| d.render(&names))?;

    // 指示を集める
    let mut includes: Vec<String> = Vec::new();
    let mut directives: Vec<(u16, u32, &str)> = Vec::new(); // (file, line, text)
    for (f, inp) in inputs.iter().enumerate() {
        for (l, line) in inp.src.lines().enumerate() {
            let (f, l) = (f as u16, l as u32 + 1);
            if let Some(v) = comment_directive(line, "ppsbind-include") {
                let ok = v.len() >= 2
                    && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('<') && v.ends_with('>')));
                if !ok {
                    return Err(at(inputs, f, l, "expected '// ppsbind-include: \"FILE\"' or '<FILE>'"));
                }
                if !includes.iter().any(|i| i == v) {
                    includes.push(v.to_string());
                }
            } else if let Some(v) = comment_directive(line, "ppsbind") {
                directives.push((f, l, v));
            }
        }
    }

    let mut binds: Vec<Binding> = Vec::new();
    for e in &out.externs {
        let mut b = Binding {
            cname: e.name.clone(),
            status: false,
            hash: fnv1a(&e.name),
            sig: native_sig(&e.params, e.ret.as_ref()),
            ext: e.clone(),
        };
        if let Some(k) = directives.iter().position(|d| d.0 == e.pos.file && d.1 == e.pos.line) {
            let (f, l, v) = directives.remove(k);
            let (name, status) = match v.split_once("->") {
                Some((n, s)) => {
                    if s.trim() != "pps_status" {
                        return Err(at(inputs, f, l, "expected '-> pps_status'"));
                    }
                    (n.trim(), true)
                }
                None => (v, false),
            };
            if !name.is_empty() {
                if !is_c_ident(name) {
                    return Err(at(inputs, f, l, format!("'{name}' is not a C identifier")));
                }
                b.cname = name.to_string();
            }
            if status && e.ret.is_some() {
                return Err(at(inputs, f, l, "'-> pps_status' needs a function without a return value"));
            }
            b.status = status;
        }
        if !is_c_ident(&b.cname) {
            return Err(at(inputs, e.pos.file, e.pos.line, format!("'{}' is not a C identifier", b.cname)));
        }
        binds.push(b);
    }
    if let Some(&(f, l, _)) = directives.first() {
        return Err(at(inputs, f, l, "'// ppsbind:' must be on the first line of an 'extern fn' declaration"));
    }
    if binds.len() > u16::MAX as usize {
        return Err("too many native functions".into());
    }
    binds.sort_by_key(|b| b.hash);
    for w in binds.windows(2) {
        if w[0].hash == w[1].hash {
            return Err(format!(
                "'{}' and '{}' have the same FNV-1a hash; rename one of them",
                w[0].ext.name, w[1].ext.name
            ));
        }
    }

    let t = &opt.table;
    // 出力が置き場所によらないよう、ファイル名だけを書く
    let from: Vec<String> = inputs
        .iter()
        .map(|i| std::path::Path::new(&i.name).file_name().map_or(i.name.clone(), |f| f.to_string_lossy().into_owned()))
        .collect();
    let banner = format!("/* {} が {} から生成しました。手で編集しないでください。 */\n", "ppsbind", from.join(", "));

    let mut c = banner.clone();
    c += "#include \"pps_bind.h\"\n";
    if let Some(h) = &opt.header {
        let _ = writeln!(c, "#include \"{h}\"");
    }
    for i in &includes {
        let _ = writeln!(c, "#include {i}");
    }
    for b in &binds {
        let e = &b.ext;
        let _ = write!(
            c,
            "\n/* {} */\nstatic pps_status ppsb_{t}_{}(pps_vm *vm, const uint32_t *args, uint32_t *ret)\n{{\n",
            sig_text(e),
            e.name
        );
        let uses_vm = e.params.iter().any(|p| matches!(p, Ty::Slice(..)));
        if !uses_vm {
            c += "    (void)vm;\n";
        }
        if e.params.is_empty() {
            c += "    (void)args;\n";
        }
        if e.ret.is_none() {
            c += "    (void)ret;\n";
        }
        let mut args = Vec::new();
        let mut k = 0; // セルの位置（スライスは ref と要素数の 2 セル）
        for (i, p) in e.params.iter().enumerate() {
            match p {
                Ty::Slice(_, _) if e.strs[i] => {
                    // str：NUL 終端のない「ポインタと長さ」（DESIGN.md §4.8）
                    let _ = writeln!(c, "    const char *s{i} = pps_arg_str(vm, args[{k}], args[{}]);", k + 1);
                    let _ = writeln!(c, "    if (s{i} == NULL) {{\n        return PPS_E_MEM;\n    }}");
                    args.push(format!("s{i}"));
                    args.push(format!("args[{}]", k + 1));
                }
                Ty::Slice(el, m) => {
                    let size = el.repr().scalar_size();
                    let (cty, f) =
                        if *m { ("uint8_t", "pps_arg_slice_mut") } else { ("const uint8_t", "pps_arg_slice") };
                    let _ = writeln!(c, "    {cty} *p{i} = {f}(vm, args[{k}], args[{}], {size}u);", k + 1);
                    let _ = writeln!(c, "    if (p{i} == NULL) {{\n        return PPS_E_MEM;\n    }}");
                    args.push(format!("p{i}"));
                    args.push(format!("args[{}]", k + 1));
                }
                p => args.push(format!("pps_arg_{}(args[{k}])", suffix(p))),
            }
            k += p.cells() as usize;
        }
        let call = format!("{}({})", b.cname, args.join(", "));
        match (&e.ret, b.status) {
            (_, true) => {
                let _ = writeln!(c, "    return {call};");
            }
            (Some(r), false) => {
                let _ = writeln!(c, "    *ret = pps_ret_{}({call});\n    return PPS_OK;", suffix(r));
            }
            (None, false) => {
                let _ = writeln!(c, "    {call};\n    return PPS_OK;");
            }
        }
        c += "}\n";
    }
    let _ = write!(c, "\n/* name_hash の昇順（natives_sorted = 1 で使える） */\nconst pps_native_def {t}[] = {{\n");
    if binds.is_empty() {
        // 空の配列は C99 で書けないので、使われない1要素を置き、個数は 0 にする
        c += "    { NULL, 0u, 0u, 0u, 0u, NULL },\n";
    }
    for b in &binds {
        let _ = writeln!(
            c,
            "    {{ NULL, 0x{:08X}u, {}u, {}u, 0x{:04X}u, ppsb_{t}_{} }}, /* {} */",
            b.hash,
            b.ext.params.iter().map(Ty::cells).sum::<u32>(),
            u8::from(b.ext.ret.is_some()),
            b.sig,
            b.ext.name,
            b.ext.name
        );
    }
    let _ = writeln!(c, "}};\nconst uint16_t {t}_count = {}u;", binds.len());

    let h = opt.header.as_ref().map(|hname| {
        let guard: String =
            hname.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch.to_ascii_uppercase() } else { '_' }).collect();
        let mut h = banner.clone();
        let _ = write!(
            h,
            "#ifndef PPSBIND_{guard}\n#define PPSBIND_{guard}\n\n#include <stdint.h>\n\n#include \"pps_vm.h\"\n\n\
             #ifdef __cplusplus\nextern \"C\" {{\n#endif\n\n\
             /* name_hash の昇順に並んでいる（cfg.natives_sorted = 1 にできる） */\n\
             extern const pps_native_def {t}[];\nextern const uint16_t {t}_count;\n\n\
             #ifdef __cplusplus\n}}\n#endif\n\n#endif\n"
        );
        h
    });
    Ok(Generated { c, h })
}

/// コメント用の宣言の表記 `name(u8, bool) -> i32`
fn sig_text(e: &ExternDecl) -> String {
    let ps: Vec<String> = e
        .params
        .iter()
        .zip(&e.strs)
        .map(|(p, &s)| match p {
            Ty::Slice(..) if s => "str".to_string(),
            Ty::Slice(el, m) => format!("&{}[{}]", if *m { "mut " } else { "" }, suffix(el)),
            p => suffix(p).to_string(),
        })
        .collect();
    match &e.ret {
        Some(r) => format!("{}({}) -> {}", e.name, ps.join(", "), suffix(r)),
        None => format!("{}({})", e.name, ps.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gen(src: &str) -> Result<Generated, String> {
        let inputs = [Input { name: "t.pico".into(), src: src.into() }];
        generate(&inputs, &Options { table: "tbl".into(), header: None })
    }

    #[test]
    fn fn_param_is_passed_as_u16() {
        let g = gen("extern fn on(pin: u8, handler: fn(u32)) -> i32\n").unwrap();
        assert!(g.c.contains("on(u8, u16) -> i32"), "{}", g.c);
        assert!(g.c.contains("pps_arg_u16(args[1])"), "{}", g.c);
    }

    #[test]
    fn rename_and_status() {
        let g = gen("extern fn a(x: u8)   // ppsbind: hal_a\nextern fn b() // ppsbind: -> pps_status\n").unwrap();
        assert!(g.c.contains("    hal_a(pps_arg_u8(args[0]));\n    return PPS_OK;"));
        assert!(g.c.contains("    return b();\n"));
    }

    #[test]
    fn sorted_by_hash() {
        let g = gen("extern fn zz()\nextern fn a()\nextern fn print_i32(v: i32)\n").unwrap();
        let hs: Vec<u32> = ["zz", "a", "print_i32"].iter().map(|n| fnv1a(n)).collect();
        let mut sorted = hs.clone();
        sorted.sort();
        let pos: Vec<usize> = sorted.iter().map(|h| g.c.find(&format!("0x{h:08X}u")).unwrap()).collect();
        assert!(pos.windows(2).all(|w| w[0] < w[1]));
        assert!(g.c.contains("0x852Du, ppsb_tbl_print_i32 }"));
    }

    #[test]
    fn errors() {
        let e = |s: &str| gen(s).err().unwrap();
        assert!(e("extern fn a() -> i32 // ppsbind: -> pps_status\n").contains("t.pico:1: error:"));
        assert!(e("extern fn a() // ppsbind: 9x\n").contains("not a C identifier"));
        assert!(e("// ppsbind: x\nextern fn a()\n").contains("first line"));
        assert!(e("// ppsbind-include: x.h\n").contains("ppsbind-include"));
        assert!(e("extern fn a(x: i64)\n").contains("t.pico:1:"));
    }

    #[test]
    fn slices() {
        let g = gen("extern fn w(a: u8, d: &[u8], n: &mut [i16]) -> i32\n").unwrap();
        assert!(g.c.contains("/* w(u8, &[u8], &mut [i16]) -> i32 */"), "{}", g.c);
        assert!(g.c.contains("    const uint8_t *p1 = pps_arg_slice(vm, args[1], args[2], 1u);\n"));
        assert!(g.c.contains("    uint8_t *p2 = pps_arg_slice_mut(vm, args[3], args[4], 2u);\n"));
        assert!(g.c.contains("w(pps_arg_u8(args[0]), p1, args[2], p2, args[4])"));
        assert!(g.c.contains(", 5u, 1u, 0x"));
    }

    #[test]
    fn str_in_string_is_not_a_directive() {
        assert_eq!(comment_directive(r#"x = "// ppsbind: no" "#, "ppsbind"), None);
        assert_eq!(comment_directive("extern fn f() // ppsbind: g", "ppsbind"), Some("g"));
        assert_eq!(comment_directive("extern fn f() // ppsbind-include: g", "ppsbind"), None);
    }
}
