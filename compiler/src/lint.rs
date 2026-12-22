//! 警告（エラーではない注意。`pps check`・`pps build` が標準エラーに `file:line:col: warning: ...` と出す）
//!
//! 構文木だけを見る単純な検査で、誤って警告しないことを優先する（あやしいときは出さない）：
//! - 使われないローカル変数：宣言のあと、同じ関数の中で一度も名前が現れない `var`（`_` で始まる名前は除く）
//! - 到達しない文：`return`・`break`・`continue`・`trap(...)` の直後の、同じ並びの文

use crate::ast::*;
use crate::diag::{Diag, Pos};
use std::collections::HashSet;

/// 警告を集める。`decls` は parse した宣言（ジェネリクスの雛形もそのまま 1 つ）
pub fn lint(decls: &[Decl]) -> Vec<Diag> {
    let mut out = Vec::new();
    for d in decls {
        if let DeclKind::Fn { body, .. } = &d.kind {
            let mut vars: Vec<(String, Pos)> = Vec::new();
            let mut used: HashSet<String> = HashSet::new();
            block(body, &mut vars, &mut used, &mut out);
            for (n, p) in vars {
                if !used.contains(&n) && !n.starts_with('_') && !n.starts_with('$') {
                    out.push(Diag::new(p, format!("unused variable '{n}' (prefix the name with '_' to silence this)")));
                }
            }
        }
    }
    out.sort_by_key(|d| (d.pos.file, d.pos.line, d.pos.col));
    out.dedup_by_key(|d| d.pos);
    out
}

fn ends_flow(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Return(_) | StmtKind::Break(_) | StmtKind::Continue(_) => true,
        StmtKind::Expr(Expr { kind: ExprKind::Call(n, _), .. }) => n == "trap",
        _ => false,
    }
}

fn block(b: &Block, vars: &mut Vec<(String, Pos)>, used: &mut HashSet<String>, out: &mut Vec<Diag>) {
    for (i, s) in b.stmts.iter().enumerate() {
        if i > 0 && ends_flow(&b.stmts[i - 1]) && s.pos.line != 0 {
            out.push(Diag::new(s.pos, "unreachable code"));
        }
        stmt(s, vars, used, out);
    }
}

fn stmt(s: &Stmt, vars: &mut Vec<(String, Pos)>, used: &mut HashSet<String>, out: &mut Vec<Diag>) {
    match &s.kind {
        StmtKind::Var { name, name_pos, init, .. } => {
            // `match r { Ok(v) => ... }` の v・e はパーサーが `var v = $ok_val(..)` に書き換えたもの。使わなくても名前は要るので警告しない
            let binder = matches!(init, Some(Expr { kind: ExprKind::Call(f, _), .. }) if f.starts_with('$'));
            if !binder {
                vars.push((name.clone(), *name_pos));
            }
            if let Some(e) = init {
                expr(e, used);
            }
        }
        StmtKind::Assign { target, value, .. } => {
            expr(target, used);
            expr(value, used);
        }
        StmtKind::Expr(e) => expr(e, used),
        StmtKind::If { cond, then, els } => {
            expr(cond, used);
            block(then, vars, used, out);
            if let Some(e) = els {
                stmt(e, vars, used, out);
            }
        }
        StmtKind::While { cond, body } => {
            expr(cond, used);
            block(body, vars, used, out);
        }
        StmtKind::For { start, end, body, .. } => {
            expr(start, used);
            expr(end, used);
            block(body, vars, used, out);
        }
        StmtKind::Loop(b) | StmtKind::Block(b) => block(b, vars, used, out),
        StmtKind::Match { subject, arms, els } => {
            expr(subject, used);
            for a in arms {
                for (p, _) in &a.pats {
                    match p {
                        Pat::Value(e) => expr(e, used),
                        Pat::Range(a, b) => {
                            expr(a, used);
                            expr(b, used);
                        }
                    }
                }
                block(&a.body, vars, used, out);
            }
            if let Some(b) = els {
                block(b, vars, used, out);
            }
        }
        StmtKind::Labeled(_, _, inner) => stmt(inner, vars, used, out),
        StmtKind::Return(e) => {
            if let Some(e) = e {
                expr(e, used);
            }
        }
        StmtKind::Break(_) | StmtKind::Continue(_) | StmtKind::Yield => {}
    }
}

fn expr(e: &Expr, used: &mut HashSet<String>) {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Hidden(_) => {}
        ExprKind::FStr(parts) => {
            for p in parts {
                if let FPartE::Expr(x, _) = p {
                    expr(x, used);
                }
            }
        }
        ExprKind::If(a, b, c) => {
            expr(a, used);
            expr(b, used);
            expr(c, used);
        }
        ExprKind::Ident(n) => {
            used.insert(n.clone());
        }
        ExprKind::Unary(_, a)
        | ExprKind::Cast(a, _)
        | ExprKind::Paren(a)
        | ExprKind::Ref(a, _)
        | ExprKind::Deref(a)
        | ExprKind::Try(a) => expr(a, used),
        ExprKind::Field(a, _) => expr(a, used),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::ArrayRep(a, b) => {
            expr(a, used);
            expr(b, used);
        }
        ExprKind::Call(n, args) => {
            used.insert(n.clone()); // 関数の値の変数を名前で呼ぶこともある
            for a in args {
                expr(a, used);
            }
        }
        ExprKind::CallV(f, args) => {
            expr(f, used);
            for a in args {
                expr(a, used);
            }
        }
        ExprKind::Range(a, lo, hi) => {
            expr(a, used);
            for x in [lo, hi].into_iter().flatten() {
                expr(x, used);
            }
        }
        ExprKind::ArrayLit(es) => {
            for x in es {
                expr(x, used);
            }
        }
        ExprKind::StructLit(_, fs) => {
            for (_, _, x) in fs {
                expr(x, used);
            }
        }
    }
}
