//! デバッグ情報 `.ppd`（spec/debug.md §1）の読み書きと、pc からソースの位置を引く処理

use std::fmt::Write;

/// `.ppb` のファイル全体の FNV-1a 32bit（`ppb` 記録）
pub fn module_hash(bytes: &[u8]) -> u32 {
    bytes.iter().fold(2166136261u32, |h, &b| (h ^ b as u32).wrapping_mul(16777619))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub pc: u32,
    pub file: u16,
    pub line: u32,
    pub col: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ppd {
    pub hash: u32,
    pub files: Vec<String>,
    /// 関数番号の順の（開始 pc、名前）
    pub funcs: Vec<(u32, String)>,
    /// pc の昇順、同じ pc は 1 つ
    pub lines: Vec<Line>,
}

/// pc を引いた結果
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Where<'a> {
    pub func: &'a str,
    /// （ファイル名、行、列）。関数の中で分からなければ None
    pub pos: Option<(&'a str, u32, u32)>,
}

impl Ppd {
    pub fn to_text(&self) -> String {
        let mut s = String::from("ppd 1\n");
        let _ = writeln!(s, "ppb {:08x}", self.hash);
        for (i, f) in self.files.iter().enumerate() {
            let _ = writeln!(s, "file {i} {f}");
        }
        for (i, (pc, name)) in self.funcs.iter().enumerate() {
            let _ = writeln!(s, "func {i} {pc:x} {name}");
        }
        for l in &self.lines {
            let _ = writeln!(s, "line {:x} {} {} {}", l.pc, l.file, l.line, l.col);
        }
        s
    }

    pub fn parse(text: &str) -> Result<Ppd, String> {
        let mut d = Ppd::default();
        let (mut ver, mut hash) = (false, false);
        for (n, raw) in text.lines().enumerate() {
            let l = raw.strip_suffix('\r').unwrap_or(raw);
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            let bad = |what: &str| format!("line {}: bad {what} record", n + 1);
            if !ver {
                if l != "ppd 1" {
                    return Err(format!("line {}: not a version 1 .ppd", n + 1));
                }
                ver = true;
                continue;
            }
            let (key, rest) = l.split_once(' ').unwrap_or((l, ""));
            let hex = |s: &str| u32::from_str_radix(s, 16).ok();
            match key {
                "ppb" => {
                    d.hash = hex(rest).ok_or_else(|| bad("ppb"))?;
                    hash = true;
                }
                "file" => {
                    let (i, name) = rest.split_once(' ').ok_or_else(|| bad("file"))?;
                    if i.parse::<usize>().ok() != Some(d.files.len()) {
                        return Err(bad("file"));
                    }
                    d.files.push(name.to_string());
                }
                "func" => {
                    let mut it = rest.splitn(3, ' ');
                    let (i, pc, name) = (it.next(), it.next().and_then(hex), it.next());
                    match (i.and_then(|i| i.parse::<usize>().ok()), pc, name) {
                        (Some(i), Some(pc), Some(name)) if i == d.funcs.len() => d.funcs.push((pc, name.to_string())),
                        _ => return Err(bad("func")),
                    }
                }
                "line" => {
                    let f: Vec<&str> = rest.split(' ').collect();
                    let parsed = match f.as_slice() {
                        [pc, file, line, col] => (|| {
                            Some(Line {
                                pc: hex(pc)?,
                                file: file.parse().ok()?,
                                line: line.parse().ok()?,
                                col: col.parse().ok()?,
                            })
                        })(),
                        _ => None,
                    };
                    let l = parsed.filter(|l| (l.file as usize) < d.files.len()).ok_or_else(|| bad("line"))?;
                    if d.lines.last().is_some_and(|p| p.pc >= l.pc) {
                        return Err(format!("line {}: line records must be in increasing pc order", n + 1));
                    }
                    d.lines.push(l);
                }
                _ => {} // 知らない記録は読み飛ばす（spec/debug.md §1）
            }
        }
        if !(ver && hash) {
            return Err("incomplete .ppd (needs `ppd 1` and `ppb`)".into());
        }
        Ok(d)
    }

    /// pc の関数とソースの位置（spec/debug.md §1）
    pub fn lookup(&self, pc: u32) -> Option<Where<'_>> {
        let (start, name) = self.funcs.iter().filter(|(s, _)| *s <= pc).max_by_key(|(s, _)| *s)?;
        let i = self.lines.partition_point(|l| l.pc <= pc);
        let pos = i
            .checked_sub(1)
            .map(|i| &self.lines[i])
            .filter(|l| l.pc >= *start)
            .map(|l| (self.files[l.file as usize].as_str(), l.line, l.col));
        Some(Where { func: name, pos })
    }
}

impl std::fmt::Display for Where<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.pos {
            Some((file, l, c)) => write!(f, "{} ({file}:{l}:{c})", self.func),
            None => write!(f, "{}", self.func),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Ppd {
        Ppd {
            hash: 0x1234abcd,
            files: vec!["main.pico".into(), "dir with space/lib.pico".into()],
            funcs: vec![(0, "__init".into()), (5, "f".into()), (0x20, "main".into())],
            lines: vec![
                Line { pc: 0, file: 0, line: 3, col: 1 },
                Line { pc: 8, file: 1, line: 7, col: 5 },
                Line { pc: 0x24, file: 0, line: 10, col: 5 },
            ],
        }
    }

    #[test]
    fn round_trip() {
        let d = sample();
        let t = d.to_text();
        assert!(t.starts_with("ppd 1\nppb 1234abcd\nfile 0 main.pico\n"));
        assert!(t.contains("func 2 20 main\n"));
        assert!(t.contains("line 24 0 10 5\n"));
        assert_eq!(Ppd::parse(&t).unwrap(), d);
        // CR LF・コメント・知らない記録
        let t2 = t.replace('\n', "\r\n") + "# comment\r\nfuture 1 2 3\r\n";
        assert_eq!(Ppd::parse(&t2).unwrap(), d);
    }

    #[test]
    fn lookup() {
        let d = sample();
        assert_eq!(d.lookup(2).unwrap().to_string(), "__init (main.pico:3:1)");
        assert_eq!(d.lookup(6).unwrap().to_string(), "f"); // f の中で最初の line より前
        assert_eq!(d.lookup(9).unwrap().to_string(), "f (dir with space/lib.pico:7:5)");
        assert_eq!(d.lookup(0x21).unwrap().to_string(), "main");
        assert_eq!(d.lookup(0x30).unwrap().to_string(), "main (main.pico:10:5)");
    }

    #[test]
    fn rejects() {
        assert!(Ppd::parse("ppd 2\n").is_err());
        assert!(Ppd::parse("ppd 1\n").is_err());
        assert!(Ppd::parse("ppd 1\nppb 0\nline 0 0 1 1\n").is_err()); // file がない
        assert!(Ppd::parse("ppd 1\nppb 0\nfile 0 a\nline 4 0 1 1\nline 4 0 2 1\n").is_err());
        assert!(Ppd::parse("ppd 1\nppb 0\nfile 1 a\n").is_err());
    }

    #[test]
    fn hash_is_fnv1a() {
        assert_eq!(module_hash(b""), 0x811c9dc5);
        assert_eq!(module_hash(b"a"), 0xe40c292c);
    }
}
