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
}

impl Diag {
    pub fn new(pos: Pos, msg: impl Into<String>) -> Diag {
        Diag { pos, msg: msg.into() }
    }

    /// `file:line:col: error: msg`。`files` は入力ファイル名（`Pos::file` で引く）
    pub fn render<S: AsRef<str>>(&self, files: &[S]) -> String {
        let file = files.get(self.pos.file as usize).map_or("?", |f| f.as_ref());
        format!("{file}:{}:{}: error: {}", self.pos.line, self.pos.col, self.msg)
    }
}

impl fmt::Display for Diag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: error: {}", self.pos.line, self.pos.col, self.msg)
    }
}

pub type Res<T> = Result<T, Diag>;

pub fn err<T>(pos: Pos, msg: impl Into<String>) -> Res<T> {
    Err(Diag::new(pos, msg))
}
