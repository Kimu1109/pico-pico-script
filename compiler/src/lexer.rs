//! 字句解析（DESIGN.md §4.1）
//!
//! 改行は文の区切りなので `Tok::Newline` として返す。ただし `(` `[` の内側の改行と、
//! 二項演算子・`,`・代入演算子などで終わる行の後の改行は捨てる。

use crate::ast::FmtSpec;
use crate::diag::{Diag, Pos};

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Ident(String),
    Int(u64),
    Float(f32),
    Str(Vec<u8>),
    /// f"..."（DESIGN.md §4.8）：文字列の部分と、`{ }` の中の式のトークン列
    FStr(Vec<FPart>),
    Kw(Kw),
    P(&'static str),
    Newline,
    Eof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kw {
    Const,
    Var,
    Fn,
    Struct,
    Extern,
    Export,
    If,
    Else,
    While,
    Loop,
    Break,
    Continue,
    Return,
    True,
    False,
    As,
    Match,
    Enum,
    For,
    In,
    Mut,
    Task,
    Yield,
}

pub const KEYWORDS: &[(&str, Kw)] = &[
    ("const", Kw::Const),
    ("var", Kw::Var),
    ("fn", Kw::Fn),
    ("struct", Kw::Struct),
    ("extern", Kw::Extern),
    ("export", Kw::Export),
    ("if", Kw::If),
    ("else", Kw::Else),
    ("while", Kw::While),
    ("loop", Kw::Loop),
    ("break", Kw::Break),
    ("continue", Kw::Continue),
    ("return", Kw::Return),
    ("true", Kw::True),
    ("false", Kw::False),
    ("as", Kw::As),
    ("match", Kw::Match),
    ("enum", Kw::Enum),
    ("for", Kw::For),
    ("in", Kw::In),
    ("mut", Kw::Mut),
    ("task", Kw::Task),
    ("yield", Kw::Yield),
];

/// 長いものから順に並べる（最長一致）
const PUNCTS: &[&str] = &[
    "<<=", ">>=", "..=", "->", "=>", "..", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "+=", "-=", "*=", "/=",
    "%=", "&=", "|=", "^=", "+", "-", "*", "/", "%", "&", "|", "^", "~", "!", "<", ">", "=", "(", ")", "[", "]", "{",
    "}", ",", ":", ";", ".", "?",
];

/// この記号で行が終わったら、次の改行は文の区切りにしない
const CONTINUES: &[&str] = &[
    "<<=", ">>=", "..=", "->", "..", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "+=", "-=", "*=", "/=", "%=",
    "&=", "|=",
    // ">" は入れない：`var v: Vec<i32, 4>` のように型の引数を閉じる `>` で行が終わるため（比較は `>` の後で改行しない）
    "^=", "+", "-", "*", "/", "%", "&", "|", "^", "~", "!", "<", "=", ",", ":", ".",
];

/// f"..." の部分
#[derive(Clone, Debug, PartialEq)]
pub enum FPart {
    Lit(Vec<u8>),
    /// `{ }` の中の式（最後は Newline・Eof）と書式（`{式:書式}`、DESIGN.md §4.10）
    Expr(Vec<Token>, Option<FmtSpec>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub pos: Pos,
}

pub fn lex(src: &str) -> Result<Vec<Token>, Diag> {
    lex_file(src, 0)
}

/// `file` は位置（`Pos::file`）に入れる入力ファイルの番号
pub fn lex_file(src: &str, file: u16) -> Result<Vec<Token>, Diag> {
    lex_at(src, Pos { file, line: 1, col: 1 })
}

/// 位置 `start` から始まるものとして読む（f"..." の `{ }` の中の式にも使う）
fn lex_at(src: &str, start: Pos) -> Result<Vec<Token>, Diag> {
    let file = start.file;
    let chars: Vec<char> = src.chars().collect();
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    let mut line = start.line;
    let mut col = start.col;
    let mut depth = 0u32; // ( [ の入れ子

    // 改行を区切りとして出すかどうか
    fn push_newline(out: &mut Vec<Token>, depth: u32, pos: Pos) {
        if depth > 0 {
            return;
        }
        match out.last() {
            None | Some(Token { tok: Tok::Newline, .. }) => {}
            Some(Token { tok: Tok::P(p), .. }) if CONTINUES.contains(p) => {}
            Some(Token { tok: Tok::Kw(Kw::As), .. }) => {}
            _ => out.push(Token { tok: Tok::Newline, pos }),
        }
    }

    while i < chars.len() {
        let c = chars[i];
        let pos = Pos { file, line, col };
        if c == '\n' {
            push_newline(&mut out, depth, pos);
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            col += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            col += 2;
            let mut had_newline = false;
            loop {
                if i >= chars.len() {
                    return Err(Diag::new(pos, "unterminated block comment"));
                }
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    i += 2;
                    col += 2;
                    break;
                }
                if chars[i] == '\n' {
                    line += 1;
                    col = 1;
                    had_newline = true;
                } else {
                    col += 1;
                }
                i += 1;
            }
            if had_newline {
                push_newline(&mut out, depth, pos);
            }
            continue;
        }
        if c == 'f' && chars.get(i + 1) == Some(&'"') {
            let start = i;
            let parts = lex_fstring(&chars, &mut i, pos)?;
            col += (i - start) as u32;
            out.push(Token { tok: Tok::FStr(parts), pos });
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            col += (i - start) as u32;
            let tok = match KEYWORDS.iter().find(|(k, _)| *k == word) {
                Some((_, kw)) => Tok::Kw(*kw),
                None => Tok::Ident(word),
            };
            out.push(Token { tok, pos });
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            let tok = lex_number(&chars, &mut i, pos)?;
            col += (i - start) as u32;
            out.push(Token { tok, pos });
            continue;
        }
        if c == '\'' {
            let start = i;
            let v = lex_char(&chars, &mut i, pos)?;
            col += (i - start) as u32;
            out.push(Token { tok: Tok::Int(v as u64), pos });
            continue;
        }
        if c == '"' {
            let start = i;
            let s = lex_string(&chars, &mut i, pos)?;
            col += (i - start) as u32;
            out.push(Token { tok: Tok::Str(s), pos });
            continue;
        }
        let rest: String = chars[i..(i + 3).min(chars.len())].iter().collect();
        let Some(p) = PUNCTS.iter().find(|p| rest.starts_with(**p)) else {
            return Err(Diag::new(pos, format!("unexpected character '{c}'")));
        };
        match *p {
            "(" | "[" => depth += 1,
            ")" | "]" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if *p == ";" && depth == 0 {
            // `;` は改行と同じ扱い（`[T; N]` の中は区切り記号）
            if !matches!(out.last(), None | Some(Token { tok: Tok::Newline, .. })) {
                out.push(Token { tok: Tok::Newline, pos });
            }
        } else {
            out.push(Token { tok: Tok::P(p), pos });
        }
        i += p.len();
        col += p.len() as u32;
    }
    push_newline(&mut out, 0, Pos { file, line, col });
    out.push(Token { tok: Tok::Eof, pos: Pos { file, line, col } });
    Ok(out)
}

fn lex_number(chars: &[char], i: &mut usize, pos: Pos) -> Result<Tok, Diag> {
    let word_end = |i: usize| {
        let mut j = i;
        while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_') {
            j += 1;
        }
        j
    };
    let start = *i;
    let end = word_end(start);
    let word: String = chars[start..end].iter().collect();

    // 浮動小数：数字 . 数字 [e[+-]数字]
    if !word.starts_with("0x")
        && !word.starts_with("0b")
        && chars.get(end) == Some(&'.')
        && chars.get(end + 1).is_some_and(|c| c.is_ascii_digit())
    {
        let mut j = end + 1;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if matches!(chars.get(j), Some('e' | 'E')) {
            let mut k = j + 1;
            if matches!(chars.get(k), Some('+' | '-')) {
                k += 1;
            }
            if chars.get(k).is_some_and(|c| c.is_ascii_digit()) {
                while k < chars.len() && chars[k].is_ascii_digit() {
                    k += 1;
                }
                j = k;
            } else {
                return Err(Diag::new(pos, "malformed float literal"));
            }
        }
        if j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_') {
            return Err(Diag::new(pos, "malformed float literal"));
        }
        let text: String = chars[start..j].iter().collect();
        if !word.chars().all(|c| c.is_ascii_digit()) {
            return Err(Diag::new(pos, "malformed float literal"));
        }
        let v: f32 = text.parse().map_err(|_| Diag::new(pos, "malformed float literal"))?;
        if !v.is_finite() {
            return Err(Diag::new(pos, "float literal out of range"));
        }
        *i = j;
        return Ok(Tok::Float(v));
    }

    *i = end;
    let (digits, radix) = if let Some(h) = word.strip_prefix("0x") {
        (h, 16)
    } else if let Some(b) = word.strip_prefix("0b") {
        (b, 2)
    } else {
        (word.as_str(), 10)
    };
    let bad = || Diag::new(pos, format!("malformed integer literal '{word}'"));
    if digits.is_empty() || digits.starts_with('_') || digits.ends_with('_') {
        return Err(bad());
    }
    let mut v: u64 = 0;
    for ch in digits.chars() {
        if ch == '_' {
            continue;
        }
        let d = ch.to_digit(radix).ok_or_else(bad)? as u64;
        v = v
            .checked_mul(radix as u64)
            .and_then(|v| v.checked_add(d))
            .filter(|v| *v <= u32::MAX as u64 * 2) // 余裕を持たせ、型の範囲は後で確かめる
            .ok_or_else(|| Diag::new(pos, "integer literal too large"))?;
    }
    Ok(Tok::Int(v))
}

/// エスケープ（`\` の次の文字から）を読む。文字列と文字リテラルで共通
fn lex_escape(chars: &[char], i: &mut usize, pos: Pos, what: &str) -> Result<u8, Diag> {
    let e = chars.get(*i).copied();
    *i += 1;
    Ok(match e {
        Some('n') => b'\n',
        Some('t') => b'\t',
        Some('r') => b'\r',
        Some('\\') => b'\\',
        Some('"') => b'"',
        Some('\'') => b'\'',
        Some('0') => 0,
        Some('x') => {
            let h: String = chars.get(*i..*i + 2).map(|h| h.iter().collect()).unwrap_or_default();
            let v =
                u8::from_str_radix(&h, 16).map_err(|_| Diag::new(pos, format!("bad \\x escape in {what}: \\x{h}")))?;
            *i += 2;
            v
        }
        Some(e) => return Err(Diag::new(pos, format!("unknown escape '\\{e}' in {what}"))),
        None => return Err(Diag::new(pos, format!("unterminated {what}"))),
    })
}

/// 文字リテラル 'a'（DESIGN.md §4.7）：0〜255 の整数定数
fn lex_char(chars: &[char], i: &mut usize, pos: Pos) -> Result<u8, Diag> {
    *i += 1;
    let v = match chars.get(*i).copied() {
        Some('\\') => {
            *i += 1;
            lex_escape(chars, i, pos, "character literal")?
        }
        Some('\'') => return Err(Diag::new(pos, "empty character literal")),
        Some(c) if c.is_ascii() && c != '\n' => {
            *i += 1;
            c as u8
        }
        Some(c) if c != '\n' => {
            return Err(Diag::new(pos, format!("character literal '{c}' is not ASCII (use a \\x escape)")))
        }
        _ => return Err(Diag::new(pos, "unterminated character literal")),
    };
    if chars.get(*i) != Some(&'\'') {
        return Err(Diag::new(pos, "character literal must contain exactly one character"));
    }
    *i += 1;
    Ok(v)
}

fn lex_string(chars: &[char], i: &mut usize, pos: Pos) -> Result<Vec<u8>, Diag> {
    *i += 1;
    let mut s = Vec::new();
    loop {
        let Some(&c) = chars.get(*i) else { return Err(Diag::new(pos, "unterminated string literal")) };
        *i += 1;
        match c {
            '"' => return Ok(s),
            '\n' => return Err(Diag::new(pos, "unterminated string literal")),
            '\\' => s.push(lex_escape(chars, i, pos, "string literal")?),
            c => {
                let mut buf = [0u8; 4];
                s.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
}

/// f"..."（DESIGN.md §4.8）。`{式}` で値を埋め込み、`{{`・`}}` で `{`・`}` を書く。
/// `{ }` の中に文字列リテラルと改行は書けない
fn lex_fstring(chars: &[char], i: &mut usize, pos: Pos) -> Result<Vec<FPart>, Diag> {
    let start = *i;
    *i += 2;
    let mut parts = Vec::new();
    let mut lit = Vec::new();
    loop {
        let Some(&c) = chars.get(*i) else { return Err(Diag::new(pos, "unterminated string literal")) };
        let at = Pos { col: pos.col + (*i - start) as u32, ..pos };
        *i += 1;
        match c {
            '"' => break,
            '\n' => return Err(Diag::new(pos, "unterminated string literal")),
            '\\' => lit.push(lex_escape(chars, i, pos, "string literal")?),
            '{' if chars.get(*i) == Some(&'{') => {
                *i += 1;
                lit.push(b'{');
            }
            '}' if chars.get(*i) == Some(&'}') => {
                *i += 1;
                lit.push(b'}');
            }
            '}' => return Err(Diag::new(at, "a single '}' in f\"...\" must be written as '}}'")),
            '{' => {
                let s = *i;
                loop {
                    match chars.get(*i) {
                        Some('}') => break,
                        Some('"') => {
                            return Err(Diag::new(at, "a string literal cannot be written inside '{ }' of f\"...\""))
                        }
                        None | Some('\n') => return Err(Diag::new(at, "unclosed '{' in f\"...\"")),
                        _ => *i += 1,
                    }
                }
                // 書式の `:`（文字リテラルの中の `:` は除く）
                let mut colon = None;
                let mut k = s;
                while k < *i {
                    match chars[k] {
                        '\'' => {
                            k += 1;
                            while k < *i && chars[k] != '\'' {
                                k += if chars[k] == '\\' { 2 } else { 1 };
                            }
                        }
                        ':' => {
                            colon = Some(k);
                            break;
                        }
                        _ => {}
                    }
                    k += 1;
                }
                let e_end = colon.unwrap_or(*i);
                let text: String = chars[s..e_end].iter().collect();
                let spec = match colon {
                    Some(c) => {
                        let spec_text: String = chars[c + 1..*i].iter().collect();
                        let spos = Pos { col: pos.col + (c + 1 - start) as u32, ..pos };
                        Some(parse_fmt_spec(&spec_text, spos)?)
                    }
                    None => None,
                };
                *i += 1;
                if text.trim().is_empty() {
                    return Err(Diag::new(at, "empty '{ }' in f\"...\" (write '{{' for a '{')"));
                }
                if !lit.is_empty() {
                    parts.push(FPart::Lit(std::mem::take(&mut lit)));
                }
                let toks = lex_at(&text, Pos { col: at.col + 1, ..pos })?;
                parts.push(FPart::Expr(toks, spec));
            }
            c => {
                let mut buf = [0u8; 4];
                lit.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    if !lit.is_empty() {
        parts.push(FPart::Lit(lit));
    }
    Ok(parts)
}

/// 書式 `[0][幅][.桁数][x|X|b]`（DESIGN.md §4.10）。幅は 0〜255、桁数は 0〜9
fn parse_fmt_spec(t: &str, pos: Pos) -> Result<FmtSpec, Diag> {
    let bad = || Diag::new(pos, format!("invalid format spec '{t}' (expected [0][width][.precision][x|X|b])"));
    let b = t.as_bytes();
    let mut k = 0;
    let mut spec = FmtSpec { radix: 10, pos, ..FmtSpec::default() };
    if b.first() == Some(&b'0') {
        spec.zero = true;
        k = 1;
    }
    let ws = k;
    while k < b.len() && b[k].is_ascii_digit() {
        k += 1;
    }
    if k > ws {
        let w: u32 = t[ws..k].parse().map_err(|_| bad())?;
        if w > 255 {
            return Err(Diag::new(pos, format!("format width must be 0..255, found {w}")));
        }
        spec.width = w as u8;
    }
    if k < b.len() && b[k] == b'.' {
        k += 1;
        let ps = k;
        while k < b.len() && b[k].is_ascii_digit() {
            k += 1;
        }
        if k == ps {
            return Err(bad());
        }
        let p: u32 = t[ps..k].parse().unwrap_or(u32::MAX);
        if p > 9 {
            return Err(Diag::new(pos, format!("format precision must be 0..9, found {}", &t[ps..k])));
        }
        spec.prec = Some(p as u8);
    }
    if k < b.len() {
        match b[k] {
            b'x' => spec.radix = 16,
            b'X' => {
                spec.radix = 16;
                spec.upper = true;
            }
            b'b' => spec.radix = 2,
            _ => return Err(bad()),
        }
        k += 1;
    }
    if k != b.len() || t.is_empty() {
        return Err(bad());
    }
    Ok(spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(s: &str) -> Vec<Tok> {
        lex(s).unwrap().into_iter().map(|t| t.tok).collect()
    }

    #[test]
    fn newline_rules() {
        // `x = a` の次の行の `-b` は別の文
        assert_eq!(
            toks("x = a\n-b"),
            vec![
                Tok::Ident("x".into()),
                Tok::P("="),
                Tok::Ident("a".into()),
                Tok::Newline,
                Tok::P("-"),
                Tok::Ident("b".into()),
                Tok::Newline,
                Tok::Eof
            ]
        );
        // 演算子で終わる行と括弧の中は続く
        assert_eq!(toks("a +\nb").len(), 5);
        assert_eq!(toks("f(a,\nb\n)").len(), 8);
    }

    #[test]
    fn chars_and_ranges() {
        assert_eq!(toks("'a' '\\n' '\\x41' '\\''")[..4], [Tok::Int(97), Tok::Int(10), Tok::Int(0x41), Tok::Int(39)]);
        assert!(lex("''").is_err());
        assert!(lex("'ab'").is_err());
        assert!(lex("'é'").is_err());
        assert_eq!(toks("0..n")[..3], [Tok::Int(0), Tok::P(".."), Tok::Ident("n".into())]);
        assert_eq!(toks("1..=9 =>")[..4], [Tok::Int(1), Tok::P("..="), Tok::Int(9), Tok::P("=>")]);
    }

    #[test]
    fn fstrings() {
        let t = toks("f\"a{x}{{b}}{ y + 1 }\"");
        let Tok::FStr(p) = &t[0] else { panic!("{t:?}") };
        assert_eq!(p.len(), 4);
        assert_eq!(p[0], FPart::Lit(b"a".to_vec()));
        assert_eq!(p[2], FPart::Lit(b"{b}".to_vec()));
        let FPart::Expr(e, None) = &p[3] else { panic!() };
        assert_eq!(e[0].tok, Tok::Ident("y".into()));
        assert_eq!(e[0].pos.col, 14);
        let t = toks("f\"{x:05x}{c == ':'}{f:8.2}{y:X}{z:b}\"");
        let Tok::FStr(p) = &t[0] else { panic!("{t:?}") };
        let spec = |k: usize| match &p[k] {
            FPart::Expr(_, s) => s.map(|s| (s.width, s.zero, s.radix, s.upper, s.prec, s.pos.col)),
            _ => panic!(),
        };
        assert_eq!(spec(0), Some((5, true, 16, false, None, 6)));
        assert_eq!(spec(1), None);
        assert_eq!(spec(2), Some((8, false, 10, false, Some(2), 23)));
        assert_eq!(spec(3), Some((0, false, 16, true, None, 30)));
        assert_eq!(spec(4), Some((0, false, 2, false, None, 35)));
        for bad in ["f\"{x:}\"", "f\"{x:y}\"", "f\"{x:5.}\"", "f\"{x:256}\"", "f\"{x:.10}\"", "f\"{x:x5}\""] {
            assert!(lex(bad).is_err(), "{bad}");
        }
        assert_eq!(toks("f\"\"")[0], Tok::FStr(vec![]));
        assert_eq!(toks("f (x)")[0], Tok::Ident("f".into()));
        for bad in ["f\"{\"", "f\"}\"", "f\"{}\"", "f\"{\"a\"}\"", "f\"{x\n}\""] {
            assert!(lex(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn numbers() {
        assert_eq!(toks("1_000 0x7F 0b1010")[..3], [Tok::Int(1000), Tok::Int(127), Tok::Int(10)]);
        assert_eq!(toks("2.5e-3")[0], Tok::Float(2.5e-3));
        assert!(lex("1__").is_err() || lex("1_").is_err());
        assert!(lex("0xZZ").is_err());
    }
}
