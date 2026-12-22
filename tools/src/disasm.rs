//! ppsdis：.ppb を人が読める形に戻す（コンパイラの --disasm とゴールデンテストでも使う）

use std::collections::HashMap;
use std::fmt::Write;

use crate::decode::{decode, Operand};
use crate::module::{fnv1a, Module};
use crate::opcodes::op;

/// 名前ハッシュ → 名前の辞書。ハッシュしか持たないネイティブ表・エクスポート表の表示に使う。
#[derive(Default)]
pub struct Names(HashMap<u32, String>);

impl Names {
    pub fn new<I: IntoIterator<Item = S>, S: Into<String>>(names: I) -> Names {
        let mut n = Names::default();
        for s in names {
            n.add(s);
        }
        n
    }
    pub fn add(&mut self, name: impl Into<String>) {
        let name = name.into();
        self.0.insert(fnv1a(&name), name);
    }
    fn show(&self, hash: u32) -> String {
        match self.0.get(&hash) {
            Some(n) => n.clone(),
            None => format!("?{hash:08x}"),
        }
    }
}

pub fn disassemble(m: &Module, names: &Names) -> String {
    disassemble_with(m, names, &[])
}

/// 関数名つき（コンパイラの --disasm とゴールデンテスト用）。func_names[i] が関数 i の名前。
pub fn disassemble_with(m: &Module, names: &Names, func_names: &[String]) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "; ppb version={} flags={:#06x} globals={} rom={} code={}",
        m.version,
        m.flags,
        m.globals_size,
        m.rom.len(),
        m.code.len()
    );
    for (i, n) in m.natives.iter().enumerate() {
        let sig = if n.sig != 0 { format!(" {:#06x}", n.sig) } else { String::new() };
        let _ = writeln!(s, ".native {} {} {}{sig}    ; #{i}", names.show(n.name_hash), n.n_args, n.n_ret);
    }
    for e in &m.exports {
        let _ = writeln!(s, ".export {} -> func {}", names.show(e.name_hash), e.func);
    }
    for g in &m.gexports {
        let _ = writeln!(s, ".gexport {} {} {}", names.show(g.name_hash), g.off, g.size);
    }
    for (row, chunk) in m.rom.chunks(16).enumerate() {
        let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02x}")).collect();
        let txt: String = chunk.iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' }).collect();
        let _ = writeln!(s, "; rom {:04x}: {:<47}  {}", row * 16, hex.join(" "), txt);
    }

    let mut order: Vec<usize> = (0..m.funcs.len()).collect();
    order.sort_by_key(|&i| (m.funcs[i].code_off, i));
    for i in order {
        let f = &m.funcs[i];
        let (start, end) = m.func_range(i);
        let exported: Vec<String> =
            m.exports.iter().filter(|e| e.func as usize == i).map(|e| names.show(e.name_hash)).collect();
        let _ =
            write!(s, "\n.func {i} args={} locals={} max_stack={} ret={}", f.n_args, f.n_locals, f.max_stack, f.n_ret);
        if f.frame_size != 0 {
            let _ = write!(s, " frame={}", f.frame_size);
        }
        if f.task {
            s.push_str(" task");
        }
        if let Some(n) = func_names.get(i) {
            let _ = write!(s, "    ; {n}");
            if !exported.is_empty() {
                let _ = write!(s, " (export)");
            }
        } else if i == 0 {
            let _ = write!(s, "    ; __init");
        } else if !exported.is_empty() {
            let _ = write!(s, "    ; {}", exported.join(", "));
        }
        s.push('\n');
        let mut pc = start;
        while pc < end {
            match decode(&m.code, pc, end) {
                Ok(ins) => {
                    let _ = writeln!(s, "  {pc:04x}  {}", format_instr(m, names, func_names, pc, &ins));
                    pc += ins.len;
                }
                Err(_) => {
                    let _ = writeln!(s, "  {pc:04x}  .byte {:#04x}", m.code[pc]);
                    pc += 1;
                }
            }
        }
    }
    s
}

/// pc の命令が定数を積む命令（PUSH_0・PUSH_1・PUSH_I8・PUSH_I16・PUSH_I32）なら、その値
fn push_const_at(m: &Module, pc: usize) -> Option<u32> {
    let ins = decode(&m.code, pc, m.code.len()).ok()?;
    match (ins.info.code, &ins.operand) {
        (op::PUSH_0, _) => Some(0),
        (op::PUSH_1, _) => Some(1),
        (op::PUSH_I8 | op::PUSH_I16 | op::PUSH_I32, Operand::Int(v)) => Some(*v as u32),
        _ => None,
    }
}

fn format_instr(m: &Module, names: &Names, func_names: &[String], pc: usize, ins: &crate::decode::Instr) -> String {
    let name = ins.info.name;
    let next = (pc + ins.len) as i64;
    match &ins.operand {
        Operand::None => name.to_string(),
        Operand::Rel(_) => format!("{name} {:04x}", ins.targets(pc)[0]),
        Operand::IncL(i, d) => format!("{name} {i}, {d}"),
        Operand::LocalOff(i, o) => format!("{name} {i}, {o}"),
        Operand::Switch { default, cases } => {
            let mut t = format!("{name} {:04x}", next + *default as i64);
            for c in cases {
                let _ = write!(t, ", {:04x}", next + *c as i64);
            }
            t
        }
        Operand::Int(v) => match ins.info.code {
            op::CALL if func_names.get(*v as usize).is_some() => {
                format!("{name} {v}    ; {}", func_names[*v as usize])
            }
            op::CALLN => match m.natives.get(*v as usize) {
                Some(n) => format!("{name} {v}    ; {}", names.show(n.name_hash)),
                None => format!("{name} {v}"),
            },
            // 直後に長さの定数を積んでいれば、str として中身を添える
            op::PUSH_ROM => {
                match push_const_at(m, next as usize).and_then(|n| rom_str(&m.rom, *v as usize, n as usize)) {
                    Some(txt) => format!("{name} {v}    ; {txt:?}"),
                    None => format!("{name} {v}"),
                }
            }
            op::PUSH_I32 => {
                let bits = *v as u32;
                let f = f32::from_bits(bits);
                if m.flags & crate::module::FLAG_F32 != 0
                    && f.is_finite()
                    && f != 0.0
                    && f.fract() != 0.0
                    && f.abs() < 1e9
                {
                    format!("{name} {v}    ; {f:?}f")
                } else {
                    format!("{name} {v}")
                }
            }
            _ => format!("{name} {v}"),
        },
    }
}

/// ROM の off から len バイトを文字列として読めれば返す（str は本体と長さ。DESIGN.md §4.8）。
/// 定数の表（DESIGN.md §4.7）を文字列と見誤らないよう、制御文字（NUL・タブ・改行を除く）を含むものと、NUL だけのものは文字列としない
fn rom_str(rom: &[u8], off: usize, len: usize) -> Option<String> {
    let body = rom.get(off..off.checked_add(len)?)?;
    if len == 0
        || body.iter().all(|&c| c == 0)
        || body.iter().any(|&c| (c < 0x20 && !matches!(c, 0 | b'\t' | b'\n' | b'\r')) || c == 0x7F)
    {
        return None;
    }
    std::str::from_utf8(body).ok().map(str::to_string)
}
