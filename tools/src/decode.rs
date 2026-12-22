//! 命令のデコード（逆アセンブラと max_stack 計算で共有）

use crate::opcodes::{self, OpInfo, OperandKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operand {
    None,
    /// U8 / I8 / U16 / I16 / I32 の値（符号付きは符号拡張済み）
    Int(i64),
    /// ジャンプ量（次の命令の先頭から）
    Rel(i32),
    /// INCL idx, delta
    IncL(u8, i8),
    /// LDF32 idx, off
    LocalOff(u8, u8),
    /// TSWITCH：ジャンプ量はどれも表の末尾（＝次の命令の先頭）から
    Switch {
        default: i32,
        cases: Vec<i32>,
    },
}

#[derive(Clone, Debug)]
pub struct Instr {
    pub info: &'static OpInfo,
    pub operand: Operand,
    /// 命令全体のバイト数
    pub len: usize,
}

impl Instr {
    /// ジャンプ先（コード領域内の絶対オフセット）。pc はこの命令の先頭。
    pub fn targets(&self, pc: usize) -> Vec<i64> {
        let next = (pc + self.len) as i64;
        match &self.operand {
            Operand::Rel(r) => vec![next + *r as i64],
            Operand::Switch { default, cases } => {
                std::iter::once(default).chain(cases.iter()).map(|r| next + *r as i64).collect()
            }
            _ => vec![],
        }
    }
}

/// code[pc..end] の先頭の命令をデコードする。
pub fn decode(code: &[u8], pc: usize, end: usize) -> Result<Instr, String> {
    let end = end.min(code.len());
    if pc >= end {
        return Err(format!("{pc:#06x}: no instruction"));
    }
    let info = opcodes::by_code(code[pc]).ok_or_else(|| format!("{pc:#06x}: undefined opcode {:#04x}", code[pc]))?;
    let b = &code[pc + 1..end];
    let need = |n: usize| -> Result<(), String> {
        if b.len() < n {
            Err(format!("{pc:#06x}: {} operand runs past the end of the function", info.name))
        } else {
            Ok(())
        }
    };
    let (operand, olen) = match info.operand {
        OperandKind::None => (Operand::None, 0),
        OperandKind::U8 => {
            need(1)?;
            (Operand::Int(b[0] as i64), 1)
        }
        OperandKind::I8 => {
            need(1)?;
            (Operand::Int(b[0] as i8 as i64), 1)
        }
        OperandKind::U16 => {
            need(2)?;
            (Operand::Int(u16::from_le_bytes([b[0], b[1]]) as i64), 2)
        }
        OperandKind::I16 => {
            need(2)?;
            (Operand::Int(i16::from_le_bytes([b[0], b[1]]) as i64), 2)
        }
        OperandKind::I32 => {
            need(4)?;
            (Operand::Int(i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as i64), 4)
        }
        OperandKind::Rel8 => {
            need(1)?;
            (Operand::Rel(b[0] as i8 as i32), 1)
        }
        OperandKind::Rel16 => {
            need(2)?;
            (Operand::Rel(i16::from_le_bytes([b[0], b[1]]) as i32), 2)
        }
        OperandKind::U8I8 => {
            need(2)?;
            (Operand::IncL(b[0], b[1] as i8), 2)
        }
        OperandKind::U8U8 => {
            need(2)?;
            (Operand::LocalOff(b[0], b[1]), 2)
        }
        OperandKind::Switch => {
            need(3)?;
            let n = b[0] as usize;
            need(3 + 2 * n)?;
            let rel = |i: usize| i16::from_le_bytes([b[i], b[i + 1]]) as i32;
            let cases = (0..n).map(|k| rel(3 + 2 * k)).collect();
            (Operand::Switch { default: rel(1), cases }, 3 + 2 * n)
        }
    };
    Ok(Instr { info, operand, len: 1 + olen })
}
