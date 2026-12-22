//! ジェネリクス（DESIGN.md §10.13）：雛形（`fn f<T, const N: u32>`・`struct V<T, const N: u32>`）を、使われた型の引数ごとに
//! 具体的な宣言に書き直す（単相化）。AST の上だけの変換で、VM・モジュール形式は変わらない。
//! コンパイラは、雛形が要る具体化（`Need`）を集めて 1 回止まり、ここで宣言を足して、もう一度最初からコンパイルする。

use std::collections::HashMap;

use crate::ast::*;
use crate::diag::Pos;

/// 足りない具体化：雛形の名前と、正規化した型の引数
#[derive(Clone, Debug)]
pub struct Need {
    pub template: String,
    pub args: Vec<TypeExpr>,
}

/// 具体化の名前（例 `Vec<i32, 16>`）
pub fn inst_name(template: &str, args: &[TypeExpr]) -> String {
    let a: Vec<String> = args.iter().map(canon).collect();
    format!("{template}<{}>", a.join(", "))
}

/// 型の引数の正規の書き方。名前（構造体・enum・scalar）と整数の定数だけでできた形を前提にする
pub fn canon(t: &TypeExpr) -> String {
    match t {
        TypeExpr::Named(n, _) => n.clone(),
        TypeExpr::Const(e) => match &e.kind {
            ExprKind::Int(v) => v.to_string(),
            _ => "?".to_string(),
        },
        TypeExpr::Array(e, n, _) => {
            let n = match &n.kind {
                ExprKind::Int(v) => v.to_string(),
                _ => "?".to_string(),
            };
            format!("[{}; {n}]", canon(e))
        }
        TypeExpr::Ref(x, m, _) => format!("&{}{}", if *m { "mut " } else { "" }, canon(x)),
        TypeExpr::Slice(x, m, _) => format!("&{}[{}]", if *m { "mut " } else { "" }, canon(x)),
        TypeExpr::Fn(ps, r, _) => {
            let ps: Vec<String> = ps.iter().map(canon).collect();
            match r {
                Some(r) => format!("fn({}) -> {}", ps.join(", "), canon(r)),
                None => format!("fn({})", ps.join(", ")),
            }
        }
        TypeExpr::Generic(n, args, _) => inst_name(n, args),
    }
}

/// 雛形 `t` の型の引数 `args` を割り当てた具体的な宣言を作る。引数の数・種類が合わなければ None
pub fn instantiate(t: &Decl, args: &[TypeExpr]) -> Option<Decl> {
    if t.generics.len() != args.len() {
        return None;
    }
    let mut map: HashMap<&str, &TypeExpr> = HashMap::new();
    for (g, a) in t.generics.iter().zip(args) {
        if g.is_const != matches!(a, TypeExpr::Const(_)) {
            return None;
        }
        map.insert(&g.name, a);
    }
    let mut d = t.clone();
    d.name = inst_name(&t.name, args);
    d.generics = Vec::new();
    d.inst = Some((t.name.clone(), args.to_vec()));
    match &mut d.kind {
        DeclKind::Struct { fields } => fields.iter_mut().for_each(|f| ty(&mut f.ty, &map)),
        DeclKind::Fn { params, ret, body, .. } => {
            params.iter_mut().for_each(|p| ty(&mut p.ty, &map));
            if let Some(r) = ret {
                ty(r, &map);
            }
            block(body, &map);
        }
        _ => return None,
    }
    Some(d)
}

type Map<'a> = HashMap<&'a str, &'a TypeExpr>;

fn ty(t: &mut TypeExpr, m: &Map) {
    match t {
        TypeExpr::Named(n, _) => {
            if let Some(a) = m.get(n.as_str()) {
                *t = (*a).clone();
            }
        }
        TypeExpr::Array(e, n, _) => {
            ty(e, m);
            expr(n, m);
        }
        TypeExpr::Ref(x, ..) | TypeExpr::Slice(x, ..) => ty(x, m),
        TypeExpr::Fn(ps, r, _) => {
            ps.iter_mut().for_each(|p| ty(p, m));
            if let Some(r) = r {
                ty(r, m);
            }
        }
        TypeExpr::Generic(_, args, _) => args.iter_mut().for_each(|a| ty(a, m)),
        TypeExpr::Const(e) => expr(e, m),
    }
}

fn block(b: &mut Block, m: &Map) {
    b.stmts.iter_mut().for_each(|s| stmt(s, m));
}

fn stmt(s: &mut Stmt, m: &Map) {
    match &mut s.kind {
        StmtKind::Var { ty: t, init, .. } => {
            if let Some(t) = t {
                ty(t, m);
            }
            if let Some(e) = init {
                expr(e, m);
            }
        }
        StmtKind::Assign { target, value, .. } => {
            expr(target, m);
            expr(value, m);
        }
        StmtKind::Expr(e) => expr(e, m),
        StmtKind::If { cond, then, els } => {
            expr(cond, m);
            block(then, m);
            if let Some(e) = els {
                stmt(e, m);
            }
        }
        StmtKind::While { cond, body } => {
            expr(cond, m);
            block(body, m);
        }
        StmtKind::For { start, end, body, .. } => {
            expr(start, m);
            expr(end, m);
            block(body, m);
        }
        StmtKind::Loop(b) | StmtKind::Block(b) => block(b, m),
        StmtKind::Match { subject, arms, els } => {
            expr(subject, m);
            for a in arms {
                for (p, _) in &mut a.pats {
                    match p {
                        Pat::Value(e) => expr(e, m),
                        Pat::Range(a, b) => {
                            expr(a, m);
                            expr(b, m);
                        }
                    }
                }
                block(&mut a.body, m);
            }
            if let Some(b) = els {
                block(b, m);
            }
        }
        StmtKind::Labeled(_, _, s) => stmt(s, m),
        StmtKind::Return(Some(e)) => expr(e, m),
        StmtKind::Return(None) | StmtKind::Yield | StmtKind::Break(_) | StmtKind::Continue(_) => {}
    }
}

fn expr(e: &mut Expr, m: &Map) {
    let pos = e.pos;
    match &mut e.kind {
        // 整数の型の引数（const N）は、式の中では整数のリテラルになる
        ExprKind::Ident(n) => {
            if let Some(TypeExpr::Const(c)) = m.get(n.as_str()) {
                if let ExprKind::Int(v) = c.kind {
                    e.kind = ExprKind::Int(v);
                    e.pos = pos;
                }
            }
        }
        ExprKind::Cast(x, t) => {
            expr(x, m);
            ty(t, m);
        }
        ExprKind::Unary(_, x)
        | ExprKind::Field(x, _)
        | ExprKind::Paren(x)
        | ExprKind::Ref(x, _)
        | ExprKind::Deref(x)
        | ExprKind::Try(x) => expr(x, m),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::ArrayRep(a, b) => {
            expr(a, m);
            expr(b, m);
        }
        ExprKind::Range(x, a, b) => {
            expr(x, m);
            for y in a.iter_mut().chain(b.iter_mut()) {
                expr(y, m);
            }
        }
        ExprKind::Call(_, xs) | ExprKind::ArrayLit(xs) => xs.iter_mut().for_each(|x| expr(x, m)),
        ExprKind::CallV(f, xs) => {
            expr(f, m);
            xs.iter_mut().for_each(|x| expr(x, m));
        }
        ExprKind::StructLit(_, fs) => fs.iter_mut().for_each(|(_, _, x)| expr(x, m)),
        ExprKind::If(c, a, b) => {
            expr(c, m);
            expr(a, m);
            expr(b, m);
        }
        ExprKind::FStr(ps) => ps.iter_mut().for_each(|p| {
            if let FPartE::Expr(x, _) = p {
                expr(x, m)
            }
        }),
        _ => {}
    }
}

/// 型の引数 `p`（雛形の側の書き方）と、実際の型の引数 `a`（正規の書き方）を突き合わせて、雛形の型パラメーターを決める。
/// 食い違うなら false
pub fn unify(p: &TypeExpr, a: &TypeExpr, params: &[GenParam], binds: &mut HashMap<String, TypeExpr>) -> bool {
    match (p, a) {
        (TypeExpr::Named(n, _), _) if params.iter().any(|g| &g.name == n) => match binds.get(n) {
            Some(prev) => canon(prev) == canon(a),
            None => {
                binds.insert(n.clone(), a.clone());
                true
            }
        },
        (TypeExpr::Ref(x, ..), TypeExpr::Ref(y, ..)) => unify(x, y, params, binds),
        (TypeExpr::Slice(x, ..), TypeExpr::Slice(y, ..)) => unify(x, y, params, binds),
        // &[T] に &[T; N]（配列への参照）を渡す
        (TypeExpr::Slice(x, ..), TypeExpr::Ref(y, ..)) => match &**y {
            TypeExpr::Array(e, ..) => unify(x, e, params, binds),
            _ => true,
        },
        (TypeExpr::Array(x, n, _), TypeExpr::Array(y, m, _)) => {
            if !unify(x, y, params, binds) {
                return false;
            }
            if let ExprKind::Ident(name) = &n.kind {
                if params.iter().any(|g| &g.name == name && g.is_const) {
                    let c = TypeExpr::Const(m.clone());
                    return match binds.get(name) {
                        Some(prev) => canon(prev) == canon(&c),
                        None => {
                            binds.insert(name.clone(), c);
                            true
                        }
                    };
                }
            }
            true
        }
        (TypeExpr::Generic(n1, xs, _), TypeExpr::Generic(n2, ys, _)) if n1 == n2 && xs.len() == ys.len() => {
            xs.iter().zip(ys).all(|(x, y)| unify(x, y, params, binds))
        }
        (TypeExpr::Fn(ps1, r1, _), TypeExpr::Fn(ps2, r2, _)) if ps1.len() == ps2.len() => {
            ps1.iter().zip(ps2).all(|(x, y)| unify(x, y, params, binds))
                && match (r1, r2) {
                    (Some(x), Some(y)) => unify(x, y, params, binds),
                    _ => true,
                }
        }
        _ => true,
    }
}

/// 整数のリテラルの型の引数
pub fn const_arg(v: u64, pos: Pos) -> TypeExpr {
    TypeExpr::Const(Box::new(Expr { kind: ExprKind::Int(v), pos }))
}
