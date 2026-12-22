//! エラー報告（`file:line:col: error: ...`、DESIGN.md §5）

use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pos {
    /// 入力ファイルの番号（コマンドラインの指定順、0 から）
    pub file: u16,
    pub line: u32,
    pub col: u32,
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub pos: Pos,
    pub msg: String,
    /// 報告済みのエラーから続いて起きたもの（出さない。上限に達して止めるときにも使う。DESIGN.md §5）
    pub cascade: bool,
}

impl Diag {
    pub fn new(pos: Pos, msg: impl Into<String>) -> Diag {
        Diag { pos, msg: msg.into(), cascade: false }
    }

    /// 出さないエラー（エラーになった宣言を使った、またはエラーの数が上限に達した）
    pub fn cascade() -> Diag {
        Diag { pos: Pos::default(), msg: String::new(), cascade: true }
    }

    /// `file:line:col: error: msg`。`files` は入力ファイル名（`Pos::file` で引く）
    pub fn render<S: AsRef<str>>(&self, files: &[S]) -> String {
        let file = files.get(self.pos.file as usize).map_or("?", |f| f.as_ref());
        format!("{file}:{}:{}: error: {}", self.pos.line, self.pos.col, self.msg)
    }
}

impl Diag {
    /// `file:line:col: warning: msg`（`lint` の警告）
    pub fn render_warning<S: AsRef<str>>(&self, files: &[S]) -> String {
        let file = files.get(self.pos.file as usize).map_or("?", |f| f.as_ref());
        format!("{file}:{}:{}: warning: {}", self.pos.line, self.pos.col, self.msg)
    }
}

impl fmt::Display for Diag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: error: {}", self.pos.line, self.pos.col, self.msg)
    }
}

pub type Res<T> = Result<T, Diag>;

/// エラーの数の既定の上限（`--max-errors N`、DESIGN.md §5）
pub const DEFAULT_MAX_ERRORS: usize = 20;

/// 集めたエラーに 1 つ足す。続いて起きたもの・すでにエラーのある位置のものは足さない。上限に達したら true
pub fn push_diag(errors: &mut Vec<Diag>, d: Diag, max: usize) -> bool {
    if !d.cascade && !errors.iter().any(|e| e.pos == d.pos) {
        errors.push(d);
    }
    errors.len() >= max.max(1)
}

pub fn err<T>(pos: Pos, msg: impl Into<String>) -> Res<T> {
    Err(Diag::new(pos, msg))
}
