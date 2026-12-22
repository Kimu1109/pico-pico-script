//! 構文解析（再帰下降、式は優先順位クライミング。DESIGN.md §4・§5）

use crate::ast::*;
use crate::diag::{err, push_diag, Diag, Pos, Res};
use crate::lexer::{FPart, Kw, Tok, Token};

/// 構文解析する。最初のエラーで止める
pub fn parse(toks: Vec<Token>) -> Res<Vec<Decl>> {
    let (decls, mut errors) = parse_recover(toks, 1);
    match errors.is_empty() {
        true => Ok(decls),
        false => Err(errors.swap_remove(0)),
    }
}

/// 構文解析する。エラーがあれば区切りまで読み飛ばして続け、`max` 個まで集める（DESIGN.md §5）。
/// エラーがあったときの構文木は、読み飛ばした部分を除いたもの（言語サーバーの解析に使う）
pub fn parse_recover(toks: Vec<Token>, max: usize) -> (Vec<Decl>, Vec<Diag>) {
    let mut p = Parser {
        toks,
        i: 0,
        depth: 0,
        no_struct: false,
        errors: Vec::new(),
        max,
        stopped: false,
        result_match: 0,
        no_generic: false,
    };
    let mut decls = Vec::new();
    loop {
        p.skip_newlines();
        if p.peek() == &Tok::Eof || p.stopped {
            return (decls, p.errors);
        }
        let start = p.i;
        let r = p.decl().and_then(|d| {
            decls.push(d);
            p.end_of_item()
        });
        if let Err(e) = r {
            (p.depth, p.no_struct) = (0, false);
            if p.report(e) {
                return (decls, p.errors);
            }
            p.sync_decl(start);
        }
    }
}

/// トップレベルにだけ書ける予約語（エラーの後、ここから読み直す）
fn top_kw(t: &Tok) -> bool {
    matches!(t, Tok::Kw(Kw::Fn | Kw::Var | Kw::Const | Kw::Struct | Kw::Enum | Kw::Extern | Kw::Export | Kw::Task))
}

struct Parser {
    toks: Vec<Token>,
    i: usize,
    /// 式・ブロックの入れ子の深さ（コンパイラ自身のスタックを守る）
    depth: u32,
    /// if・while・for・match の見出しの式の中（`NAME {` を構造体リテラルにしない）
    no_struct: bool,
    /// 集めたエラーと、その上限
    errors: Vec<Diag>,
    max: usize,
    /// 上限に達した
    stopped: bool,
    /// Result の match が作る名前のない変数の連番
    result_match: u32,
    /// `as` の後ろの型の中（`<` を型の引数の始まりとしない）
    no_generic: bool,
}

/// 入れ子の上限。これより深いソースはエラーにする。
const MAX_DEPTH: u32 = 256;

fn describe(t: &Tok) -> String {
    match t {
        Tok::Ident(s) => format!("identifier '{s}'"),
        Tok::Int(_) | Tok::Float(_) => "number".into(),
        Tok::Str(_) | Tok::FStr(_) => "string literal".into(),
        Tok::Kw(k) => format!("'{}'", format!("{k:?}").to_lowercase()),
        Tok::P(p) => format!("'{p}'"),
        Tok::Newline => "end of line".into(),
        Tok::Eof => "end of file".into(),
    }
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.i].tok
    }
    fn peek_at(&self, n: usize) -> &Tok {
        &self.toks[(self.i + n).min(self.toks.len() - 1)].tok
    }
    fn pos(&self) -> Pos {
        self.toks[self.i].pos
    }
    fn next(&mut self) -> Token {
        let t = self.toks[self.i].clone();
        if self.i + 1 < self.toks.len() {
            self.i += 1;
        }
        t
    }
    fn is_p(&self, p: &str) -> bool {
        matches!(self.peek(), Tok::P(q) if *q == p)
    }
    fn is_kw(&self, k: Kw) -> bool {
        self.peek() == &Tok::Kw(k)
    }
    fn eat_p(&mut self, p: &str) -> bool {
        if self.is_p(p) {
            self.next();
            true
        } else {
            false
        }
    }
    fn unexpected<T>(&self, what: &str) -> Res<T> {
        err(self.pos(), format!("expected {what}, found {}", describe(self.peek())))
    }
    fn expect_p(&mut self, p: &str) -> Res<Pos> {
        if self.is_p(p) {
            Ok(self.next().pos)
        } else {
            self.unexpected(&format!("'{p}'"))
        }
    }
    fn ident(&mut self) -> Res<(String, Pos)> {
        match self.peek().clone() {
            Tok::Ident(s) => {
                let pos = self.next().pos;
                Ok((s, pos))
            }
            _ => self.unexpected("identifier"),
        }
    }
    fn enter(&mut self) -> Res<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return err(self.pos(), "nesting is too deep");
        }
        Ok(())
    }

    /// エラーを記録する。上限に達したら true
    fn report(&mut self, e: Diag) -> bool {
        self.stopped |= e.cascade || push_diag(&mut self.errors, e, self.max);
        self.stopped
    }

    /// toks[start..今] で開いたまま閉じていない `{` の数
    fn open_braces(&self, start: usize) -> i32 {
        self.toks[start..self.i].iter().fold(0, |d, t| match t.tok {
            Tok::P("{") => d + 1,
            Tok::P("}") => d - 1,
            _ => d,
        })
    }

    /// 行の先頭（1 桁目）のトップレベルの予約語か（`(` の中で改行が区切りにならないときも見つける）
    fn at_top_kw(&self) -> bool {
        top_kw(self.peek()) && self.pos().col == 1
    }

    /// 波かっこの中で、閉じ忘れとみなす予約語。`var` は文としても書けるので、1 桁目でもローカル変数とする
    fn at_unclosed_kw(&self) -> bool {
        self.at_top_kw() && !self.is_kw(Kw::Var)
    }

    /// 文のエラーの後：その文で開いた波かっこを閉じた後の、次の文の区切り（改行・`;`）か閉じ波かっこまで読み飛ばす
    fn sync_stmt(&mut self, start: usize) {
        let mut d = self.open_braces(start);
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::Newline if d <= 0 => return,
                Tok::P("}") if d <= 0 => return,
                Tok::P("{") => d += 1,
                Tok::P("}") => d -= 1,
                // その文で開いた波かっこがなければ、1 桁目の `var` からも文を読み直す
                _ if self.at_unclosed_kw() || (d <= 0 && self.at_top_kw()) => return,
                _ => {}
            }
            self.next();
        }
    }

    /// 宣言のエラーの後：次のトップレベルの予約語（行の先頭で、波かっこの外か 1 桁目）まで読み飛ばす
    fn sync_decl(&mut self, start: usize) {
        let mut d = self.open_braces(start);
        loop {
            match self.peek() {
                Tok::Eof => return,
                _ if self.at_top_kw() => return,
                t if top_kw(t) && d <= 0 && self.i > 0 && self.toks[self.i - 1].tok == Tok::Newline => return,
                Tok::P("{") => d += 1,
                Tok::P("}") => d -= 1,
                _ => {}
            }
            self.next();
        }
    }

    fn skip_newlines(&mut self) {
        while self.peek() == &Tok::Newline {
            self.next();
        }
    }
    /// 宣言・文の後ろは改行か `}` か終端
    fn end_of_item(&mut self) -> Res<()> {
        match self.peek() {
            Tok::Newline => {
                self.next();
                Ok(())
            }
            Tok::Eof => Ok(()),
            Tok::P("}") => Ok(()),
            _ => self.unexpected("end of line"),
        }
    }

    // ---- 宣言 ----

    fn decl(&mut self) -> Res<Decl> {
        let pos = self.pos();
        match self.peek() {
            Tok::Kw(Kw::Const) => {
                self.next();
                let (name, pos) = self.ident()?;
                let ty = if self.eat_p(":") { Some(self.ty()?) } else { None };
                self.expect_p("=")?;
                let init = self.expr()?;
                Ok(Decl { name, pos, kind: DeclKind::Const { ty, init }, generics: Vec::new(), inst: None })
            }
            Tok::Kw(Kw::Var) => {
                self.next();
                let (name, pos, ty, init) = self.var_rest()?;
                Ok(Decl {
                    name,
                    pos,
                    kind: DeclKind::Var { ty, init, export: false },
                    generics: Vec::new(),
                    inst: None,
                })
            }
            Tok::Kw(Kw::Struct) => {
                self.next();
                let (name, pos) = self.ident()?;
                let generics = self.generics()?;
                self.expect_p("{")?;
                let mut fields = Vec::new();
                loop {
                    self.skip_newlines();
                    if self.eat_p("}") {
                        break;
                    }
                    let (fname, fpos) = self.ident()?;
                    self.expect_p(":")?;
                    let ty = self.ty()?;
                    fields.push(Param { name: fname, ty, pos: fpos });
                    if !self.eat_p(",") && self.peek() != &Tok::Newline && !self.is_p("}") {
                        return self.unexpected("',' or '}'");
                    }
                }
                Ok(Decl { name, pos, kind: DeclKind::Struct { fields }, generics, inst: None })
            }
            Tok::Kw(Kw::Enum) => {
                self.next();
                let (name, pos) = self.ident()?;
                let repr = if self.eat_p(":") { Some(self.ty()?) } else { None };
                self.expect_p("{")?;
                let mut variants = Vec::new();
                loop {
                    self.skip_newlines();
                    if self.eat_p("}") {
                        break;
                    }
                    let (vname, vpos) = self.ident()?;
                    let v = if self.eat_p("=") { Some(self.expr()?) } else { None };
                    variants.push((vname, vpos, v));
                    if !self.eat_p(",") && self.peek() != &Tok::Newline && !self.is_p("}") {
                        return self.unexpected("',' or '}'");
                    }
                }
                Ok(Decl { name, pos, kind: DeclKind::Enum { repr, variants }, generics: Vec::new(), inst: None })
            }
            Tok::Kw(Kw::Extern) => {
                self.next();
                if !self.is_kw(Kw::Fn) {
                    return self.unexpected("'fn'");
                }
                self.next();
                let (name, pos) = self.ident()?;
                let (params, ret) = self.signature()?;
                Ok(Decl { name, pos, kind: DeclKind::Extern { params, ret }, generics: Vec::new(), inst: None })
            }
            Tok::Kw(Kw::Export) | Tok::Kw(Kw::Fn) | Tok::Kw(Kw::Task) => {
                let export = self.is_kw(Kw::Export);
                if export {
                    self.next();
                    if self.is_kw(Kw::Var) {
                        self.next();
                        let (name, pos, ty, init) = self.var_rest()?;
                        return Ok(Decl {
                            name,
                            pos,
                            kind: DeclKind::Var { ty, init, export: true },
                            generics: Vec::new(),
                            inst: None,
                        });
                    }
                    if !self.is_kw(Kw::Fn) && !self.is_kw(Kw::Task) {
                        return self.unexpected("'fn', 'task' or 'var'");
                    }
                }
                let task = self.is_kw(Kw::Task);
                self.next();
                let (name, pos) = self.ident()?;
                let generics = self.generics()?;
                let sig_pos = self.pos();
                let (params, ret) = self.signature()?;
                if task && (!params.is_empty() || ret.is_some() || !generics.is_empty()) {
                    return err(sig_pos, "a task takes no parameters, returns nothing and cannot be generic");
                }
                let body = self.block()?;
                Ok(Decl { name, pos, kind: DeclKind::Fn { params, ret, body, export, task }, generics, inst: None })
            }
            _ => err(pos, format!("expected a declaration, found {}", describe(self.peek()))),
        }
    }

    /// `<T, U, const N: u32>`（なければ空）
    fn generics(&mut self) -> Res<Vec<GenParam>> {
        let mut out = Vec::new();
        if !self.eat_p("<") {
            return Ok(out);
        }
        loop {
            let is_const = self.is_kw(Kw::Const);
            if is_const {
                self.next();
            }
            let (name, pos) = self.ident()?;
            if is_const {
                self.expect_p(":")?;
                let (t, tpos) = self.ident()?;
                if t != "u32" {
                    return err(tpos, "a const type parameter must be u32 (const N: u32)");
                }
            }
            if out.iter().any(|g: &GenParam| g.name == name) {
                return err(pos, format!("type parameter '{name}' is given more than once"));
            }
            out.push(GenParam { name, is_const, pos });
            if self.eat_p(">") {
                break;
            }
            self.expect_p(",")?;
        }
        Ok(out)
    }

    fn var_rest(&mut self) -> Res<(String, Pos, Option<TypeExpr>, Option<Expr>)> {
        let (name, pos) = self.ident()?;
        let ty = if self.eat_p(":") { Some(self.ty()?) } else { None };
        let init = if self.eat_p("=") { Some(self.expr()?) } else { None };
        if ty.is_none() && init.is_none() {
            return err(pos, format!("variable '{name}' needs a type or an initializer"));
        }
        Ok((name, pos, ty, init))
    }

    fn signature(&mut self) -> Res<(Vec<Param>, Option<TypeExpr>)> {
        self.expect_p("(")?;
        let mut params = Vec::new();
        if !self.eat_p(")") {
            loop {
                let (name, pos) = self.ident()?;
                self.expect_p(":")?;
                let ty = self.ty()?;
                params.push(Param { name, ty, pos });
                if self.eat_p(")") {
                    break;
                }
                self.expect_p(",")?;
                if self.eat_p(")") {
                    break;
                }
            }
        }
        let ret = if self.eat_p("->") { Some(self.ty()?) } else { None };
        Ok((params, ret))
    }

    fn ty(&mut self) -> Res<TypeExpr> {
        if self.is_p("&") {
            // &T・&mut T・&[T]・&mut [T]・&[T; N]
            let pos = self.next().pos;
            let m = self.is_kw(Kw::Mut);
            if m {
                self.next();
            }
            if self.is_p("[") && !self.slice_is_array() {
                self.next();
                self.enter()?;
                let elem = self.ty();
                self.depth -= 1;
                let elem = elem?;
                self.expect_p("]")?;
                return Ok(TypeExpr::Slice(Box::new(elem), m, pos));
            }
            self.enter()?;
            let t = self.ty();
            self.depth -= 1;
            return Ok(TypeExpr::Ref(Box::new(t?), m, pos));
        }
        if self.is_p("[") {
            let pos = self.next().pos;
            self.enter()?;
            let elem = self.ty();
            self.depth -= 1;
            let elem = elem?;
            self.expect_p(";")?;
            let n = self.expr()?;
            self.expect_p("]")?;
            return Ok(TypeExpr::Array(Box::new(elem), Box::new(n), pos));
        }
        if self.is_kw(Kw::Fn) {
            // fn(T, ...) -> R
            let pos = self.next().pos;
            self.expect_p("(")?;
            self.enter()?;
            let r = self.fn_type_rest(pos);
            self.depth -= 1;
            return r;
        }
        match self.peek().clone() {
            Tok::Ident(s) => {
                let pos = self.next().pos;
                if self.is_p("<") && !self.no_generic {
                    self.next();
                    let mut args = Vec::new();
                    loop {
                        if let Tok::Int(v) = self.peek().clone() {
                            let p = self.next().pos;
                            args.push(TypeExpr::Const(Box::new(Expr { kind: ExprKind::Int(v), pos: p })));
                        } else {
                            self.enter()?;
                            let a = self.ty();
                            self.depth -= 1;
                            args.push(a?);
                        }
                        if self.eat_p(">") {
                            break;
                        }
                        // `Vec<Vec<i32, 2>>` の `>>` は 2 つの `>` として読む
                        if self.is_p(">>") {
                            let i = self.i;
                            self.toks[i].tok = Tok::P(">");
                            break;
                        }
                        self.expect_p(",")?;
                    }
                    return Ok(TypeExpr::Generic(s, args, pos));
                }
                Ok(TypeExpr::Named(s, pos))
            }
            _ => self.unexpected("a type"),
        }
    }

    /// `[` の後ろが `T; N]`（配列の型）か `T]`（スライス）か。対応する `]` の手前に深さ 1 の `;` があれば配列
    fn slice_is_array(&self) -> bool {
        let mut depth = 0i32;
        let mut j = 0;
        loop {
            match self.peek_at(j) {
                Tok::P("[") => depth += 1,
                Tok::P("]") => {
                    depth -= 1;
                    if depth == 0 {
                        return false;
                    }
                }
                Tok::P(";") if depth == 1 => return true,
                Tok::Eof | Tok::Newline => return false,
                _ => {}
            }
            j += 1;
        }
    }

    // ---- 文 ----

    fn block(&mut self) -> Res<Block> {
        self.enter()?;
        let b = self.block_inner();
        self.depth -= 1;
        b
    }

    fn block_inner(&mut self) -> Res<Block> {
        self.skip_newlines();
        self.expect_p("{")?;
        let mut stmts = Vec::new();
        loop {
            self.skip_newlines();
            if self.is_p("}") {
                let end = self.next().pos;
                return Ok(Block { stmts, end });
            }
            // 1 桁目のトップレベルの予約語（`var` を除く）は、閉じ波かっこを忘れたものとする
            if self.peek() == &Tok::Eof || self.at_unclosed_kw() {
                return self.unexpected("'}'");
            }
            let (start, depth, no_struct) = (self.i, self.depth, self.no_struct);
            let r = self.stmt().and_then(|s| {
                stmts.push(s);
                self.end_of_item()
            });
            if let Err(e) = r {
                // 文ごとに続ける（DESIGN.md §5）
                (self.depth, self.no_struct) = (depth, no_struct);
                if self.report(e) {
                    return Err(Diag::cascade());
                }
                self.sync_stmt(start);
            }
        }
    }

    fn stmt(&mut self) -> Res<Stmt> {
        let pos = self.pos();
        // 他の言語の癖で `let x = ...`・`int x`・`auto x` と書いたときは、`var` を案内する
        if let Tok::Ident(w) = self.peek() {
            if matches!(w.as_str(), "let" | "auto" | "int") && matches!(self.peek_at(1), Tok::Ident(_)) {
                return err(
                    pos,
                    format!(
                        "'{w}' is not a keyword in pico-pico-script: declare a variable with 'var' (var name = value)"
                    ),
                );
            }
        }
        let kind = match self.peek() {
            Tok::Kw(Kw::Var) => {
                self.next();
                let (name, name_pos, ty, init) = self.var_rest()?;
                StmtKind::Var { name, name_pos, ty, init }
            }
            Tok::Kw(Kw::If) => return self.if_stmt(),
            Tok::Kw(Kw::While) => {
                self.next();
                let cond = self.head_expr()?;
                let body = self.block()?;
                StmtKind::While { cond, body }
            }
            Tok::Kw(Kw::Loop) => {
                self.next();
                StmtKind::Loop(self.block()?)
            }
            Tok::Kw(Kw::For) => {
                self.next();
                let (var, var_pos) = self.ident()?;
                if !self.is_kw(Kw::In) {
                    return self.unexpected("'in'");
                }
                self.next();
                let start = self.head_expr()?;
                let inclusive = if self.eat_p("..") {
                    false
                } else if self.eat_p("..=") {
                    true
                } else {
                    return self.unexpected("'..' or '..='");
                };
                let end = self.head_expr()?;
                let body = self.block()?;
                StmtKind::For { var, var_pos, start, end, inclusive, body }
            }
            Tok::Kw(Kw::Match) => {
                self.next();
                let subject = self.head_expr()?;
                self.skip_newlines();
                self.expect_p("{")?;
                self.skip_newlines();
                if matches!(self.peek(), Tok::Ident(n) if n == "Ok" || n == "Err") && self.peek_at(1) == &Tok::P("(") {
                    return self.result_match(subject, pos);
                }
                let (mut arms, mut els) = (Vec::new(), None);
                loop {
                    self.skip_newlines();
                    if self.eat_p("}") {
                        break;
                    }
                    if els.is_some() {
                        return err(self.pos(), "the 'else' arm must be the last arm");
                    }
                    let is_else = self.is_kw(Kw::Else);
                    let mut pats = Vec::new();
                    if is_else {
                        self.next();
                    } else {
                        loop {
                            let ppos = self.pos();
                            let a = self.expr()?;
                            let p = if self.eat_p("..=") { Pat::Range(a, self.expr()?) } else { Pat::Value(a) };
                            pats.push((p, ppos));
                            if !self.eat_p(",") {
                                break;
                            }
                        }
                    }
                    self.expect_p("=>")?;
                    let body = if self.is_p("{") {
                        self.block()?
                    } else {
                        if self.peek() == &Tok::Newline {
                            return self.unexpected("a statement or '{' on the same line");
                        }
                        self.enter()?;
                        let s = self.stmt();
                        self.depth -= 1;
                        let s = s?;
                        Block { end: s.pos, stmts: vec![s] }
                    };
                    self.end_of_item()?;
                    if is_else {
                        els = Some(body);
                    } else {
                        arms.push(Arm { pats, body });
                    }
                }
                StmtKind::Match { subject, arms, els }
            }
            Tok::Kw(Kw::Break) => {
                self.next();
                StmtKind::Break(self.loop_label()?)
            }
            Tok::Kw(Kw::Continue) => {
                self.next();
                StmtKind::Continue(self.loop_label()?)
            }
            // LABEL: while・for・loop（DESIGN.md §4.10）
            Tok::Ident(name) if self.peek_at(1) == &Tok::P(":") => {
                let name = name.clone();
                self.next();
                self.next();
                if !matches!(self.peek(), Tok::Kw(Kw::While | Kw::For | Kw::Loop)) {
                    return self.unexpected("'while', 'for' or 'loop' after a label");
                }
                self.enter()?;
                let s = self.stmt();
                self.depth -= 1;
                StmtKind::Labeled(name, pos, Box::new(s?))
            }
            Tok::Kw(Kw::Yield) => {
                self.next();
                StmtKind::Yield
            }
            Tok::Kw(Kw::Return) => {
                self.next();
                if matches!(self.peek(), Tok::Newline | Tok::Eof | Tok::P("}")) {
                    StmtKind::Return(None)
                } else {
                    StmtKind::Return(Some(self.expr()?))
                }
            }
            Tok::P("{") => StmtKind::Block(self.block()?),
            Tok::Kw(k @ (Kw::Const | Kw::Fn | Kw::Struct | Kw::Enum | Kw::Extern | Kw::Export | Kw::Task)) => {
                return err(pos, format!("'{}' is only allowed at the top level", format!("{k:?}").to_lowercase()));
            }
            _ => {
                let target = self.expr()?;
                let op = match self.peek() {
                    Tok::P("=") => Some(None),
                    Tok::P("+=") => Some(Some(BinOp::Add)),
                    Tok::P("-=") => Some(Some(BinOp::Sub)),
                    Tok::P("*=") => Some(Some(BinOp::Mul)),
                    Tok::P("/=") => Some(Some(BinOp::Div)),
                    Tok::P("%=") => Some(Some(BinOp::Rem)),
                    Tok::P("&=") => Some(Some(BinOp::And)),
                    Tok::P("|=") => Some(Some(BinOp::Or)),
                    Tok::P("^=") => Some(Some(BinOp::Xor)),
                    Tok::P("<<=") => Some(Some(BinOp::Shl)),
                    Tok::P(">>=") => Some(Some(BinOp::Shr)),
                    _ => None,
                };
                match op {
                    Some(op) => {
                        self.next();
                        let value = self.expr()?;
                        StmtKind::Assign { target, op, value }
                    }
                    None => StmtKind::Expr(target),
                }
            }
        };
        Ok(Stmt { kind, pos })
    }

    /// break・continue の後ろのラベル（同じ行の名前）
    fn loop_label(&mut self) -> Res<Option<(String, Pos)>> {
        match self.peek() {
            Tok::Ident(_) => Ok(Some(self.ident()?)),
            _ => Ok(None),
        }
    }

    /// if 式（DESIGN.md §4.10）：`if 条件 { 式 } else { 式 }`。`else if` を続けられる。else は省略できない
    fn if_expr(&mut self) -> Res<Expr> {
        let pos = self.next().pos; // if
        let cond = self.head_expr()?;
        let a = self.if_expr_branch()?;
        let mut j = 0;
        while self.peek_at(j) == &Tok::Newline {
            j += 1;
        }
        if self.peek_at(j) != &Tok::Kw(Kw::Else) {
            return err(self.pos(), "an 'if' expression needs an 'else' branch");
        }
        self.skip_newlines();
        self.next(); // else
        self.enter()?;
        let b = if self.is_kw(Kw::If) { self.if_expr() } else { self.if_expr_branch() };
        self.depth -= 1;
        let b = b?;
        Ok(Expr { kind: ExprKind::If(Box::new(cond), Box::new(a), Box::new(b)), pos })
    }

    /// if 式の枝 `{ 式 }`（式は 1 つだけ）
    fn if_expr_branch(&mut self) -> Res<Expr> {
        self.skip_newlines();
        self.expect_p("{")?;
        self.skip_newlines();
        let e = self.inner_expr()?;
        self.skip_newlines();
        if !self.is_p("}") {
            return self.unexpected("'}' (an 'if' expression branch holds a single expression)");
        }
        self.next();
        Ok(e)
    }

    fn if_stmt(&mut self) -> Res<Stmt> {
        let pos = self.next().pos; // if
        let cond = self.head_expr()?;
        let then = self.block()?;
        // `}` の次の行の else も受け付ける
        let mut j = 0;
        while self.peek_at(j) == &Tok::Newline {
            j += 1;
        }
        let els = if self.peek_at(j) == &Tok::Kw(Kw::Else) {
            self.skip_newlines();
            let epos = self.next().pos;
            if self.is_kw(Kw::If) {
                Some(Box::new(self.if_stmt()?))
            } else {
                Some(Box::new(Stmt { kind: StmtKind::Block(self.block()?), pos: epos }))
            }
        } else {
            None
        };
        Ok(Stmt { kind: StmtKind::If { cond, then, els }, pos })
    }

    // ---- 式 ----

    pub fn expr(&mut self) -> Res<Expr> {
        self.enter()?;
        let e = self.binary(1);
        self.depth -= 1;
        e
    }

    /// 括弧の中の式（構造体リテラルを書ける）
    fn inner_expr(&mut self) -> Res<Expr> {
        let saved = std::mem::replace(&mut self.no_struct, false);
        let e = self.expr();
        self.no_struct = saved;
        e
    }

    /// 文の見出しの式（後ろに `{` が続くので、構造体リテラルは括弧に入れる）
    /// `match r { Ok(v) => ... Err(e) => ... }`（DESIGN.md §10.13）：
    /// `{ var $m = r; if is_ok($m) { var v = $ok_val($m) ... } else { var e = $err_val($m) ... } }` に書き直す
    fn result_match(&mut self, subject: Expr, pos: Pos) -> Res<Stmt> {
        let mut arms: [Option<(String, Pos, Block)>; 2] = [None, None];
        loop {
            self.skip_newlines();
            if self.eat_p("}") {
                break;
            }
            let apos = self.pos();
            let Tok::Ident(kind) = self.peek().clone() else { return self.unexpected("'Ok(name)' or 'Err(name)'") };
            if kind != "Ok" && kind != "Err" {
                return self.unexpected("'Ok(name)' or 'Err(name)'");
            }
            self.next();
            self.expect_p("(")?;
            let (name, npos) = self.ident()?;
            self.expect_p(")")?;
            self.expect_p("=>")?;
            let body = if self.is_p("{") {
                self.block()?
            } else {
                if self.peek() == &Tok::Newline {
                    return self.unexpected("a statement or '{' on the same line");
                }
                self.enter()?;
                let s = self.stmt();
                self.depth -= 1;
                let s = s?;
                Block { end: s.pos, stmts: vec![s] }
            };
            self.end_of_item()?;
            let k = (kind == "Err") as usize;
            if arms[k].is_some() {
                return err(apos, format!("the '{kind}' arm is given more than once"));
            }
            arms[k] = Some((name, npos, body));
        }
        let [Some(ok), Some(er)] = arms else {
            return err(pos, "a match on a Result needs both an 'Ok(name)' arm and an 'Err(name)' arm");
        };
        self.result_match += 1;
        let m = format!("${}", self.result_match);
        let id = |s: &str| Expr { kind: ExprKind::Ident(s.to_string()), pos };
        let call = |f: &str, x: &str| Expr { kind: ExprKind::Call(f.to_string(), vec![id(x)]), pos };
        let branch = |f: &str, (name, npos, mut body): (String, Pos, Block)| {
            let bind =
                Stmt { kind: StmtKind::Var { name, name_pos: npos, ty: None, init: Some(call(f, &m)) }, pos: npos };
            body.stmts.insert(0, bind);
            body
        };
        let decl = Stmt { kind: StmtKind::Var { name: m.clone(), name_pos: pos, ty: None, init: Some(subject) }, pos };
        let then = branch("$ok_val", ok);
        let els = branch("$err_val", er);
        let end = els.end;
        let cond = call("is_ok", &m);
        let ifs = Stmt {
            kind: StmtKind::If { cond, then, els: Some(Box::new(Stmt { kind: StmtKind::Block(els), pos })) },
            pos,
        };
        Ok(Stmt { kind: StmtKind::Block(Block { stmts: vec![decl, ifs], end }), pos })
    }

    fn head_expr(&mut self) -> Res<Expr> {
        let saved = std::mem::replace(&mut self.no_struct, true);
        let e = self.expr();
        self.no_struct = saved;
        e
    }

    fn binop(&self) -> Option<(BinOp, u8)> {
        let Tok::P(p) = self.peek() else { return None };
        Some(match *p {
            "||" => (BinOp::OrOr, 1),
            "&&" => (BinOp::AndAnd, 2),
            "==" => (BinOp::Eq, 3),
            "!=" => (BinOp::Ne, 3),
            "<" => (BinOp::Lt, 3),
            "<=" => (BinOp::Le, 3),
            ">" => (BinOp::Gt, 3),
            ">=" => (BinOp::Ge, 3),
            "|" => (BinOp::Or, 4),
            "^" => (BinOp::Xor, 5),
            "&" => (BinOp::And, 6),
            "<<" => (BinOp::Shl, 7),
            ">>" => (BinOp::Shr, 7),
            "+" => (BinOp::Add, 8),
            "-" => (BinOp::Sub, 8),
            "*" => (BinOp::Mul, 9),
            "/" => (BinOp::Div, 9),
            "%" => (BinOp::Rem, 9),
            _ => return None,
        })
    }

    fn binary(&mut self, min: u8) -> Res<Expr> {
        let base = self.depth;
        let r = self.binary_chain(min);
        self.depth = base;
        r
    }

    /// 左結合の連なりも木の深さになるので、演算子1つごとに depth を増やす
    fn binary_chain(&mut self, min: u8) -> Res<Expr> {
        let mut lhs = self.cast()?;
        let mut lhs_is_cmp = false;
        while let Some((op, prec)) = self.binop() {
            if prec < min {
                break;
            }
            self.enter()?;
            let pos = self.next().pos;
            if op.is_cmp() && lhs_is_cmp {
                return err(pos, "comparison operators cannot be chained");
            }
            let rhs = self.binary(prec + 1)?;
            lhs_is_cmp = op.is_cmp();
            lhs = Expr { kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), pos };
        }
        Ok(lhs)
    }

    fn cast(&mut self) -> Res<Expr> {
        let mut e = self.unary()?;
        while self.is_kw(Kw::As) {
            let pos = self.next().pos;
            // `x as u8 < y` の `<` を型の引数と読まない
            let saved = std::mem::replace(&mut self.no_generic, true);
            let ty = self.ty();
            self.no_generic = saved;
            let ty = ty?;
            e = Expr { kind: ExprKind::Cast(Box::new(e), ty), pos };
        }
        Ok(e)
    }

    fn unary(&mut self) -> Res<Expr> {
        if self.is_p("&") || self.is_p("*") {
            let deref = self.is_p("*");
            let pos = self.next().pos;
            let m = !deref && self.is_kw(Kw::Mut);
            if m {
                self.next();
            }
            self.enter()?;
            let e = self.unary();
            self.depth -= 1;
            let e = Box::new(e?);
            let kind = if deref { ExprKind::Deref(e) } else { ExprKind::Ref(e, m) };
            return Ok(Expr { kind, pos });
        }
        let op = match self.peek() {
            Tok::P("-") => UnOp::Neg,
            Tok::P("!") => UnOp::Not,
            Tok::P("~") => UnOp::BitNot,
            _ => return self.postfix(),
        };
        let pos = self.next().pos;
        self.enter()?;
        let e = self.unary();
        self.depth -= 1;
        let e = e?;
        Ok(Expr { kind: ExprKind::Unary(op, Box::new(e)), pos })
    }

    fn fn_type_rest(&mut self, pos: Pos) -> Res<TypeExpr> {
        let mut params = Vec::new();
        if !self.eat_p(")") {
            loop {
                params.push(self.ty()?);
                if self.eat_p(")") {
                    break;
                }
                self.expect_p(",")?;
                if self.eat_p(")") {
                    break;
                }
            }
        }
        let ret = if self.eat_p("->") { Some(Box::new(self.ty()?)) } else { None };
        Ok(TypeExpr::Fn(params, ret, pos))
    }

    fn postfix(&mut self) -> Res<Expr> {
        let mut e = self.primary()?;
        loop {
            if self.is_p("[") {
                let pos = self.next().pos;
                // 範囲 x[a..b]・x[a..]・x[..b]（DESIGN.md §4.8）
                let lo = if self.is_p("..") { None } else { Some(self.inner_expr()?) };
                if self.eat_p("..") {
                    let hi = if self.is_p("]") { None } else { Some(Box::new(self.inner_expr()?)) };
                    self.expect_p("]")?;
                    e = Expr { kind: ExprKind::Range(Box::new(e), lo.map(Box::new), hi), pos };
                    continue;
                }
                let Some(idx) = lo else { unreachable!() };
                self.expect_p("]")?;
                e = Expr { kind: ExprKind::Index(Box::new(e), Box::new(idx)), pos };
            } else if self.is_p("?") {
                let pos = self.next().pos;
                e = Expr { kind: ExprKind::Try(Box::new(e)), pos };
            } else if self.is_p(".") {
                let pos = self.next().pos;
                let (f, _) = self.ident()?;
                e = Expr { kind: ExprKind::Field(Box::new(e), f), pos };
            } else if self.is_p("(") {
                self.next();
                let mut args = Vec::new();
                if !self.eat_p(")") {
                    loop {
                        args.push(self.inner_expr()?);
                        if self.eat_p(")") {
                            break;
                        }
                        self.expect_p(",")?;
                        if self.eat_p(")") {
                            break;
                        }
                    }
                }
                let pos = e.pos;
                e = match e.kind {
                    ExprKind::Ident(name) => Expr { kind: ExprKind::Call(name, args), pos },
                    _ => Expr { kind: ExprKind::CallV(Box::new(e), args), pos },
                };
            } else {
                return Ok(e);
            }
        }
    }

    fn primary(&mut self) -> Res<Expr> {
        let pos = self.pos();
        let tok = self.peek().clone();
        if tok == Tok::Kw(Kw::If) {
            return self.if_expr();
        }
        if matches!(tok, Tok::Newline | Tok::Eof | Tok::P(_) | Tok::Kw(_))
            && !matches!(tok, Tok::P("(" | "[") | Tok::Kw(Kw::True | Kw::False))
        {
            return Err(Diag::new(pos, format!("expected an expression, found {}", describe(&tok))));
        }
        self.next();
        let kind = match tok {
            Tok::Int(v) => ExprKind::Int(v),
            Tok::Float(v) => ExprKind::Float(v),
            Tok::Str(s) => ExprKind::Str(s),
            Tok::FStr(parts) => {
                let mut out = Vec::new();
                for part in parts {
                    match part {
                        FPart::Lit(s) => out.push(FPartE::Lit(s)),
                        FPart::Expr(toks, spec) => {
                            let mut p = Parser {
                                toks,
                                i: 0,
                                depth: self.depth,
                                no_struct: false,
                                errors: Vec::new(),
                                max: 1,
                                stopped: false,
                                result_match: 0,
                                no_generic: false,
                            };
                            let e = p.expr()?;
                            p.skip_newlines();
                            if p.peek() != &Tok::Eof {
                                return p.unexpected("'}'");
                            }
                            out.push(FPartE::Expr(e, spec));
                        }
                    }
                }
                ExprKind::FStr(out)
            }
            Tok::Kw(Kw::True) => ExprKind::Bool(true),
            Tok::Kw(Kw::False) => ExprKind::Bool(false),
            Tok::Ident(s) if self.is_p("{") && !self.no_struct => {
                // 構造体リテラル NAME { f: e, ... }（DESIGN.md §4.7）
                self.next();
                let saved = std::mem::replace(&mut self.no_struct, false);
                let mut fields = Vec::new();
                let r = (|| loop {
                    self.skip_newlines();
                    if self.eat_p("}") {
                        return Ok(());
                    }
                    let (f, fpos) = self.ident()?;
                    self.expect_p(":")?;
                    fields.push((f, fpos, self.expr()?));
                    self.skip_newlines();
                    if !self.eat_p(",") && !self.is_p("}") {
                        return self.unexpected("',' or '}'");
                    }
                })();
                self.no_struct = saved;
                r?;
                ExprKind::StructLit(s, fields)
            }
            Tok::Ident(s) => ExprKind::Ident(s),
            Tok::P("(") => {
                let e = self.inner_expr()?;
                self.expect_p(")")?;
                ExprKind::Paren(Box::new(e))
            }
            Tok::P("[") => {
                // 配列リテラル [e1, e2, ...] / [e; N]
                if self.is_p("]") {
                    return err(pos, "an array literal needs at least one element");
                }
                let first = self.inner_expr()?;
                if self.eat_p(";") {
                    let n = self.inner_expr()?;
                    self.expect_p("]")?;
                    ExprKind::ArrayRep(Box::new(first), Box::new(n))
                } else {
                    let mut es = vec![first];
                    while self.eat_p(",") {
                        if self.is_p("]") {
                            break;
                        }
                        es.push(self.inner_expr()?);
                    }
                    self.expect_p("]")?;
                    ExprKind::ArrayLit(es)
                }
            }
            _ => unreachable!(),
        };
        Ok(Expr { kind, pos })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn errors(src: &str) -> Vec<String> {
        let toks = crate::lexer::lex(src).unwrap();
        parse_recover(toks, 20).1.into_iter().map(|e| format!("{}:{}: {}", e.pos.line, e.pos.col, e.msg)).collect()
    }

    #[test]
    fn var_at_column_1_is_a_local_statement() {
        assert_eq!(errors("fn f() {\nvar x = 1\nif x > 0 {\nvar y = x\n}\n}\n"), Vec::<String>::new());
        // 直前の文のエラーの後も、1 桁目の `var` から読み直す
        assert_eq!(errors("fn f() {\n    x = 1 -\nvar y = 2\n}\n"), ["3:1: expected an expression, found 'var'"]);
    }

    #[test]
    fn missing_brace_is_still_reported() {
        assert_eq!(errors("fn f() {\n    g()\n\nfn h() {}\n"), ["4:1: expected '}', found 'fn'"]);
        assert_eq!(errors("fn f() {\n    g()\n\nvar n = 0\n"), ["5:1: expected '}', found end of file"]);
    }
}
