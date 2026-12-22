//! opcode 表（`vm/include/pps_opcodes.h` から build.rs で生成）

/// オペランドの種類（pps_operand_kind に対応）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperandKind {
    None,
    U8,
    I8,
    U16,
    I16,
    I32,
    Rel8,
    Rel16,
    /// INCL idx, delta
    U8I8,
    /// u8 n, rel16 default, rel16 × n
    Switch,
    /// LDF32 idx, off
    U8U8,
}

impl OperandKind {
    /// 固定長オペランドのバイト数。Switch は可変なので None。
    pub fn size(self) -> Option<usize> {
        match self {
            OperandKind::None => Some(0),
            OperandKind::U8 | OperandKind::I8 | OperandKind::Rel8 => Some(1),
            OperandKind::U16 | OperandKind::I16 | OperandKind::Rel16 | OperandKind::U8I8 | OperandKind::U8U8 => Some(2),
            OperandKind::I32 => Some(4),
            OperandKind::Switch => None,
        }
    }
}

#[derive(Debug)]
pub struct OpInfo {
    pub name: &'static str,
    pub code: u8,
    pub operand: OperandKind,
    /// -1 は関数表・ネイティブ表から決まる（CALL / CALLN）
    pub pops: i8,
    pub pushes: i8,
    /// PPS_ENABLE_F32 のときだけ有効な命令
    pub f32: bool,
}

include!(concat!(env!("OUT_DIR"), "/opcodes_gen.rs"));

/// opcode 番号から引く。未定義なら None。
pub fn by_code(code: u8) -> Option<&'static OpInfo> {
    OPCODES.iter().find(|o| o.code == code)
}

/// 名前から引く（大文字小文字は区別しない）。
pub fn by_name(name: &str) -> Option<&'static OpInfo> {
    OPCODES.iter().find(|o| o.name.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_match_spec() {
        // spec/bytecode.md §1：コア 92 個、f32 10 個
        assert_eq!(OPCODES.iter().filter(|o| !o.f32).count(), 92);
        assert_eq!(OPCODES.iter().filter(|o| o.f32).count(), 10);
    }

    #[test]
    fn codes_unique() {
        let mut seen = [false; 256];
        for o in OPCODES {
            assert!(!seen[o.code as usize], "duplicate opcode {:#04x}", o.code);
            seen[o.code as usize] = true;
        }
    }

    #[test]
    fn lookup() {
        assert_eq!(by_name("tswitch").unwrap().code, op::TSWITCH);
        assert_eq!(by_code(0x48).unwrap().name, "CALL");
        assert!(by_code(0x71).is_none());
    }
}
