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
}

impl TypeExpr {
    pub fn pos(&self) -> Pos {
        match self {
            TypeExpr::Named(_, p)
            | TypeExpr::Array(_, _, p)
            | TypeExpr::Ref(_, _, p)
            | TypeExpr::Slice(_, _, p)
            | TypeExpr::Fn(_, _, p) => *p,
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
    /// f"..."（print・println の引数だけ。DESIGN.md §4.8）
    FStr(Vec<FPartE>),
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
}

/// f"..." の部分
#[derive(Clone, Debug)]
pub enum FPartE {
    Lit(Vec<u8>),
    Expr(Expr),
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
    Var { name: String, name_pos: Pos, ty: Option<TypeExpr>, init: Option<Expr> },
    Assign { target: Expr, op: Option<BinOp>, value: Expr },
    Expr(Expr),
    If { cond: Expr, then: Block, els: Option<Box<Stmt>> },
    While { cond: Expr, body: Block },
    /// for VAR in START..END / START..=END
    For { var: String, var_pos: Pos, start: Expr, end: Expr, inclusive: bool, body: Block },
    Loop(Block),
    /// match SUBJECT { arms }（else の腕は最後に 1 つまで）
    Match { subject: Expr, arms: Vec<Arm>, els: Option<Block> },
    Break,
    Continue,
    Return(Option<Expr>),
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
    Const { ty: Option<TypeExpr>, init: Expr },
    Var { ty: Option<TypeExpr>, init: Option<Expr>, export: bool },
    Struct { fields: Vec<Param> },
    /// enum NAME[: REPR] { A, B = expr, ... }
    Enum { repr: Option<TypeExpr>, variants: Vec<(String, Pos, Option<Expr>)> },
    Extern { params: Vec<Param>, ret: Option<TypeExpr> },
    Fn { params: Vec<Param>, ret: Option<TypeExpr>, body: Block, export: bool },
}

#[derive(Clone, Debug)]
pub struct Decl {
    pub name: String,
    pub pos: Pos,
    pub kind: DeclKind,
}
