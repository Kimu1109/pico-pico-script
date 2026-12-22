//! `pps fmt`：`.pico` の整形（DESIGN.md §5.1）
//!
//! 意味を変えないことを最優先にして、空白だけを直す：
//! - 行頭の字下げ（かっこの深さ × 4 スペース。`(` `[` の後ろに続けて書いて桁をそろえた行と、演算子で続く行の深い字下げはそのまま）
//! - 行末の空白を取る。空行は 1 行まで、先頭と末尾の空行は取り、最後は改行 1 つ
//! - `=`・`==`・`&&` などの両側に空白を 1 つ以上、`,` の前は空けず後ろは 1 つ以上、`)` や名前の後の `{` の前に 1 つ
//!
//! 行の折り返し・結合はしない。桁そろえの余分な空白は残す。整形の前後で字句の並びが同じことを確かめ、違えば何も変えない。

use crate::diag::Diag;
use crate::lexer::{self, FPart, Tok, Token};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Word,
    Str,
    Punct,
    /// `//` から行末まで
    Line,
    /// `/* */`（改行を含むことがある）
    Block,
}

struct Piece<'a> {
    kind: Kind,
    text: &'a str,
    /// この部分の直前の空白（改行を含まない）
    space: &'a str,
}

const PUNCTS: &[&str] = &[
    "<<=", ">>=", "..=", "->", "=>", "..", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "+=", "-=", "*=", "/=",
    "%=", "&=", "|=", "^=",
];

/// 両側に空白を入れる記号（単項や型の引数の意味を持たないものだけ）
const SPACED: &[&str] = &[
    "=", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=", ">>=", "=>", "->",
];

/// この記号で行が終わると、次の行は式の続き
const CONTINUES: &[&str] =
    &["=", "+", "-", "*", "/", "%", "&&", "||", "&", "|", "^", "<<", ">>", "==", "!=", "<=", ">=", "<", "+=", "-="];

/// 行ごとに部分に分ける。返すのは行の並びで、行内の部分は順に並ぶ
fn split(src: &str) -> Vec<Vec<Piece<'_>>> {
    let b = src.as_bytes();
    let mut lines: Vec<Vec<Piece>> = vec![Vec::new()];
    let mut i = 0;
    let mut space_start = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            lines.push(Vec::new());
            i += 1;
            space_start = i;
            continue;
        }
        if c == b' ' || c == b'\t' || c == b'\r' {
            i += 1;
            continue;
        }
        let space = &src[space_start..i];
        let start = i;
        let kind = if src[i..].starts_with("//") {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            Kind::Line
        } else if src[i..].starts_with("/*") {
            i = src[i + 2..].find("*/").map_or(b.len(), |n| i + 2 + n + 2);
            Kind::Block
        } else if c == b'"' || c == b'\'' || (c == b'f' && b.get(i + 1) == Some(&b'"')) {
            let q = if c == b'f' { b'"' } else { c };
            i += if c == b'f' { 2 } else { 1 };
            while i < b.len() && b[i] != q && b[i] != b'\n' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i = (i + 1).min(b.len());
            Kind::Str
        } else if c.is_ascii_alphanumeric() || c == b'_' {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            // 小数の `1.5`
            if c.is_ascii_digit() && b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
                i += 1;
                while i < b.len()
                    && (b[i].is_ascii_alphanumeric()
                        || ((b[i] == b'+' || b[i] == b'-') && matches!(b[i - 1], b'e' | b'E')))
                {
                    i += 1;
                }
            }
            Kind::Word
        } else {
            match PUNCTS.iter().find(|p| src[i..].starts_with(**p)) {
                Some(p) => i += p.len(),
                None => i += src[i..].chars().next().map_or(1, char::len_utf8),
            }
            Kind::Punct
        };
        i = i.min(b.len());
        lines.last_mut().unwrap().push(Piece { kind, text: &src[start..i], space });
        space_start = i;
    }
    lines
}

/// 1 行の中の部分の間の空白
fn gap<'a>(prev: &Piece, cur: &Piece<'a>) -> &'a str {
    let p = prev.text;
    let c = cur.text;
    let have = cur.space;
    let one = if have.is_empty() { " " } else { have };
    if cur.kind == Kind::Line {
        return one;
    }
    if cur.kind == Kind::Block || prev.kind == Kind::Block {
        // `f( /* 名前 */ 3)` のようなかっこの内側は、書いたとおりにする
        return if p == "(" || p == "[" || c == ")" || c == "]" || c == "," { have } else { one };
    }
    if c == "," {
        return "";
    }
    if p == "," || (cur.kind == Kind::Punct && SPACED.contains(&c)) || (prev.kind == Kind::Punct && SPACED.contains(&p))
    {
        return one;
    }
    if c == "{" && (p == ")" || prev.kind == Kind::Word) {
        return one;
    }
    have
}

/// 整形する。字句のエラーがあれば返す
pub fn format(src: &str) -> Result<String, Diag> {
    let before = lexer::lex(src)?;
    let lines = split(src);
    // 開いているかっこ：(かっこ, 開いた行, かっこの後ろに同じ行で続きがあるか)
    let mut stack: Vec<(u8, usize, bool)> = Vec::new();
    let mut out = String::new();
    let mut blank = false;
    let mut continued = false;
    for (n, line) in lines.iter().enumerate() {
        if line.is_empty() {
            blank = true;
            continue;
        }
        let orig = line[0].space.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum::<usize>();
        // 行の先頭で閉じるかっこは、先に下ろす
        let closers = line.iter().take_while(|p| matches!(p.text, ")" | "]" | "}")).count();
        let keep = stack.len().saturating_sub(closers);
        // 後ろに続けて書いた `(` `[`（桁そろえの形）は、中の `{}` の字下げに数えない
        let mut levels: Vec<usize> = stack[..keep].iter().filter(|x| x.0 == b'{' || !x.2).map(|x| x.1).collect();
        levels.dedup();
        let mut indent = levels.len() * 4;
        let aligned = closers == 0 && stack.last().is_some_and(|&(k, _, tail)| k != b'{' && tail);
        // 行末のコメントの続きを、字下げして書いたコメントだけの行はそのまま
        let comment_only = line.iter().all(|p| matches!(p.kind, Kind::Line | Kind::Block));
        let after_trailing = n > 0
            && lines[..n]
                .iter()
                .rev()
                .find(|l| !l.is_empty())
                .is_some_and(|l| l.last().is_some_and(|p| p.kind == Kind::Line));
        if aligned || (comment_only && after_trailing && orig > indent) {
            indent = orig;
        } else if continued && closers == 0 {
            indent = if orig > indent { orig } else { indent + 4 };
        }
        if !out.is_empty() && blank {
            out.push('\n');
        }
        blank = false;
        out.extend(std::iter::repeat_n(' ', indent));
        for (k, p) in line.iter().enumerate() {
            if k > 0 {
                out.push_str(gap(&line[k - 1], p));
            }
            if p.kind == Kind::Line {
                out.push_str(p.text.trim_end());
            } else {
                out.push_str(p.text);
            }
        }
        out.push('\n');
        for (k, p) in line.iter().enumerate() {
            match p.text {
                "(" | "[" | "{" if p.kind == Kind::Punct => {
                    let tail = line[k + 1..].iter().any(|x| !matches!(x.kind, Kind::Line | Kind::Block));
                    stack.push((p.text.as_bytes()[0], n, tail));
                }
                ")" | "]" | "}" if p.kind == Kind::Punct => {
                    stack.pop();
                }
                _ => {}
            }
        }
        // `else` や演算子で行が終わったら次は続き（かっこの中はかっこの深さで決まる）
        let last = line.iter().rev().find(|p| !matches!(p.kind, Kind::Line | Kind::Block));
        continued = last.is_some_and(|p| p.kind == Kind::Punct && CONTINUES.contains(&p.text))
            && stack.last().is_none_or(|x| x.0 == b'{');
    }
    // 念のため、字句の並びが変わっていないことを確かめる
    let after = lexer::lex(&out)?;
    if kinds(&before) != kinds(&after) {
        return Err(Diag::new(Default::default(), "pps fmt: internal error (the tokens changed), nothing was written"));
    }
    Ok(out)
}

/// 位置を除いた字句の並び（f"..." の中の式の位置も除く）
fn kinds(toks: &[Token]) -> Vec<String> {
    toks.iter()
        .map(|t| match &t.tok {
            Tok::FStr(parts) => parts
                .iter()
                .map(|p| match p {
                    FPart::Lit(s) => format!("L{s:?}"),
                    FPart::Expr(ts, spec) => {
                        let s = spec.map(|s| (s.width, s.zero, s.radix, s.upper, s.prec));
                        format!("E{:?}{s:?}", kinds(ts))
                    }
                })
                .collect(),
            other => format!("{other:?}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(s: &str) -> String {
        format(s).unwrap()
    }

    #[test]
    fn indent_and_spaces() {
        let got = fmt("\n\nfn f(a: i32,b: i32)->i32{\nif a==b{\n  return a+b   \n\n\n\n}\n\t\treturn -a\n}\n\n\n");
        assert_eq!(
            got,
            "fn f(a: i32, b: i32) -> i32 {\n    if a == b {\n        return a+b\n\n    }\n    return -a\n}\n"
        );
    }

    #[test]
    fn keeps_alignment_and_comments() {
        let src = "const A: u8 = 1   // one\nconst BB: u8 = 2  // two\nfn f() {\n    g(a,\n      b)\n    var x = a &&\n        b\n}\n";
        assert_eq!(fmt(src), src);
    }

    #[test]
    fn brackets_on_one_line_indent_once() {
        let src = "fn f() {\n    g([\n        1,\n        2,\n    ])\n}\n";
        assert_eq!(fmt(src), src);
    }

    #[test]
    fn strings_and_block_comments_are_untouched() {
        let src = "fn f() {\n    println(\"a=1,{ \", f\"x={1+2}\", '{')\n    /* {\n  ( */\n    g()\n}\n";
        assert_eq!(fmt(src), src);
    }

    #[test]
    fn idempotent() {
        let once = fmt("fn f(){var x=1\nx+=2\n}\n");
        assert_eq!(fmt(&once), once);
    }
}
