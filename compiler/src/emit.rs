//! 命令列の組み立て：仮ラベル、到達可能性、ジャンプの短縮（rel8 / rel16）、バイト列への符号化
//!
//! 比較＋分岐（BR_*）は rel8 しかないので、届かなければ「比較命令＋JNZ」に戻す。
//! `LDL idx` の直後の `LD32 off` は `LDF32 idx, off` にまとめる（間にラベルがなければ同じ意味）。
//!
//! のぞき穴の最適化（どれも間にラベルがない、隣り合う 2 つの命令だけを見る。意味・トラップの起きる命令は変わらない）：
//! - `STL n` の直後の `LDL n` は `TEEL n` にする
//! - `ADDI8 a; ADDI8 b` は `ADDI8 a+b`（i8 に収まるとき。0 なら両方消す）。`ADDI8 0` は出さない
//! - 何もしない演算を消す：`PUSH_0` ＋ `ADD`・`SUB`・`OR`・`XOR`・`SHL`・`SHR_*`、`PUSH_1` ＋ `MUL`・`DIV_*`、`PUSH_I8 -1` ＋ `AND`
//! - 符号なしの 2 のべき乗での割り算・余り：`PUSH 2^k; DIV_U` は `PUSH k; SHR_U`、`PUSH 2^k; REM_U` は `PUSH 2^k-1; AND`
//! - `PUSH 2^k; MUL` は `PUSH k; SHL`、`PUSH_0; x; SUB`（x は値を 1 つ積むだけの命令）は `x; NEG`
//! - 関数の入口（最初のラベル・ジャンプより前）の `PUSH_0; STL n` は、n が引数でなく、それまでに書いていなければ出さない
//!   （ローカルは 0 で始まる。spec/bytecode.md §1）
//!
//! 符号化のときに、`RET`・`RET1`・`RET2` へ飛ぶ `JMP` はその `RET` にする（スタックはそのままなので同じ意味）。
//!
//! 到達できない位置（return・break などの後）に出そうとした命令は捨てる。
//! 関数末尾の「素通り禁止」（spec/bytecode.md §6 手順6）と「値を返す関数の return 漏れ」
//! （DESIGN.md §4.4）は、この到達可能性で判定する。

use ppstools::opcodes::{self, op, OperandKind};

use crate::diag::Pos;

#[derive(Clone, Copy, Debug)]
pub enum Opnd {
    None,
    Imm(i64),
    Label(usize),
    IncL(u8, i8),
    /// LDF32 idx, off・CALLI n_args, n_ret（u8 が 2 つ）
    LocalOff(u8, u8),
}

#[derive(Clone, Debug)]
enum Item {
    Ins(u8, Opnd),
    Label(usize),
    /// TSWITCH n, default, 表（rel は表の末尾から）
    Switch(usize, Vec<usize>),
}

pub struct Emitter {
    items: Vec<Item>,
    label_used: Vec<bool>,
    label_placed: Vec<bool>,
    /// 今の位置に制御が届くか
    pub reachable: bool,
    /// デバッグ情報：items の添字（その位置から出る命令）とソースの位置（spec/debug.md §1.1）
    marks: Vec<(usize, Pos)>,
    /// 関数の入口の直線部分にいる間の、まだ書いていない（0 のままの）ローカル。None なら入口を過ぎた
    entry_zero: Option<[bool; 256]>,
}

/// 値を 1 つ積むだけで、トラップしない命令か
fn is_push(o: u8) -> bool {
    matches!(
        o,
        op::PUSH_0
            | op::PUSH_1
            | op::PUSH_I8
            | op::PUSH_I16
            | op::PUSH_I32
            | op::PUSH_ROM
            | op::LDL
            | op::LDL0..=op::LDL3
            | op::LDG
            | op::GADDR
            | op::LADDR
    )
}

/// 比較＋分岐か
fn is_br(o: u8) -> bool {
    (op::BR_EQ..=op::BR_GE_U).contains(&o)
}

/// BR_* と同じ条件の比較命令（spec/bytecode.md：番号は比較命令 + 0x50）
pub fn cmp_of_br(o: u8) -> u8 {
    o - (op::BR_EQ - op::EQ)
}

/// 比較命令と同じ条件の BR_*
pub fn br_of_cmp(o: u8) -> u8 {
    debug_assert!((op::EQ..=op::GE_U).contains(&o));
    o + (op::BR_EQ - op::EQ)
}

/// 長いジャンプ → 短いジャンプ（BR_* は短い形がそのもの）
fn short_of(op: u8) -> u8 {
    match op {
        op::JMP => op::JMP_S,
        op::JZ => op::JZ_S,
        op::JNZ => op::JNZ_S,
        o if is_br(o) => o,
        _ => unreachable!("not a jump: {op:#04x}"),
    }
}

impl Default for Emitter {
    fn default() -> Self {
        Emitter {
            items: Vec::new(),
            label_used: Vec::new(),
            label_placed: Vec::new(),
            reachable: true,
            marks: Vec::new(),
            entry_zero: None,
        }
    }
}

impl Emitter {
    pub fn new_label(&mut self) -> usize {
        self.label_used.push(false);
        self.label_placed.push(false);
        self.label_used.len() - 1
    }

    /// もう置いたラベルか（そこへのジャンプは後ろ向き）
    pub fn is_placed(&self, l: usize) -> bool {
        self.label_placed[l]
    }

    /// ラベルを置く。前方からのジャンプで使われていれば、ここは到達可能になる。
    pub fn place(&mut self, l: usize) {
        self.entry_zero = None;
        self.label_placed[l] = true;
        self.items.push(Item::Label(l));
        if self.label_used[l] {
            self.reachable = true;
        }
    }

    /// 次に出す命令のソースの位置を記録する（命令列には影響しない）
    pub fn mark(&mut self, pos: Pos) {
        if self.reachable {
            self.marks.push((self.items.len(), pos));
        }
    }

    /// 関数の入口：ローカル n_args 以降は 0 のまま（引数を宣言した後、本体の前に呼ぶ）
    pub fn begin_body(&mut self, n_args: usize) {
        if self.items.is_empty() {
            let mut z = [true; 256];
            z[..n_args.min(256)].fill(false);
            self.entry_zero = Some(z);
        }
    }

    /// 直前の命令（ラベルでないもの）
    fn last_ins(&self) -> Option<(u8, Opnd)> {
        match self.items.last() {
            Some(Item::Ins(o, a)) => Some((*o, *a)),
            _ => None,
        }
    }

    /// 直前の命令を取り除く（その位置を指すデバッグ情報の記録は、次に出す命令を指すことになる）
    fn pop_ins(&mut self) {
        self.items.pop();
        let n = self.items.len();
        for m in &mut self.marks {
            m.0 = m.0.min(n);
        }
    }

    /// 途中の命令を取り除く（後ろの命令を指すデバッグ情報の記録はずらす）
    fn remove_at(&mut self, i: usize) {
        self.items.remove(i);
        for m in &mut self.marks {
            if m.0 > i {
                m.0 -= 1;
            }
        }
    }

    /// RET・RET1・RET2 へ飛ぶ JMP を、その RET にした命令の並び（スタックはそのままなので同じ意味）
    fn threaded(&self) -> Vec<Item> {
        let mut at = vec![usize::MAX; self.label_used.len()];
        for (i, it) in self.items.iter().enumerate() {
            if let Item::Label(l) = it {
                at[*l] = i;
            }
        }
        let ret_at = |l: usize| {
            self.items.get(at[l]..)?.iter().find_map(|it| match it {
                Item::Label(_) => None,
                Item::Ins(o @ (op::RET | op::RET1 | op::RET2), _) => Some(Some(*o)),
                _ => Some(None),
            })?
        };
        self.items
            .iter()
            .map(|it| match it {
                Item::Ins(op::JMP, Opnd::Label(l)) if at[*l] != usize::MAX => match ret_at(*l) {
                    Some(r) => Item::Ins(r, Opnd::None),
                    None => it.clone(),
                },
                _ => it.clone(),
            })
            .collect()
    }

    /// のぞき穴の最適化。命令を出し終えた（または出さなくてよい）なら true
    fn peephole(&mut self, o: u8, opnd: Opnd) -> bool {
        let Some((lo, la)) = self.last_ins() else {
            return false;
        };
        let local_of = |o: u8, a: Opnd| match (o, a) {
            (op::LDL0..=op::LDL3, _) => Some((o - op::LDL0) as i64),
            (op::LDL, Opnd::Imm(i)) => Some(i),
            _ => None,
        };
        let const_of = |o: u8, a: Opnd| match (o, a) {
            (op::PUSH_0, _) => Some(0u32),
            (op::PUSH_1, _) => Some(1),
            (op::PUSH_I8 | op::PUSH_I16 | op::PUSH_I32, Opnd::Imm(v)) => Some(v as i32 as u32),
            _ => None,
        };
        // STL n; LDL n → TEEL n
        if let (op::STL, Opnd::Imm(n)) = (lo, la) {
            if local_of(o, opnd) == Some(n) {
                *self.items.last_mut().unwrap() = Item::Ins(op::TEEL, Opnd::Imm(n));
                return true;
            }
        }
        // ADDI8 a; ADDI8 b → ADDI8 a+b
        if let ((op::ADDI8, Opnd::Imm(a)), (op::ADDI8, Opnd::Imm(b))) = ((lo, la), (o, opnd)) {
            match a + b {
                0 => self.pop_ins(),
                s @ -128..=127 => *self.items.last_mut().unwrap() = Item::Ins(op::ADDI8, Opnd::Imm(s)),
                _ => return false,
            }
            return true;
        }
        // PUSH_0; x; SUB → x; NEG（x は値を 1 つ積むだけの命令）
        if o == op::SUB && is_push(lo) {
            if let Some(Item::Ins(op::PUSH_0, _)) = self.items.len().checked_sub(2).map(|i| &self.items[i]) {
                self.remove_at(self.items.len() - 2);
                self.push(op::NEG, Opnd::None);
                return true;
            }
        }
        let Some(c) = const_of(lo, la) else {
            return false;
        };
        let identity = match o {
            op::ADD | op::SUB | op::OR | op::XOR | op::SHL | op::SHR_S | op::SHR_U => c == 0,
            op::MUL | op::DIV_S | op::DIV_U => c == 1,
            op::AND => c == u32::MAX,
            _ => false,
        };
        if identity {
            self.pop_ins();
            return true;
        }
        // PUSH 2^k; MUL → PUSH k; SHL（32 ビットで切り捨てるので符号付きでも同じ値）
        if o == op::MUL && c.is_power_of_two() && c > 1 {
            self.pop_ins();
            self.push_const(c.trailing_zeros());
            self.push(op::SHL, Opnd::None);
            return true;
        }
        if matches!(o, op::DIV_U | op::REM_U) && c.is_power_of_two() && c > 1 {
            self.pop_ins();
            if o == op::DIV_U {
                self.push_const(c.trailing_zeros());
                self.push(op::SHR_U, Opnd::None);
            } else {
                self.push_const(c - 1);
                self.push(op::AND, Opnd::None);
            }
            return true;
        }
        false
    }

    fn push(&mut self, o: u8, opnd: Opnd) {
        if !self.reachable {
            return;
        }
        if let (op::ADDI8, Opnd::Imm(0)) = (o, opnd) {
            return;
        }
        if let Some(z) = &mut self.entry_zero {
            match (o, opnd) {
                (op::STL, Opnd::Imm(n)) => {
                    let n = n as usize;
                    if z[n] && matches!(self.items.last(), Some(Item::Ins(op::PUSH_0, _))) {
                        self.pop_ins();
                        return;
                    }
                    z[n] = false;
                }
                (op::TEEL, Opnd::Imm(n)) => z[n as usize] = false,
                (op::INCL, Opnd::IncL(n, _)) => z[n as usize] = false,
                _ => {}
            }
            if matches!(o, op::JMP | op::JZ | op::JNZ | op::TSWITCH) || is_br(o) {
                self.entry_zero = None;
            }
        }
        if self.peephole(o, opnd) {
            return;
        }
        if let (op::LD32, Opnd::Imm(off)) = (o, opnd) {
            let idx = match self.items.last() {
                Some(Item::Ins(l @ op::LDL0..=op::LDL3, _)) => Some(l - op::LDL0),
                Some(Item::Ins(op::LDL, Opnd::Imm(i))) => Some(*i as u8),
                _ => None,
            };
            if let Some(idx) = idx {
                *self.items.last_mut().unwrap() = Item::Ins(op::LDF32, Opnd::LocalOff(idx, off as u8));
                return;
            }
        }
        self.items.push(Item::Ins(o, opnd));
        if matches!(o, op::RET | op::RET1 | op::RET2 | op::JMP | op::TRAP) {
            self.reachable = false;
        }
    }

    pub fn op(&mut self, o: u8) {
        self.push(o, Opnd::None);
    }

    pub fn imm(&mut self, o: u8, v: i64) {
        self.push(o, Opnd::Imm(v));
    }

    /// オペランドが 2 つの u8 の命令（CALLI n_args, n_ret）
    pub fn u8u8(&mut self, o: u8, a: u8, b: u8) {
        self.push(o, Opnd::LocalOff(a, b));
    }

    /// JMP / JZ / JNZ / BR_*（符号化のときに届けば短い版にする）
    pub fn jump(&mut self, o: u8, l: usize) {
        if self.reachable {
            self.label_used[l] = true;
        }
        self.push(o, Opnd::Label(l));
    }

    /// TSWITCH：( i -- )。i < targets.len()（符号なし）なら targets[i] へ、それ以外は default へ
    pub fn switch(&mut self, default: usize, targets: Vec<usize>) {
        debug_assert!(!targets.is_empty() && targets.len() <= 255);
        if !self.reachable {
            return;
        }
        self.label_used[default] = true;
        for &t in &targets {
            self.label_used[t] = true;
        }
        self.items.push(Item::Switch(default, targets));
        self.entry_zero = None;
        self.reachable = false;
    }

    pub fn incl(&mut self, idx: u8, d: i8) {
        self.push(op::INCL, Opnd::IncL(idx, d));
    }

    /// 定数を積む（PUSH_0 / PUSH_1 / PUSH_I8 / PUSH_I16 / PUSH_I32 から最短のもの）
    pub fn push_const(&mut self, bits: u32) {
        let v = bits as i32;
        match v {
            0 => self.op(op::PUSH_0),
            1 => self.op(op::PUSH_1),
            -128..=127 => self.imm(op::PUSH_I8, v as i64),
            -32768..=32767 => self.imm(op::PUSH_I16, v as i64),
            _ => self.imm(op::PUSH_I32, v as i64),
        }
    }

    pub fn ldl(&mut self, idx: u8) {
        match idx {
            0 => self.op(op::LDL0),
            1 => self.op(op::LDL1),
            2 => self.op(op::LDL2),
            3 => self.op(op::LDL3),
            _ => self.imm(op::LDL, idx as i64),
        }
    }

    pub fn ops_used(&self) -> impl Iterator<Item = u8> + '_ {
        self.items.iter().filter_map(|it| match it {
            Item::Ins(o, _) => Some(*o),
            Item::Switch(..) => Some(op::TSWITCH),
            Item::Label(_) => None,
        })
    }

    /// バイト列にする。ジャンプは rel8 で届けば短い版にし、サイズが変わるので収束するまで繰り返す。
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        self.encode_lines().map(|(c, _)| c)
    }

    /// バイト列と、pc（関数の先頭から）→ ソースの位置の表（pc の昇順、同じ pc は後の記録を使う）
    pub fn encode_lines(&self) -> Result<(Vec<u8>, Vec<(u32, Pos)>), String> {
        let items = self.threaded();
        let n = items.len();
        let mut long = vec![false; n];
        let mut label_pos = vec![0i64; self.label_used.len()];
        let mut item_pos = vec![0i64; n];
        loop {
            let mut pc = 0i64;
            for (i, it) in items.iter().enumerate() {
                item_pos[i] = pc;
                match it {
                    Item::Label(l) => label_pos[*l] = pc,
                    Item::Ins(o, opnd) => pc += ins_len(*o, opnd, long[i]) as i64,
                    Item::Switch(_, t) => pc += 4 + 2 * t.len() as i64,
                }
            }
            let mut changed = false;
            for (i, it) in items.iter().enumerate() {
                if let Item::Ins(_, Opnd::Label(l)) = it {
                    if !long[i] {
                        let rel = label_pos[*l] - (item_pos[i] + 2);
                        if !(-128..=127).contains(&rel) {
                            long[i] = true;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }

        let mut out = Vec::new();
        let mut lines = std::collections::BTreeMap::new();
        for &(i, pos) in &self.marks {
            if let Some(&pc) = item_pos.get(i) {
                lines.insert(pc as u32, pos);
            }
        }
        for (i, it) in items.iter().enumerate() {
            if let Item::Switch(d, t) = it {
                let end = item_pos[i] + 4 + 2 * t.len() as i64;
                out.push(op::TSWITCH);
                out.push(t.len() as u8);
                for l in std::iter::once(d).chain(t) {
                    let r = i16::try_from(label_pos[*l] - end)
                        .map_err(|_| "function too large (jump out of range)".to_string())?;
                    out.extend_from_slice(&r.to_le_bytes());
                }
                continue;
            }
            let Item::Ins(o, opnd) = it else { continue };
            match opnd {
                Opnd::Label(l) => {
                    let len = ins_len(*o, opnd, long[i]) as i64;
                    let rel = label_pos[*l] - (item_pos[i] + len);
                    if long[i] {
                        let r = i16::try_from(rel).map_err(|_| "function too large (jump out of range)".to_string())?;
                        if is_br(*o) {
                            out.push(cmp_of_br(*o));
                            out.push(op::JNZ);
                        } else {
                            out.push(*o);
                        }
                        out.extend_from_slice(&r.to_le_bytes());
                    } else {
                        out.push(short_of(*o));
                        out.push(rel as i8 as u8);
                    }
                }
                Opnd::IncL(idx, d) => out.extend_from_slice(&[*o, *idx, *d as u8]),
                Opnd::LocalOff(idx, off) => out.extend_from_slice(&[*o, *idx, *off]),
                Opnd::None => out.push(*o),
                Opnd::Imm(v) => {
                    out.push(*o);
                    let kind = opcodes::by_code(*o).expect("known opcode").operand;
                    match kind {
                        OperandKind::U8 | OperandKind::I8 => out.push(*v as u8),
                        OperandKind::U16 | OperandKind::I16 => out.extend_from_slice(&(*v as u16).to_le_bytes()),
                        OperandKind::I32 => out.extend_from_slice(&(*v as u32).to_le_bytes()),
                        k => unreachable!("immediate for operand kind {k:?}"),
                    }
                }
            }
        }
        // 命令のない位置（関数の末尾）の記録は捨てる
        let lines = lines.into_iter().filter(|&(pc, _)| (pc as usize) < out.len()).collect();
        Ok((out, lines))
    }
}

fn ins_len(o: u8, opnd: &Opnd, long: bool) -> usize {
    match opnd {
        Opnd::Label(_) => match (long, is_br(o)) {
            (false, _) => 2,
            (true, false) => 3,
            (true, true) => 4, // 比較命令＋JNZ rel16
        },
        _ => 1 + opcodes::by_code(o).expect("known opcode").operand.size().expect("fixed size"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relaxes_long_jumps() {
        let mut e = Emitter::default();
        let top = e.new_label();
        let end = e.new_label();
        e.place(top);
        e.jump(op::JZ, end);
        for _ in 0..200 {
            e.op(op::NOP);
        }
        e.jump(op::JMP, top);
        e.place(end);
        e.op(op::RET);
        let code = e.encode().unwrap();
        assert_eq!(code[0], op::JZ); // 200 バイト先は rel8 で届かない
        assert_eq!(code[203], op::JMP);
    }

    #[test]
    fn long_br_falls_back_to_compare_and_jnz() {
        let mut e = Emitter::default();
        let top = e.new_label();
        let end = e.new_label();
        e.place(top);
        e.op(op::LDL0);
        e.op(op::LDL1);
        e.jump(op::BR_LT_S, end);
        for _ in 0..200 {
            e.op(op::NOP);
        }
        e.op(op::LDL0);
        e.op(op::LDL1);
        e.jump(op::BR_NE, top);
        e.place(end);
        e.op(op::RET);
        let code = e.encode().unwrap();
        assert_eq!(&code[2..6], &[op::LT_S, op::JNZ, 206, 0]); // 前方 200 バイト超：比較＋JNZ
        assert_eq!(&code[208..212], &[op::NE, op::JNZ, (-212i16 as u16 & 0xFF) as u8, 0xFF]);
        let mut e = Emitter::default();
        let l = e.new_label();
        e.op(op::LDL0);
        e.op(op::PUSH_1);
        e.jump(op::BR_GE_U, l);
        e.op(op::NOP);
        e.place(l);
        e.op(op::RET);
        assert_eq!(e.encode().unwrap(), vec![op::LDL0, op::PUSH_1, op::BR_GE_U, 1, op::NOP, op::RET]);
    }

    #[test]
    fn ldl_ld32_becomes_ldf32() {
        let mut e = Emitter::default();
        e.op(op::LDL3);
        e.imm(op::LD32, 8);
        e.imm(op::LDL, 9);
        e.imm(op::LD32, 4);
        let l = e.new_label();
        e.op(op::LDL0);
        e.place(l); // ラベルをはさむとまとめない
        e.imm(op::LD32, 0);
        e.op(op::RET1);
        assert_eq!(
            e.encode().unwrap(),
            vec![op::LDF32, 3, 8, op::LDF32, 9, 4, op::LDL0, op::LD32, 0, op::RET1]
        );
    }

    #[test]
    fn unreachable_code_is_dropped() {
        let mut e = Emitter::default();
        e.op(op::RET);
        e.op(op::NOP);
        assert_eq!(e.encode().unwrap(), vec![op::RET]);
    }
}
