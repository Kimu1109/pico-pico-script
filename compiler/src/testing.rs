//! コンパイラのテスト（ppsctest と cargo test が使う）
//!
//! - ゴールデン：`tests/compiler/NAME.pico` を `--disasm` した結果を `NAME.dis` と比べる。
//!   環境変数 `PPS_BLESS=1` で期待値を書き直す。
//! - 型エラー：`tests/compiler/errors/NAME.pico` の `// error: LINE:COL: MESSAGE` と、
//!   コンパイラのエラーが一致すること。
//!   `// debug: ppd` を書いたゴールデンは、デバッグ情報（spec/debug.md）も `NAME.ppd` と比べる
//!   （ファイル名は `NAME.pico` と `// with:` に書いたとおり）。
//! - どちらも（e2e も）`// with: FILE` で入力ファイルを足せる（複数入力、DESIGN.md §5）。
//!   型エラーでは、エラーの位置が2つめ以降のファイルなら `// error: FILE:LINE:COL: MESSAGE` と書く。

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
    let with = directives(&src, "with");
    let mut srcs = vec![src.clone()];
    for w in &with {
        srcs.push(read(&pico.parent().unwrap_or(Path::new(".")).join(w))?);
    }
    match crate::compile_sources(&srcs) {
        Ok(_) => Err(format!("{}: compiled without error (expected: {want})", pico.display())),
        Err(d) => {
            let got = d.to_string(); // LINE:COL: error: MESSAGE
            let got = got.replacen(": error: ", ": ", 1);
            let got = match d.pos.file {
                0 => got,
                f => format!("{}:{got}", with[f as usize - 1]),
            };
            if got == *want {
                Ok(())
            } else {
                Err(format!("{}:\n  want: {want}\n  got:  {got}", pico.display()))
            }
        }
    }
}
