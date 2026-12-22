//! 構文木（DESIGN.md §4）

use crate::diag::Pos;

#[derive(Clone, Debug)]
pub enum TypeExpr {
    Named(String, Pos),
    Array(Box<TypeExpr>, Box<Expr>, Pos),
    /// &T・&mut T
    Ref(Box<TypeExpr>, bool, Pos),
    /// &[T]・&mut [T]
    Slice(Box<TypeExpr>, bool, Pos),
    /// fn(T, ...) -> R
    Fn(Vec<TypeExpr>, Option<Box<TypeExpr>>, Pos),
    /// Result<T, E>・Vec<i32, 16> など、型の引数のある型（DESIGN.md §10.13）
    Generic(String, Vec<TypeExpr>, Pos),
    /// 型の引数に書いた整数（`Vec<i32, 16>` の 16）
    Const(Box<Expr>),
}

impl TypeExpr {
    pub fn pos(&self) -> Pos {
        match self {
            TypeExpr::Named(_, p)
            | TypeExpr::Array(_, _, p)
            | TypeExpr::Ref(_, _, p)
            | TypeExpr::Slice(_, _, p)
            | TypeExpr::Fn(_, _, p)
            | TypeExpr::Generic(_, _, p) => *p,
            TypeExpr::Const(e) => e.pos,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    BitNot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Mul,
    Div,
    Rem,
    Add,
    Sub,
    Shl,
    Shr,
    And,
    Xor,
    Or,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
}

impl BinOp {
    pub fn is_cmp(self) -> bool {
        matches!(self, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
    }
    pub fn is_logic(self) -> bool {
        matches!(self, BinOp::AndAnd | BinOp::OrOr)
    }
    pub fn text(self) -> &'static str {
        match self {
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Shl => "<<",
            BinOp::Shr => ">>",
            BinOp::And => "&",
            BinOp::Xor => "^",
            BinOp::Or => "|",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::AndAnd => "&&",
            BinOp::OrOr => "||",
        }
    }
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Int(u64),
    Float(f32),
    Bool(bool),
    Str(Vec<u8>),
    /// f"..."（print・println・format の引数だけ。DESIGN.md §4.8・§4.10）
    FStr(Vec<FPartE>),
    /// if 条件 { 式 } else { 式 }（if 式。DESIGN.md §4.10）
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Ident(String),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Cast(Box<Expr>, TypeExpr),
    Call(String, Vec<Expr>),
    /// 名前でない式の呼び出し（関数の値。`T[i](x)`・`f()(x)`）
    CallV(Box<Expr>, Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    /// x[a..b]・x[a..]・x[..b]（範囲で取り出す。DESIGN.md §4.8）
    Range(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>),
    Field(Box<Expr>, String),
    Paren(Box<Expr>),
    /// &e・&mut e
    Ref(Box<Expr>, bool),
    /// *e（集約型の丸ごとの代入の代入元・代入先だけ）
    Deref(Box<Expr>),
    /// [e1, e2, ...]
    ArrayLit(Vec<Expr>),
    /// [e; N]
    ArrayRep(Box<Expr>, Box<Expr>),
    /// NAME { f: e, ... }
    StructLit(String, Vec<(String, Pos, Expr)>),
    /// e?（Result の Err ならその場で return Err。DESIGN.md §10.13）
    Try(Box<Expr>),
    /// `?` を文の先頭に出して取っておいた値（コンパイラの内部用。hidden_vals の番号）
    Hidden(usize),
}

/// f"..." の部分
#[derive(Clone, Debug)]
pub enum FPartE {
    Lit(Vec<u8>),
    /// `{式}`・`{式:書式}`
    Expr(Expr, Option<FmtSpec>),
}

/// f"..." の `{式:書式}` の書式（DESIGN.md §4.10）。`[0][幅][.桁数][x|X|b]`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FmtSpec {
    /// 幅（右寄せ。足りない分を空白か 0 で埋める）
    pub width: u8,
    /// 0 で埋める（整数だけ）
    pub zero: bool,
    /// 基数（10・16・2）
    pub radix: u8,
    /// 16 進を大文字で書く
    pub upper: bool,
    /// f32 の小数の桁数（0〜9）
    pub prec: Option<u8>,
    /// 書式の位置（`:` の次の文字）
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    /// 閉じ括弧の位置（「return がない」エラーの報告に使う）
    pub end: Pos,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Var {
        name: String,
        name_pos: Pos,
        ty: Option<TypeExpr>,
        init: Option<Expr>,
    },
    Assign {
        target: Expr,
        op: Option<BinOp>,
        value: Expr,
    },
    Expr(Expr),
    If {
        cond: Expr,
        then: Block,
        els: Option<Box<Stmt>>,
    },
    While {
        cond: Expr,
        body: Block,
    },
    /// for VAR in START..END / START..=END
    For {
        var: String,
        var_pos: Pos,
        start: Expr,
        end: Expr,
        inclusive: bool,
        body: Block,
    },
    Loop(Block),
    /// match SUBJECT { arms }（else の腕は最後に 1 つまで）
    Match {
        subject: Expr,
        arms: Vec<Arm>,
        els: Option<Block>,
    },
    /// break・break LABEL
    Break(Option<(String, Pos)>),
    /// continue・continue LABEL
    Continue(Option<(String, Pos)>),
    /// LABEL: while・for・loop（ラベル付きのループ。DESIGN.md §4.10）
    Labeled(String, Pos, Box<Stmt>),
    Return(Option<Expr>),
    /// yield（task の本体の中だけ。DESIGN.md §10.13 の 6）
    Yield,
    Block(Block),
}

/// match のパターン：定数か、整数の範囲 a..=b
#[derive(Clone, Debug)]
pub enum Pat {
    Value(Expr),
    Range(Expr, Expr),
}

#[derive(Clone, Debug)]
pub struct Arm {
    pub pats: Vec<(Pat, Pos)>,
    pub body: Block,
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub ty: TypeExpr,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub enum DeclKind {
    Const {
        ty: Option<TypeExpr>,
        init: Expr,
    },
    Var {
        ty: Option<TypeExpr>,
        init: Option<Expr>,
        export: bool,
    },
    Struct {
        fields: Vec<Param>,
    },
    /// enum NAME[: REPR] { A, B = expr, ... }
    Enum {
        repr: Option<TypeExpr>,
        variants: Vec<(String, Pos, Option<Expr>)>,
    },
    Extern {
        params: Vec<Param>,
        ret: Option<TypeExpr>,
    },
    Fn {
        params: Vec<Param>,
        ret: Option<TypeExpr>,
        body: Block,
        export: bool,
        task: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Decl {
    pub name: String,
    pub pos: Pos,
    pub kind: DeclKind,
    /// 型の引数（`fn f<T, const N: u32>`・`struct V<T, const N: u32>`）。空でなければ雛形で、使われた型ごとに具体化する
    pub generics: Vec<GenParam>,
    /// 雛形から作った具体化なら、雛形の名前と型の引数（コンパイラが作る）
    pub inst: Option<(String, Vec<TypeExpr>)>,
}

#[derive(Clone, Debug)]
pub struct GenParam {
    pub name: String,
    /// `const N: u32`（整数の引数）か
    pub is_const: bool,
    pub pos: Pos,
}
