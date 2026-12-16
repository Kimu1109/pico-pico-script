//! ppsctest — コンパイラのテストランナー（CTest から呼ばれる）
//!
//!   ppsctest golden FILE.pico            逆アセンブル結果を FILE.dis と比べる（PPS_BLESS=1 で書き直す）
//!   ppsctest error FILE.pico             `// error: LINE:COL: MESSAGE` のとおりにエラーになること
//!   ppsctest e2e --pps-run PATH --work DIR FILE.pico
//!                                        コンパイルして pps_run で実行し、`// expect:` 行と標準出力を比べる
//!
//! e2e の指示：`// expect: TEXT`（標準出力の1行、順に並べる）、`// trap: NAME`（pps_run がそのトラップで
//! 止まること）、`// entry: NAME`（呼ぶエクスポート。省略時は main）、`// requires: f32` / `!f32`、
//! `// with: FILE`（一緒にコンパイルする入力ファイル。同じディレクトリからの相対パス）、
//! `// load: NAME`（pps_run がロードでそのエラーになること。ホストのネイティブとの sig の不一致など）。
//! 終了コード：0 成功、1 失敗、2 使い方の誤り、77 スキップ（CTest の SKIP_RETURN_CODE）。

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use ppsc::testing::{check_error, check_golden, compile_with, directives};

fn usage() -> ExitCode {
    eprintln!("usage: ppsctest golden FILE.pico | error FILE.pico | e2e --pps-run PATH --work DIR FILE.pico");
    ExitCode::from(2)
}

fn report(r: Result<(), String>) -> ExitCode {
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}

enum E2e {
    Pass,
    Skip(String),
}

fn e2e(pps_run: &Path, work: &Path, pico: &Path) -> Result<E2e, String> {
    let src = std::fs::read_to_string(pico).map_err(|e| format!("{}: {e}", pico.display()))?;
    let feats = Command::new(pps_run).arg("--features").output().map_err(|e| format!("{}: {e}", pps_run.display()))?;
    let feats = String::from_utf8_lossy(&feats.stdout).to_string();
    let feats: Vec<&str> = feats.split_whitespace().collect();
    for r in directives(&src, "requires") {
        let (neg, name) = match r.strip_prefix('!') {
            Some(n) => (true, n),
            None => (false, r.as_str()),
        };
        if feats.contains(&name) == neg {
            return Ok(E2e::Skip(format!("requires {r}")));
        }
    }
    let (_, out) = compile_with(pico)?;
    std::fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    let stem = pico.file_stem().unwrap().to_string_lossy();
    let ppb = work.join(format!("{stem}.ppb"));
    std::fs::write(&ppb, out.module.to_bytes()).map_err(|e| format!("{}: {e}", ppb.display()))?;

    let entry = directives(&src, "entry").pop().unwrap_or_else(|| "main".into());
    let run = Command::new(pps_run).arg(&ppb).arg(&entry).output().map_err(|e| format!("pps_run: {e}"))?;
    let stdout = String::from_utf8_lossy(&run.stdout);
    let stderr = String::from_utf8_lossy(&run.stderr);
    let mut want = directives(&src, "expect").join("\n");
    if !want.is_empty() {
        want.push('\n');
    }
    let mut errs = Vec::new();
    if stdout != want {
        errs.push(format!("stdout differs\n--- want ---\n{want}--- got ---\n{stdout}"));
    }
    let load = directives(&src, "load").pop();
    match directives(&src, "trap").pop() {
        _ if load.is_some() => {
            let l = load.unwrap();
            if run.status.code() != Some(1) || !stderr.contains(&format!("load failed: {l} ")) {
                errs.push(format!("expected load failure {l}; exit {:?}, stderr: {stderr}", run.status.code()));
            }
        }
        Some(t) => {
            if run.status.code() != Some(1) || !stderr.contains(&format!("trap: {t} ")) {
                errs.push(format!("expected trap {t}; exit {:?}, stderr: {stderr}", run.status.code()));
            }
        }
        None => {
            if !run.status.success() {
                errs.push(format!("pps_run failed (exit {:?}): {stderr}", run.status.code()));
            }
        }
    }
    if errs.is_empty() {
        Ok(E2e::Pass)
    } else {
        Err(format!("{}: {}", pico.display(), errs.join("\n")))
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("golden") if args.len() == 2 => {
            report(check_golden(Path::new(&args[1]), std::env::var_os("PPS_BLESS").is_some()))
        }
        Some("error") if args.len() == 2 => report(check_error(Path::new(&args[1]))),
        Some("e2e") => {
            let (mut run, mut work, mut file) = (None, None, None);
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--pps-run" => run = it.next().map(PathBuf::from),
                    "--work" => work = it.next().map(PathBuf::from),
                    f => file = Some(PathBuf::from(f)),
                }
            }
            let (Some(run), Some(work), Some(file)) = (run, work, file) else { return usage() };
            match e2e(&run, &work, &file) {
                Ok(E2e::Pass) => ExitCode::SUCCESS,
                Ok(E2e::Skip(why)) => {
                    println!("skipped: {why}");
                    ExitCode::from(77)
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            }
        }
        _ => usage(),
    }
}
