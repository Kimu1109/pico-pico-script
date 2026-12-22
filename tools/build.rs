//! vm/include/pps_opcodes.h の X-macro から opcode 表を生成する（手で二重管理しない）。

use std::env;
use std::fs;
use std::path::PathBuf;

fn operand_kind(s: &str) -> &'static str {
    match s {
        "PPS_OPD_NONE" => "None",
        "PPS_OPD_U8" => "U8",
        "PPS_OPD_I8" => "I8",
        "PPS_OPD_U16" => "U16",
        "PPS_OPD_I16" => "I16",
        "PPS_OPD_I32" => "I32",
        "PPS_OPD_REL8" => "Rel8",
        "PPS_OPD_REL16" => "Rel16",
        "PPS_OPD_U8_I8" => "U8I8",
        "PPS_OPD_SWITCH" => "Switch",
        "PPS_OPD_U8_U8" => "U8U8",
        other => panic!("pps_opcodes.h: unknown operand kind {other}"),
    }
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let header = manifest.join("../vm/include/pps_opcodes.h");
    println!("cargo:rerun-if-changed={}", header.display());
    let src = fs::read_to_string(&header).expect("cannot read vm/include/pps_opcodes.h");

    let mut group: Option<bool> = None; // Some(is_f32)
    let mut table = String::from("pub static OPCODES: &[OpInfo] = &[\n");
    let mut consts = String::from("/// opcode の番号（pps_opcodes.h から生成）\npub mod op {\n");
    let mut count = 0;
    for line in src.lines() {
        let t = line.trim();
        if t.starts_with("#define PPS_OPCODES_CORE") {
            group = Some(false);
            continue;
        }
        if t.starts_with("#define PPS_OPCODES_F32") {
            group = Some(true);
            continue;
        }
        if t.starts_with('#') {
            group = None;
            continue;
        }
        let Some(is_f32) = group else { continue };
        if !t.starts_with("X(") {
            continue;
        }
        let inner = &t[2..t.find(')').expect("X( without )")];
        let p: Vec<&str> = inner.split(',').map(str::trim).collect();
        assert_eq!(p.len(), 5, "bad X() line: {t}");
        let code = u8::from_str_radix(p[1].trim_start_matches("0x"), 16).expect("bad opcode");
        let pops: i8 = p[3].parse().expect("bad pops");
        let pushes: i8 = p[4].parse().expect("bad pushes");
        table.push_str(&format!(
            "    OpInfo {{ name: \"{}\", code: 0x{:02X}, operand: OperandKind::{}, pops: {}, pushes: {}, f32: {} }},\n",
            p[0],
            code,
            operand_kind(p[2]),
            pops,
            pushes,
            is_f32
        ));
        consts.push_str(&format!("    pub const {}: u8 = 0x{:02X};\n", p[0], code));
        count += 1;
    }
    assert!(count > 0, "no opcodes found in pps_opcodes.h");
    table.push_str("];\n");
    consts.push_str("}\n");

    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("opcodes_gen.rs");
    fs::write(out, table + &consts).unwrap();
}
