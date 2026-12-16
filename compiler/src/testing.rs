//! コンパイラのテスト（ppsctest と cargo test が使う）
//!
//! - ゴールデン：`tests/compiler/NAME.pico` を `--disasm` した結果を `NAME.dis` と比べる。
//!   環境変数 `PPS_BLESS=1` で期待値を書き直す。
//! - 型エラー：`tests/compiler/errors/NAME.pico` の `// error: LINE:COL: MESSAGE` と、
//!   コンパイラのエラーが一致すること。

use std::path::Path;

fn read(p: &Path) -> Result<String, String> {
    std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// 行頭の `// key: value` を集める
pub fn directives(src: &str, key: &str) -> Vec<String> {
    let pre = format!("// {key}:");
    src.lines()
        .filter_map(|l| l.trim_start().strip_prefix(&pre))
        .map(|v| v.strip_prefix(' ').unwrap_or(v).trim_end().to_string())
        .collect()
}

pub fn check_golden(pico: &Path, bless: bool) -> Result<(), String> {
    let src = read(pico)?;
    let out = crate::compile_str(&src).map_err(|d| d.render(&pico.display().to_string()))?;
    let got = crate::disasm(&out);
    let dis = pico.with_extension("dis");
    if bless {
        return std::fs::write(&dis, &got).map_err(|e| format!("{}: {e}", dis.display()));
    }
    let want = read(&dis)?;
    if want != got {
        let mut msg = format!("{}: disassembly differs from {}\n", pico.display(), dis.display());
        for (i, (w, g)) in want.lines().zip(got.lines()).enumerate() {
            if w != g {
                msg += &format!("first difference at line {}:\n  want: {w}\n  got:  {g}\n", i + 1);
                break;
            }
        }
        if want.lines().count() != got.lines().count() {
            msg += &format!("line count: want {}, got {}\n", want.lines().count(), got.lines().count());
        }
        msg += "(PPS_BLESS=1 で期待値を書き直せます)\n--- got ---\n";
        msg += &got;
        return Err(msg);
    }
    Ok(())
}

pub fn check_error(pico: &Path) -> Result<(), String> {
    let src = read(pico)?;
    let want = directives(&src, "error");
    let [want] = want.as_slice() else {
        return Err(format!("{}: needs exactly one '// error: LINE:COL: MESSAGE' line", pico.display()));
    };
    match crate::compile_str(&src) {
        Ok(_) => Err(format!("{}: compiled without error (expected: {want})", pico.display())),
        Err(d) => {
            let got = d.to_string(); // LINE:COL: error: MESSAGE
            let got = got.replacen(": error: ", ": ", 1);
            if got == *want {
                Ok(())
            } else {
                Err(format!("{}:\n  want: {want}\n  got:  {got}", pico.display()))
            }
        }
    }
}
