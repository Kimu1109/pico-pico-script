//! 関数ごとの抽象実行（spec/bytecode.md §6 手順5・6 と同じ規則）で max_stack を求める。
//! アセンブラとコンパイラが使う。VM 側の検証器（vm/src/verify.c）と規則を揃えること。

use crate::decode::{decode, Operand};
use crate::module::Module;
use crate::opcodes::{op, OperandKind};

/// max_stack の上限（spec/bytecode.md §6 手順6）
pub const MAX_STACK: u8 = 254;

/// 関数 fi のコードを検査し、作業スタックの最大深さを返す。
/// 深さはローカルを含まない（フレーム内の作業値の数）。
pub fn max_stack(m: &Module, fi: usize) -> Result<u8, String> {
    let f = &m.funcs[fi];
    let (start, end) = m.func_range(fi);
    if start >= end {
        return Err("function has no code".into());
    }

    // 手順5：先頭から走査して命令境界を集める
    let mut instrs = Vec::new();
    let mut is_start = vec![false; end - start];
    let mut pc = start;
    while pc < end {
        let ins = decode(&m.code, pc, end)?;
        is_start[pc - start] = true;
        let len = ins.len;
        instrs.push((pc, ins));
        pc += len;
    }
    let index_of = |pc: usize| instrs.binary_search_by_key(&pc, |(p, _)| *p).ok();

    // 関数の末尾を素通りしないこと（最後の命令が RET/RET1/RET2/JMP*/TRAP）
    let (last_pc, last) = instrs.last().unwrap();
    if !matches!(last.info.code, op::RET | op::RET1 | op::RET2 | op::JMP | op::JMP_S | op::TRAP) {
        return Err(format!(
            "{last_pc:#06x}: function must end with RET, RET1, RET2, JMP, JMP_S or TRAP (found {})",
            last.info.name
        ));
    }

    for (pc, ins) in &instrs {
        for t in ins.targets(*pc) {
            if t < start as i64 || t >= end as i64 || !is_start[t as usize - start] {
                return Err(format!(
                    "{pc:#06x}: {} target {t:#06x} is not an instruction in this function",
                    ins.info.name
                ));
            }
        }
        match ins.operand {
            Operand::Int(v) if matches!(ins.info.code, op::LDL | op::STL | op::TEEL) && v >= f.n_locals as i64 => {
                return Err(format!("{pc:#06x}: local {v} out of range (n_locals = {})", f.n_locals));
            }
            Operand::IncL(i, _) | Operand::LocalOff(i, _) if i >= f.n_locals && ins.info.code != op::CALLI => {
                return Err(format!("{pc:#06x}: local {i} out of range (n_locals = {})", f.n_locals));
            }
            _ => {}
        }
        if let Some(k) = [op::LDL0, op::LDL1, op::LDL2, op::LDL3].iter().position(|&c| c == ins.info.code) {
            if k >= f.n_locals as usize {
                return Err(format!("{pc:#06x}: {} out of range (n_locals = {})", ins.info.name, f.n_locals));
            }
        }
    }

    // 手順6：深さの抽象実行
    let mut depth: Vec<Option<i32>> = vec![None; instrs.len()];
    let mut work = vec![(0usize, 0i32)];
    let mut max = 0i32;
    while let Some((i, d)) = work.pop() {
        if let Some(old) = depth[i] {
            if old != d {
                let pc = instrs[i].0;
                return Err(format!("{pc:#06x}: stack depth mismatch at join ({old} vs {d})"));
            }
            continue;
        }
        depth[i] = Some(d);
        let (pc, ins) = &instrs[i];
        let code = ins.info.code;
        let (pops, pushes) = match code {
            op::CALL => {
                let Operand::Int(k) = ins.operand else { unreachable!() };
                let g = m.funcs.get(k as usize).ok_or_else(|| format!("{pc:#06x}: CALL {k}: no such function"))?;
                (g.n_args as i32, g.n_ret as i32)
            }
            op::CALLN => {
                let Operand::Int(k) = ins.operand else { unreachable!() };
                let n = m.natives.get(k as usize).ok_or_else(|| format!("{pc:#06x}: CALLN {k}: no such native"))?;
                (n.n_args as i32, n.n_ret as i32)
            }
            op::CALLI => {
                let Operand::LocalOff(n, r) = ins.operand else { unreachable!() };
                if r > 2 {
                    return Err(format!("{pc:#06x}: CALLI n_ret {r} > 2"));
                }
                (n as i32 + 1, r as i32)
            }
            _ => (ins.info.pops as i32, ins.info.pushes as i32),
        };
        if d < pops {
            return Err(format!("{pc:#06x}: {} needs {pops} value(s), stack has {d}", ins.info.name));
        }
        let nd = d - pops + pushes;
        max = max.max(nd).max(d);

        let next = |w: &mut Vec<(usize, i32)>| -> Result<(), String> {
            match index_of(pc + ins.len) {
                Some(j) => {
                    w.push((j, nd));
                    Ok(())
                }
                None => Err(format!("{pc:#06x}: execution falls off the end of the function")),
            }
        };
        match code {
            op::RET => {
                if d != 0 {
                    return Err(format!("{pc:#06x}: RET with stack depth {d} (must be 0)"));
                }
                if f.n_ret != 0 {
                    return Err(format!("{pc:#06x}: RET in a function that returns a value"));
                }
            }
            op::RET1 | op::RET2 => {
                let want = if code == op::RET1 { 1 } else { 2 };
                if d != want {
                    return Err(format!("{pc:#06x}: {} with stack depth {d} (must be {want})", ins.info.name));
                }
                if f.n_ret as i32 != want {
                    return Err(format!(
                        "{pc:#06x}: {} in a function that returns {} value(s)",
                        ins.info.name, f.n_ret
                    ));
                }
            }
            op::TRAP => {}
            op::JMP | op::JMP_S | op::TSWITCH => {
                for t in ins.targets(*pc) {
                    work.push((index_of(t as usize).unwrap(), nd));
                }
            }
            _ if ins.info.operand == OperandKind::Rel8 || ins.info.operand == OperandKind::Rel16 => {
                // 条件付きの分岐（JZ・JNZ・BR_* など）：飛び先と次の命令
                for t in ins.targets(*pc) {
                    work.push((index_of(t as usize).unwrap(), nd));
                }
                next(&mut work)?;
            }
            _ => next(&mut work)?,
        }
    }
    // VM の検証器は深さ＋1 を 1 バイトに入れるので、254 までしか扱えない
    if max > MAX_STACK as i32 {
        return Err(format!("max stack depth {max} exceeds {MAX_STACK}"));
    }
    Ok(max as u8)
}
