//! 型（DESIGN.md §4.2）と、VM と同じ規則で行う定数畳み込み
//!
//! 値はスタック上のセルと同じ 32bit の形（狭い整数型は拡張済み、f32 はビット列、bool は 0/1）で持つ。
//! 畳み込みは spec/bytecode.md §4・§5 の命令の意味をそのまま写す（ラップアラウンド、シフト量の下位5bitなど）。

use ppstools::opcodes::op;

use crate::ast::BinOp;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ty {
    Bool,
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    Arr(Box<Ty>, u32),
    Struct(usize),
    /// enum（番号と中身の整数型。DESIGN.md §4.7）
    Enum(usize, Box<Ty>),
    /// 参照 &T・&mut T（T は配列か構造体。1 セル）
    Ref(Box<Ty>, bool),
    /// スライス &[T]・&mut [T]（ref と要素数の 2 セル）
    Slice(Box<Ty>, bool),
    /// 関数の値 fn(T...) -> R（関数番号。メモリ上は u16。DESIGN.md §4.7）
    Fn(Vec<Ty>, Option<Box<Ty>>),
    /// Result<T, E>（2 セル：タグ 0=Ok・1=Err、値。T・E は 1 セルの型。DESIGN.md §10.13）
    Result(Box<Ty>, Box<Ty>),
}

static FN_REPR: Ty = Ty::U16;

impl Ty {
    pub fn from_name(s: &str) -> Option<Ty> {
        Some(match s {
            "bool" => Ty::Bool,
            "i8" => Ty::I8,
            "u8" => Ty::U8,
            "i16" => Ty::I16,
            "u16" => Ty::U16,
            "i32" => Ty::I32,
            "u32" => Ty::U32,
            "f32" => Ty::F32,
            // str は &[u8] の別名（DESIGN.md §4.8）
            "str" => Ty::Slice(Box::new(Ty::U8), false),
            _ => return None,
        })
    }

    /// 型コード（spec/bytecode.md §6 の sig）。ネイティブ関数に使える型だけ。
    pub fn code(&self) -> u8 {
        use ppstools::module::tcode;
        if let Ty::Slice(e, m) = self {
            return if *m { 0x80 } else { 0x40 } + e.code();
        }
        match self.repr() {
            Ty::Bool => tcode::BOOL,
            Ty::I8 => tcode::I8,
            Ty::U8 => tcode::U8,
            Ty::I16 => tcode::I16,
            Ty::U16 => tcode::U16,
            Ty::I32 => tcode::I32,
            Ty::U32 => tcode::U32,
            Ty::F32 => tcode::F32,
            _ => unreachable!("aggregate in native signature"),
        }
    }

    /// 値の表現の型（enum はその中身の整数型、ほかはそのもの）
    pub fn repr(&self) -> &Ty {
        match self {
            Ty::Enum(_, r) => r,
            Ty::Fn(..) => &FN_REPR,
            t => t,
        }
    }

    pub fn is_int(&self) -> bool {
        matches!(self, Ty::I8 | Ty::U8 | Ty::I16 | Ty::U16 | Ty::I32 | Ty::U32)
    }

    pub fn is_signed(&self) -> bool {
        matches!(self, Ty::I8 | Ty::I16 | Ty::I32)
    }

    /// 値としてスタックに積める 1 セルの型（bool・整数・f32・enum・関数の値）
    pub fn is_scalar(&self) -> bool {
        self.is_int() || matches!(self, Ty::Bool | Ty::F32 | Ty::Enum(..) | Ty::Fn(..))
    }

    /// 引数・ローカル・戻り値・スカラーのグローバルに置ける型（スカラー・参照・スライス）
    pub fn is_value(&self) -> bool {
        self.is_scalar() || matches!(self, Ty::Ref(..) | Ty::Slice(..) | Ty::Result(..))
    }

    /// str（&[u8]・&mut [u8]）か
    pub fn is_bytes(&self) -> bool {
        matches!(self, Ty::Slice(e, _) if **e == Ty::U8)
    }

    /// 値のセル数（スライスは 2）
    pub fn cells(&self) -> u32 {
        if matches!(self, Ty::Slice(..) | Ty::Result(..)) {
            2
        } else {
            1
        }
    }

    pub fn is_aggregate(&self) -> bool {
        matches!(self, Ty::Arr(..) | Ty::Struct(_))
    }

    /// 整数型の値の範囲
    pub fn range(&self) -> (i64, i64) {
        match self {
            Ty::I8 => (i8::MIN as i64, i8::MAX as i64),
            Ty::U8 => (0, u8::MAX as i64),
            Ty::I16 => (i16::MIN as i64, i16::MAX as i64),
            Ty::U16 => (0, u16::MAX as i64),
            Ty::I32 => (i32::MIN as i64, i32::MAX as i64),
            Ty::U32 => (0, u32::MAX as i64),
            _ => unreachable!("range of non-integer type"),
        }
    }

    /// スカラーのメモリ上のサイズ
    pub fn scalar_size(&self) -> u32 {
        match self.repr() {
            Ty::Bool | Ty::I8 | Ty::U8 => 1,
            Ty::I16 | Ty::U16 => 2,
            _ => 4,
        }
    }

    /// 狭い整数型の拡張命令（スタック上の不変条件を保つ。spec/bytecode.md §1）
    pub fn ext_op(&self) -> Option<u8> {
        match self.repr() {
            Ty::I8 => Some(op::SEXT8),
            Ty::U8 => Some(op::ZEXT8),
            Ty::I16 => Some(op::SEXT16),
            Ty::U16 => Some(op::ZEXT16),
            _ => None,
        }
    }

    pub fn load_op(&self) -> u8 {
        match self.repr() {
            Ty::Bool | Ty::U8 => op::LD8_U,
            Ty::I8 => op::LD8_S,
            Ty::U16 => op::LD16_U,
            Ty::I16 => op::LD16_S,
            _ => op::LD32,
        }
    }

    pub fn store_op(&self) -> u8 {
        match self.scalar_size() {
            1 => op::ST8,
            2 => op::ST16,
            _ => op::ST32,
        }
    }
}

/// 狭い型の幅で切り詰めて拡張する（SEXT* / ZEXT* と同じ）
pub fn normalize(ty: &Ty, v: u32) -> u32 {
    match ty.repr() {
        Ty::I8 => v as u8 as i8 as i32 as u32,
        Ty::U8 => v & 0xFF,
        Ty::I16 => v as u16 as i16 as i32 as u32,
        Ty::U16 => v & 0xFFFF,
        _ => v,
    }
}

/// セルの値を、その型の数としての値にする
pub fn cell_value(ty: &Ty, v: u32) -> i64 {
    if ty.repr().is_signed() {
        v as i32 as i64
    } else {
        v as i64
    }
}

/// 二項演算の畳み込み。ty はオペランドの型。0 除算は Err。
pub fn fold_bin(o: BinOp, ty: &Ty, a: u32, b: u32) -> Result<u32, &'static str> {
    if *ty == Ty::F32 {
        let (x, y) = (f32::from_bits(a), f32::from_bits(b));
        return Ok(match o {
            BinOp::Add => (x + y).to_bits(),
            BinOp::Sub => (x - y).to_bits(),
            BinOp::Mul => (x * y).to_bits(),
            BinOp::Div => (x / y).to_bits(),
            BinOp::Eq => (x == y) as u32,
            BinOp::Ne => (x != y) as u32,
            BinOp::Lt => (x < y) as u32,
            BinOp::Le => (x <= y) as u32,
            BinOp::Gt => (x > y) as u32,
            BinOp::Ge => (x >= y) as u32,
            _ => unreachable!("f32 operator {o:?}"),
        });
    }
    let s = ty.is_signed();
    let (sa, sb) = (a as i32, b as i32);
    let r = match o {
        BinOp::Add => a.wrapping_add(b),
        BinOp::Sub => a.wrapping_sub(b),
        BinOp::Mul => a.wrapping_mul(b),
        BinOp::Div | BinOp::Rem if b == 0 => return Err("division by zero"),
        BinOp::Div if s => sa.wrapping_div(sb) as u32,
        BinOp::Div => a / b,
        BinOp::Rem if s => sa.wrapping_rem(sb) as u32,
        BinOp::Rem => a % b,
        BinOp::And => a & b,
        BinOp::Or => a | b,
        BinOp::Xor => a ^ b,
        BinOp::Shl => a << (b & 31),
        BinOp::Shr if s => (sa >> (b & 31)) as u32,
        BinOp::Shr => a >> (b & 31),
        BinOp::Eq => return Ok((a == b) as u32),
        BinOp::Ne => return Ok((a != b) as u32),
        BinOp::Lt => return Ok(if s { sa < sb } else { a < b } as u32),
        BinOp::Le => return Ok(if s { sa <= sb } else { a <= b } as u32),
        BinOp::Gt => return Ok(if s { sa > sb } else { a > b } as u32),
        BinOp::Ge => return Ok(if s { sa >= sb } else { a >= b } as u32),
        BinOp::AndAnd | BinOp::OrOr => unreachable!(),
    };
    Ok(normalize(ty, r))
}

/// `as` の畳み込み（コード生成の cast と同じ規則）
pub fn fold_cast(from: &Ty, to: &Ty, v: u32) -> u32 {
    match (from, to) {
        (Ty::F32, Ty::F32) => v,
        (Ty::F32, _) => normalize(to, f32::from_bits(v) as i32 as u32), // F2I は飽和、NaN は0
        (Ty::U32, Ty::F32) => (v as f32).to_bits(),
        (_, Ty::F32) => (v as i32 as f32).to_bits(),
        _ => normalize(to, v),
    }
}

/// 整数型 from の値がすべて整数型 to で表せるか（表せれば拡張命令は要らない）
pub fn int_subset(from: &Ty, to: &Ty) -> bool {
    let (a, b) = from.range();
    let (c, d) = to.range();
    c <= a && b <= d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_like_the_vm() {
        assert_eq!(fold_bin(BinOp::Add, &Ty::U8, 200, 100), Ok(44));
        assert_eq!(fold_bin(BinOp::Add, &Ty::I8, 127, 1), Ok((-128i32) as u32));
        assert_eq!(fold_bin(BinOp::Div, &Ty::I32, i32::MIN as u32, (-1i32) as u32), Ok(i32::MIN as u32));
        assert_eq!(fold_bin(BinOp::Rem, &Ty::I32, i32::MIN as u32, (-1i32) as u32), Ok(0));
        assert_eq!(fold_bin(BinOp::Shl, &Ty::I32, 1, 33), Ok(2));
        assert_eq!(fold_bin(BinOp::Shr, &Ty::I32, (-8i32) as u32, 1), Ok((-4i32) as u32));
        assert!(fold_bin(BinOp::Div, &Ty::U32, 1, 0).is_err());
    }

    #[test]
    fn casts() {
        assert_eq!(fold_cast(&Ty::I32, &Ty::U8, 300), 44);
        assert_eq!(fold_cast(&Ty::I8, &Ty::U16, (-1i32) as u32), 0xFFFF);
        assert_eq!(fold_cast(&Ty::F32, &Ty::I32, f32::NAN.to_bits()), 0);
        assert_eq!(fold_cast(&Ty::F32, &Ty::I32, 3e10f32.to_bits()), i32::MAX as u32);
        assert_eq!(fold_cast(&Ty::U32, &Ty::F32, 0xFFFF_FFFF), 4294967296.0f32.to_bits());
    }
}
