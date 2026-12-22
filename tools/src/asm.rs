//! ppsasm：テキストのアセンブリ（.ppsa）から .ppb モジュールを作る。構文は tools/README.md を参照。

use std::collections::{BTreeSet, HashMap};
use std::fmt;

use crate::module::{fnv1a, Export, Func, GExport, Module, Native, FLAG_F32};
use crate::opcodes::{self, op, OpInfo, OperandKind};
use crate::stack;

#[derive(Debug)]
pub struct AsmError {
    pub line: usize,
    pub msg: String,
}

impl fmt::Display for AsmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line == 0 {
            write!(f, "{}", self.msg)
        } else {
            write!(f, "line {}: {}", self.line, self.msg)
        }
    }
}

impl std::error::Error for AsmError {}

fn err<T>(line: usize, msg: impl Into<String>) -> Result<T, AsmError> {
    Err(AsmError { line, msg: msg.into() })
}

/// アセンブル結果
#[derive(Debug)]
pub struct Assembled {
    pub module: Module,
    /// コード中に現れた opcode（`.byte` で書いたものは含まない）
    pub used_ops: BTreeSet<u8>,
    /// コードラベル → コード領域内のオフセット。複数の関数で同じ名前を使ったものは None。
    pub labels: HashMap<String, Option<u32>>,
    pub func_names: Vec<String>,
    pub native_names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Word(String),
    Str(Vec<u8>),
}

fn tokenize(src: &str, line: usize) -> Result<Vec<Tok>, AsmError> {
    let mut toks = Vec::new();
    let mut it = src.chars().peekable();
    while let Some(&c) = it.peek() {
        if c == ';' {
            break;
        }
        if c.is_whitespace() || c == ',' {
            it.next();
            continue;
        }
        if c == '"' {
            it.next();
            let mut s = Vec::new();
            loop {
                let Some(c) = it.next() else { return err(line, "unterminated string") };
                match c {
                    '"' => break,
                    '\\' => {
                        let e = it.next().ok_or(AsmError { line, msg: "bad escape".into() })?;
                        match e {
                            'n' => s.push(b'\n'),
                            't' => s.push(b'\t'),
                            'r' => s.push(b'\r'),
                            '\\' => s.push(b'\\'),
                            '"' => s.push(b'"'),
                            '0' => s.push(0),
                            'x' => {
                                let h: String = it.by_ref().take(2).collect();
                                let v = u8::from_str_radix(&h, 16)
                                    .map_err(|_| AsmError { line, msg: format!("bad \\x escape: {h}") })?;
                                s.push(v);
                            }
                            _ => return err(line, format!("unknown escape \\{e}")),
                        }
                    }
                    _ => {
                        let mut buf = [0u8; 4];
                        s.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                    }
                }
            }
            toks.push(Tok::Str(s));
            continue;
        }
        let mut w = String::new();
        while let Some(&c) = it.peek() {
            if c.is_whitespace() || c == ',' || c == ';' || c == '"' {
                break;
            }
            w.push(c);
            it.next();
        }
        toks.push(Tok::Word(w));
    }
    Ok(toks)
}

/// 整数リテラル：10進、0x、0b、先頭の - / +、区切りの _
pub fn parse_int(s: &str) -> Option<i64> {
    let (neg, t) = match s.as_bytes().first()? {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    let t = t.replace('_', "");
    let v = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).ok()?
    } else if let Some(b) = t.strip_prefix("0b").or_else(|| t.strip_prefix("0B")) {
        i64::from_str_radix(b, 2).ok()?
    } else {
        if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        t.parse::<i64>().ok()?
    };
    Some(if neg { -v } else { v })
}

fn word(t: &Tok, line: usize) -> Result<&str, AsmError> {
    match t {
        Tok::Word(w) => Ok(w),
        Tok::Str(_) => err(line, "unexpected string"),
    }
}

fn int_in(t: &Tok, line: usize, lo: i64, hi: i64, what: &str) -> Result<i64, AsmError> {
    let w = word(t, line)?;
    let v = parse_int(w).ok_or(AsmError { line, msg: format!("{what}: expected an integer, found `{w}`") })?;
    if v < lo || v > hi {
        return err(line, format!("{what}: {v} is out of range {lo}..={hi}"));
    }
    Ok(v)
}

enum Item {
    Label(String),
    Instr { info: &'static OpInfo, args: Vec<Tok> },
    Bytes(Vec<u8>),
}

struct FuncSrc {
    name: String,
    n_args: u8,
    n_locals: u8,
    n_ret: u8,
    max_stack: Option<u8>,
    frame_size: u16,
    task: bool,
    items: Vec<(usize, Item)>,
    line: usize,
}

fn instr_len(info: &OpInfo, args: &[Tok]) -> usize {
    match info.operand.size() {
        Some(n) => 1 + n,
        None => 1 + 1 + 2 + 2 * args.len().saturating_sub(1),
    }
}

pub fn assemble(src: &str) -> Result<Assembled, AsmError> {
    let mut flags: Option<u16> = None;
    let mut version: Option<u16> = None;
    let mut gexports: Vec<GExport> = Vec::new();
    let mut globals_size: u32 = 0;
    let mut natives: Vec<(String, Native)> = Vec::new();
    let mut rom: Vec<u8> = Vec::new();
    let mut rom_labels: HashMap<String, u32> = HashMap::new();
    let mut funcs: Vec<FuncSrc> = Vec::new();
    let mut exports: Vec<(String, String, usize)> = Vec::new();

    for (i, raw) in src.lines().enumerate() {
        let ln = i + 1;
        let mut toks = tokenize(raw, ln)?;
        // 行頭のラベル（複数可）
        while let Some(Tok::Word(w)) = toks.first() {
            let Some(name) = w.strip_suffix(':') else { break };
            if name.is_empty() {
                return err(ln, "empty label");
            }
            let Some(f) = funcs.last_mut() else { return err(ln, "label outside of a function") };
            f.items.push((ln, Item::Label(name.to_string())));
            toks.remove(0);
        }
        if toks.is_empty() {
            continue;
        }
        let head = word(&toks[0], ln)?.to_string();
        let args = &toks[1..];
        let nargs = |n: usize| -> Result<(), AsmError> {
            if args.len() != n {
                err(ln, format!("{head} takes {n} operand(s), found {}", args.len()))
            } else {
                Ok(())
            }
        };
        match head.as_str() {
            ".flags" => {
                nargs(1)?;
                flags = Some(int_in(&args[0], ln, 0, 0xFFFF, ".flags")? as u16);
            }
            ".version" => {
                nargs(1)?;
                version = Some(int_in(&args[0], ln, 0, 0xFFFF, ".version")? as u16);
            }
            ".gexport" => {
                nargs(3)?;
                let name = word(&args[0], ln)?.to_string();
                let off = int_in(&args[1], ln, 0, 0xFFFF_FFFF, ".gexport off")? as u32;
                let size = int_in(&args[2], ln, 0, 0xFFFF_FFFF, ".gexport size")? as u32;
                gexports.push(GExport { name_hash: fnv1a(&name), off, size });
            }
            ".globals" => {
                nargs(1)?;
                globals_size = int_in(&args[0], ln, 0, 0xFFFF_FFFF, ".globals")? as u32;
            }
            ".native" => {
                if args.len() != 3 && args.len() != 4 {
                    return err(ln, ".native needs NAME NARGS NRET [SIG]");
                }
                let name = word(&args[0], ln)?.to_string();
                if natives.iter().any(|(n, _)| *n == name) {
                    return err(ln, format!("native `{name}` declared twice"));
                }
                let n_args = int_in(&args[1], ln, 0, 255, "native n_args")? as u8;
                let n_ret = int_in(&args[2], ln, 0, 255, "native n_ret")? as u8;
                let sig = match args.get(3) {
                    Some(a) => int_in(a, ln, 0, 0xFFFF, "native sig")? as u16,
                    None => 0,
                };
                natives.push((name.clone(), Native { name_hash: fnv1a(&name), n_args, n_ret, sig }));
            }
            ".str" | ".bytes" | ".zeros" => {
                if args.is_empty() {
                    return err(ln, format!("{head} needs a label"));
                }
                let label = word(&args[0], ln)?.to_string();
                let off = u32::try_from(rom.len()).map_err(|_| AsmError { line: ln, msg: "ROM too large".into() })?;
                if rom_labels.insert(label.clone(), off).is_some() {
                    return err(ln, format!("ROM label `{label}` defined twice"));
                }
                if head == ".str" {
                    nargs(2)?;
                    let Tok::Str(s) = &args[1] else { return err(ln, ".str needs a string literal") };
                    // 本体のバイト列だけ（長さと NUL は置かない。DESIGN.md §4.8）
                    rom.extend_from_slice(s);
                } else if head == ".zeros" {
                    nargs(2)?;
                    let n = int_in(&args[1], ln, 0, 0x7FFF_FFFF, ".zeros")? as usize;
                    rom.resize(rom.len() + n, 0);
                } else {
                    for a in &args[1..] {
                        rom.push(int_in(a, ln, -128, 255, ".bytes")? as u8);
                    }
                }
            }
            ".func" => {
                if args.len() != 4 && args.len() != 5 {
                    return err(ln, ".func NAME ARGS LOCALS RET [export]");
                }
                let name = word(&args[0], ln)?.to_string();
                if funcs.iter().any(|f| f.name == name) {
                    return err(ln, format!("function `{name}` defined twice"));
                }
                if args.len() == 5 {
                    if word(&args[4], ln)? != "export" {
                        return err(ln, "the fifth operand of .func must be `export`");
                    }
                    exports.push((name.clone(), name.clone(), ln));
                }
                funcs.push(FuncSrc {
                    name,
                    n_args: int_in(&args[1], ln, 0, 255, "n_args")? as u8,
                    n_locals: int_in(&args[2], ln, 0, 255, "n_locals")? as u8,
                    n_ret: int_in(&args[3], ln, 0, 255, "n_ret")? as u8,
                    max_stack: None,
                    frame_size: 0,
                    task: false,
                    items: Vec::new(),
                    line: ln,
                });
            }
            ".export" => {
                if args.is_empty() || args.len() > 2 {
                    return err(ln, ".export NAME [FUNC]");
                }
                let name = word(&args[0], ln)?.to_string();
                let func = if args.len() == 2 { word(&args[1], ln)?.to_string() } else { name.clone() };
                exports.push((name, func, ln));
            }
            ".frame" => {
                nargs(1)?;
                let v = int_in(&args[0], ln, 0, 0xFFFF, ".frame")? as u16;
                let Some(f) = funcs.last_mut() else { return err(ln, ".frame outside of a function") };
                f.frame_size = v;
            }
            ".task" => {
                nargs(0)?;
                let Some(f) = funcs.last_mut() else { return err(ln, ".task outside of a function") };
                f.task = true;
            }
            ".max_stack" => {
                nargs(1)?;
                let v = int_in(&args[0], ln, 0, 255, ".max_stack")? as u8;
                let Some(f) = funcs.last_mut() else { return err(ln, ".max_stack outside of a function") };
                f.max_stack = Some(v);
            }
            ".byte" => {
                let Some(f) = funcs.last_mut() else { return err(ln, ".byte outside of a function") };
                let mut bytes = Vec::new();
                for a in args {
                    bytes.push(int_in(a, ln, -128, 255, ".byte")? as u8);
                }
                f.items.push((ln, Item::Bytes(bytes)));
            }
            d if d.starts_with('.') => return err(ln, format!("unknown directive {d}")),
            m => {
                let info =
                    opcodes::by_name(m).ok_or(AsmError { line: ln, msg: format!("unknown instruction `{m}`") })?;
                let Some(f) = funcs.last_mut() else { return err(ln, "instruction outside of a function") };
                f.items.push((ln, Item::Instr { info, args: args.to_vec() }));
            }
        }
    }

    // 関数0は __init。書かれていなければ空の __init を補う。
    match funcs.iter().position(|f| f.name == "__init") {
        Some(0) => {}
        Some(_) => return err(0, "`__init` must be the first function"),
        None => funcs.insert(
            0,
            FuncSrc {
                name: "__init".into(),
                n_args: 0,
                n_locals: 0,
                n_ret: 0,
                max_stack: None,
                frame_size: 0,
                task: false,
                items: vec![(0, Item::Instr { info: opcodes::by_code(op::RET).unwrap(), args: vec![] })],
                line: 0,
            },
        ),
    }
    if funcs.len() > 0xFFFF {
        return err(0, "too many functions");
    }
    let func_index: HashMap<&str, usize> = funcs.iter().enumerate().map(|(i, f)| (f.name.as_str(), i)).collect();
    let native_index: HashMap<&str, usize> = natives.iter().enumerate().map(|(i, (n, _))| (n.as_str(), i)).collect();

    let mut code: Vec<u8> = Vec::new();
    let mut mfuncs = Vec::new();
    let mut used_ops = BTreeSet::new();
    let mut all_labels: HashMap<String, Option<u32>> = HashMap::new();

    for f in &funcs {
        let base = code.len();
        // パス1：ラベルの位置
        let mut labels: HashMap<&str, usize> = HashMap::new();
        let mut pc = base;
        for (ln, item) in &f.items {
            match item {
                Item::Label(name) => {
                    if labels.insert(name, pc).is_some() {
                        return err(*ln, format!("label `{name}` defined twice in `{}`", f.name));
                    }
                    all_labels.entry(name.clone()).and_modify(|v| *v = None).or_insert(Some(pc as u32));
                }
                Item::Instr { info, args } => pc += instr_len(info, args),
                Item::Bytes(b) => pc += b.len(),
            }
        }
        // パス2：エンコード
        for (ln, item) in &f.items {
            let ln = *ln;
            match item {
                Item::Label(_) => {}
                Item::Bytes(b) => code.extend_from_slice(b),
                Item::Instr { info, args } => {
                    let start = code.len();
                    let next = start + instr_len(info, args);
                    let rel = |t: &Tok, lo: i64, hi: i64| -> Result<i64, AsmError> {
                        let w = word(t, ln)?;
                        let v = match parse_int(w) {
                            Some(v) => v,
                            None => {
                                let to = labels
                                    .get(w)
                                    .ok_or(AsmError { line: ln, msg: format!("undefined label `{w}`") })?;
                                *to as i64 - next as i64
                            }
                        };
                        if v < lo || v > hi {
                            return err(ln, format!("jump to `{w}` is out of range for {}", info.name));
                        }
                        Ok(v)
                    };
                    let name_or_int =
                        |t: &Tok, map: &dyn Fn(&str) -> Option<i64>, hi: i64, what: &str| -> Result<i64, AsmError> {
                            let w = word(t, ln)?;
                            match parse_int(w) {
                                Some(_) => int_in(t, ln, 0, hi, what),
                                None => map(w).ok_or(AsmError { line: ln, msg: format!("undefined {what} `{w}`") }),
                            }
                        };
                    let want = |n: usize| -> Result<(), AsmError> {
                        if args.len() != n {
                            err(ln, format!("{} takes {n} operand(s), found {}", info.name, args.len()))
                        } else {
                            Ok(())
                        }
                    };
                    used_ops.insert(info.code);
                    code.push(info.code);
                    match info.operand {
                        OperandKind::None => want(0)?,
                        OperandKind::U8 => {
                            want(1)?;
                            let v = if info.code == op::CALLN {
                                name_or_int(&args[0], &|w| native_index.get(w).map(|&i| i as i64), 255, "native")?
                            } else {
                                int_in(&args[0], ln, 0, 255, info.name)?
                            };
                            code.push(v as u8);
                        }
                        OperandKind::I8 => {
                            want(1)?;
                            code.push(int_in(&args[0], ln, -128, 127, info.name)? as u8);
                        }
                        OperandKind::U16 => {
                            want(1)?;
                            let v = match info.code {
                                op::CALL => name_or_int(
                                    &args[0],
                                    &|w| func_index.get(w).map(|&i| i as i64),
                                    0xFFFF,
                                    "function",
                                )?,
                                op::PUSH_ROM => name_or_int(
                                    &args[0],
                                    &|w| rom_labels.get(w).map(|&o| o as i64),
                                    0xFFFF,
                                    "ROM label",
                                )?,
                                _ => int_in(&args[0], ln, 0, 0xFFFF, info.name)?,
                            };
                            code.extend_from_slice(&(v as u16).to_le_bytes());
                        }
                        OperandKind::I16 => {
                            want(1)?;
                            code.extend_from_slice(
                                &(int_in(&args[0], ln, -32768, 32767, info.name)? as i16).to_le_bytes(),
                            );
                        }
                        OperandKind::I32 => {
                            want(1)?;
                            let w = word(&args[0], ln)?;
                            let bits = match parse_int(w) {
                                Some(_) => int_in(&args[0], ln, i32::MIN as i64, u32::MAX as i64, info.name)? as u32,
                                None => w
                                    .parse::<f32>()
                                    .map_err(|_| AsmError {
                                        line: ln,
                                        msg: format!("expected an integer or a float, found `{w}`"),
                                    })?
                                    .to_bits(),
                            };
                            code.extend_from_slice(&bits.to_le_bytes());
                        }
                        OperandKind::Rel8 => {
                            want(1)?;
                            code.push(rel(&args[0], -128, 127)? as u8);
                        }
                        OperandKind::Rel16 => {
                            want(1)?;
                            code.extend_from_slice(&(rel(&args[0], -32768, 32767)? as i16).to_le_bytes());
                        }
                        OperandKind::U8I8 => {
                            want(2)?;
                            code.push(int_in(&args[0], ln, 0, 255, "local index")? as u8);
                            code.push(int_in(&args[1], ln, -128, 127, "delta")? as u8);
                        }
                        OperandKind::U8U8 => {
                            want(2)?;
                            let (a0, a1) =
                                if info.code == op::CALLI { ("n_args", "n_ret") } else { ("local index", "offset") };
                            code.push(int_in(&args[0], ln, 0, 255, a0)? as u8);
                            code.push(int_in(&args[1], ln, 0, 255, a1)? as u8);
                        }
                        OperandKind::Switch => {
                            if args.is_empty() || args.len() > 256 {
                                return err(ln, "TSWITCH DEFAULT [CASE...] (up to 255 cases)");
                            }
                            code.push((args.len() - 1) as u8);
                            for a in args {
                                code.extend_from_slice(&(rel(a, -32768, 32767)? as i16).to_le_bytes());
                            }
                        }
                    }
                    debug_assert_eq!(code.len(), next);
                }
            }
        }
        if code.len() == base {
            return err(f.line, format!("function `{}` has no code", f.name));
        }
        mfuncs.push(Func {
            code_off: base as u32,
            n_args: f.n_args,
            n_locals: f.n_locals,
            max_stack: 0,
            n_ret: f.n_ret,
            frame_size: f.frame_size,
            task: f.task,
        });
    }

    while !rom.len().is_multiple_of(4) {
        rom.push(0);
    }
    if rom.len() > 0x7FFF_FFFF {
        return err(0, "ROM too large");
    }

    let mut mexports = Vec::new();
    for (name, func, ln) in &exports {
        let &fi =
            func_index.get(func.as_str()).ok_or(AsmError { line: *ln, msg: format!("undefined function `{func}`") })?;
        mexports.push(Export { name_hash: fnv1a(name), func: fi as u16 });
    }

    let uses_f32 = used_ops.iter().any(|&c| opcodes::by_code(c).is_some_and(|o| o.f32));
    let mut module = Module {
        flags: flags.unwrap_or(if uses_f32 { FLAG_F32 } else { 0 }),
        globals_size,
        natives: natives.iter().map(|(_, n)| n.clone()).collect(),
        exports: mexports,
        gexports,
        funcs: mfuncs,
        rom,
        code,
        ..Default::default()
    };
    if let Some(v) = version {
        module.version = v;
    }

    for (i, f) in funcs.iter().enumerate() {
        module.funcs[i].max_stack = match f.max_stack {
            Some(v) => v,
            None => stack::max_stack(&module, i)
                .map_err(|e| AsmError { line: f.line, msg: format!("function `{}`: {e}", f.name) })?,
        };
    }

    Ok(Assembled {
        module,
        used_ops,
        labels: all_labels,
        func_names: funcs.iter().map(|f| f.name.clone()).collect(),
        native_names: natives.into_iter().map(|(n, _)| n).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ints() {
        assert_eq!(parse_int("0x7F"), Some(127));
        assert_eq!(parse_int("-0b101"), Some(-5));
        assert_eq!(parse_int("1_000"), Some(1000));
        assert_eq!(parse_int("abc"), None);
        assert_eq!(parse_int("1.5"), None);
    }

    #[test]
    fn simple_module() {
        let a = assemble(
            r#"
            .native print_i32 1 0
            .str hi "hi"
            .func main 0 1 0 export
                PUSH_I8 3
                STL 0
            loop:
                LDL0
                CALLN print_i32
                INCL 0, -1
                LDL 0
                JNZ_S loop
                PUSH_ROM hi
                DROP
                RET
            "#,
        )
        .unwrap();
        let m = &a.module;
        assert_eq!(m.funcs.len(), 2); // __init が補われる
        assert_eq!(m.funcs[0].code_off, 0);
        assert_eq!(m.code[0], op::RET);
        assert_eq!(m.funcs[1].max_stack, 1);
        assert_eq!(m.exports[0].func, 1);
        assert_eq!(m.rom, vec![b'h', b'i', 0, 0]);
        assert_eq!(m.flags, 0);
        assert_eq!(a.labels["loop"], Some(1 + 2 + 2));
    }

    #[test]
    fn stack_errors() {
        let e = assemble(".func main 0 0 0\n ADD\n RET\n").unwrap_err();
        assert!(e.msg.contains("needs 2"), "{e}");
        let e = assemble(".func main 0 0 0\n PUSH_1\n RET\n").unwrap_err();
        assert!(e.msg.contains("RET with stack depth 1"), "{e}");
        let e = assemble(".func main 0 0 0\n NOP\n").unwrap_err();
        assert!(e.msg.contains("must end with"), "{e}");
    }

    #[test]
    fn f32_flag() {
        let a = assemble(".func main 0 0 0\n PUSH_I32 1.5\n PUSH_I32 2.0\n FADD\n DROP\n RET\n").unwrap();
        assert_eq!(a.module.flags, FLAG_F32);
        assert_eq!(&a.module.code[2..6], &1.5f32.to_bits().to_le_bytes());
    }
}
