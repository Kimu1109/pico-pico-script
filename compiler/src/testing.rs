//! コンパイラのテスト（ppsctest と cargo test が使う）
//!
//! - ゴールデン：`tests/compiler/NAME.pico` を `--disasm` した結果を `NAME.dis` と比べる。
//!   環境変数 `PPS_BLESS=1` で期待値を書き直す。
//! - 型エラー：`tests/compiler/errors/NAME.pico` の `// error: LINE:COL: MESSAGE` と、
//!   コンパイラのエラーが一致すること。
//!   `// debug: ppd` を書いたゴールデンは、デバッグ情報（spec/debug.md）も `NAME.ppd` と比べる
//!   （ファイル名は `NAME.pico` と `// with:` に書いたとおり）。
//! - 複数のエラー：`tests/compiler/multi/NAME.pico` の `// error:` 行（1 行以上）と、集めたエラーが順も数も一致すること。
//! - どちらも（e2e も）`// with: FILE` で入力ファイルを足せる（複数入力、DESIGN.md §5）。
//!   型エラーでは、エラーの位置が2つめ以降のファイルなら `// error: FILE:LINE:COL: MESSAGE` と書く。

use std::path::Path;

fn read(p: &Path) -> Result<String, String> {
    std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))
}

pub use crate::project::directives;

/// `pico` と、その `// with: FILE` 行で挙げたファイル（`pico` と同じディレクトリからの相対パス）を
/// この順に読み、複数入力としてコンパイルする（DESIGN.md §5）。戻り値の文字列は `pico` のソース。
pub fn compile_with(pico: &Path) -> Result<(String, crate::Output), String> {
    let src = read(pico)?;
    let dir = pico.parent().unwrap_or(Path::new("."));
    let mut names = vec![pico.display().to_string()];
    let mut srcs = vec![src.clone()];
    for w in directives(&src, "with") {
        let p = dir.join(&w);
        srcs.push(read(&p)?);
        names.push(p.display().to_string());
    }
    let out = crate::compile_sources(&srcs).map_err(|d| d.render(&names))?;
    Ok((src, out))
}

pub fn check_golden(pico: &Path, bless: bool) -> Result<(), String> {
    let (src, out) = compile_with(pico)?;
    if directives(&src, "debug").iter().any(|d| d == "ppd") {
        let mut names = vec![pico.file_name().unwrap().to_string_lossy().to_string()];
        names.extend(directives(&src, "with"));
        let got = crate::debug_info(&out, &names).to_text();
        let ppd = pico.with_extension("ppd");
        if bless {
            std::fs::write(&ppd, &got).map_err(|e| format!("{}: {e}", ppd.display()))?;
        } else if read(&ppd)? != got {
            return Err(format!("{}: debug info differs from {}\n--- got ---\n{got}", pico.display(), ppd.display()));
        }
    }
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
    let (with, srcs) = with_sources(pico, &src)?;
    // 最初のエラーは、1 つで止めても複数を集めても同じ（DESIGN.md §5）
    for max in [1, crate::diag::DEFAULT_MAX_ERRORS] {
        match crate::compile_sources_all(&srcs, max) {
            Ok(_) => return Err(format!("{}: compiled without error (expected: {want})", pico.display())),
            Err(ds) => {
                let got = show(&ds[0], &with);
                if got != *want {
                    return Err(format!("{}: (--max-errors {max})\n  want: {want}\n  got:  {got}", pico.display()));
                }
            }
        }
    }
    Ok(())
}

/// 複数のエラー：`tests/compiler/multi/NAME.pico` の `// error: ...` 行（1 行以上）と、
/// 既定の上限で集めたエラーが、順も数も一致すること（`// max-errors: N` で上限を変えられる）
pub fn check_errors(pico: &Path) -> Result<(), String> {
    let src = read(pico)?;
    let want = directives(&src, "error");
    if want.is_empty() {
        return Err(format!("{}: needs '// error: LINE:COL: MESSAGE' lines", pico.display()));
    }
    let max = match directives(&src, "max-errors").first() {
        Some(n) => n.parse().map_err(|_| format!("{}: bad '// max-errors:'", pico.display()))?,
        None => crate::diag::DEFAULT_MAX_ERRORS,
    };
    let (with, srcs) = with_sources(pico, &src)?;
    let got: Vec<String> = match crate::compile_sources_all(&srcs, max) {
        Ok(_) => Vec::new(),
        Err(ds) => ds.iter().map(|d| show(d, &with)).collect(),
    };
    if got == want {
        Ok(())
    } else {
        Err(format!("{}:\n  want:\n    {}\n  got:\n    {}", pico.display(), want.join("\n    "), got.join("\n    ")))
    }
}

fn with_sources(pico: &Path, src: &str) -> Result<(Vec<String>, Vec<String>), String> {
    let with = directives(src, "with");
    let mut srcs = vec![src.to_string()];
    for w in &with {
        srcs.push(read(&pico.parent().unwrap_or(Path::new(".")).join(w))?);
    }
    Ok((with, srcs))
}

/// `LINE:COL: MESSAGE`（2 つめ以降のファイルなら `FILE:LINE:COL: MESSAGE`）
fn show(d: &crate::Diag, with: &[String]) -> String {
    let got = d.to_string().replacen(": error: ", ": ", 1);
    match d.pos.file {
        0 => got,
        f => format!("{}:{got}", with[f as usize - 1]),
    }
}
