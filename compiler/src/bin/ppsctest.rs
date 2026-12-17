//! ppsctest — コンパイラのテストランナー（CTest から呼ばれる）
//!
//!   ppsctest golden FILE.pico            逆アセンブル結果を FILE.dis と比べる（PPS_BLESS=1 で書き直す）
//!   ppsctest error FILE.pico             `// error: LINE:COL: MESSAGE` のとおりにエラーになること
//!   ppsctest e2e --pps-run PATH --work DIR FILE.pico
//!                                        コンパイルして pps_run で実行し、`// expect:` 行と標準出力を比べる
//!
//!   ppsctest embed [--check] -o OUT.c FILE.pico...
//!                                        e2e テストをコンパイルし、モジュールと期待出力を C の配列にする
//!                                        （NuttX ポートのセルフテスト用。--check は OUT.c が最新か確かめる）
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
    eprintln!("usage: ppsctest golden FILE.pico | error FILE.pico | e2e --pps-run PATH --work DIR FILE.pico | embed [--check] -o OUT.c FILE.pico...");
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

/// C の文字列リテラル（ASCII 以外と制御文字は8進のエスケープ）
fn c_str(s: &str) -> String {
    let mut o = String::from("\"");
    for b in s.bytes() {
        match b {
            b'"' => o += "\\\"",
            b'\\' => o += "\\\\",
            b'\n' => o += "\\n",
            0x20..=0x7e => o.push(b as char),
            _ => o += &format!("\\{b:03o}"),
        }
    }
    o.push('"');
    o
}

/// `ppsctest embed`：e2e テストを NuttX ポート（vm/port/nuttx）のセルフテスト用の C ソースにする。
/// `// requires: bind` と `// load:` のテストは入れない（そのポートにはテスト用のバインドがない）。
fn embed(files: &[PathBuf]) -> Result<String, String> {
    let mut c = String::from(
        "/* ppsctest embed が tests/e2e/ から生成しました。手で編集しないでください。\n \
         * 作り直し：cargo run -q -p ppsc --bin ppsctest -- embed -o vm/port/nuttx/pps_tests.c tests/e2e/ の .pico すべて\n \
         * （ctest の nuttx.tests_up_to_date が、このファイルが最新かを確かめる） */\n\
         #include \"pps_tests.h\"\n",
    );
    let mut entries = Vec::new();
    let mut files = files.to_vec();
    files.sort();
    for f in &files {
        let src = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let req = directives(&src, "requires");
        if req.iter().any(|r| r == "bind") || !directives(&src, "load").is_empty() {
            continue;
        }
        let (_, out) = compile_with(f)?;
        let bytes = out.module.to_bytes();
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let id: String = name.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' }).collect();
        c += &format!("\n/* {name}.pico */\nstatic const union {{ uint32_t align; uint8_t b[{}]; }} m_{id} = {{ .b = {{", bytes.len());
        for (i, b) in bytes.iter().enumerate() {
            if i % 16 == 0 {
                c += "\n   ";
            }
            c += &format!(" 0x{b:02x},");
        }
        c += "\n} };\n";
        let mut expect = directives(&src, "expect").join("\n");
        if !expect.is_empty() {
            expect.push('\n');
        }
        let needs_f32 = req.iter().any(|r| r == "f32") || out.module.flags & ppstools::module::FLAG_F32 != 0;
        let no_f32 = req.iter().any(|r| r == "!f32");
        let entry = directives(&src, "entry").pop().unwrap_or_else(|| "main".into());
        let trap = directives(&src, "trap").pop().map_or("NULL".to_string(), |t| c_str(&t));
        entries.push(format!(
            "    {{ {}, m_{id}.b, {}u, {}, {}, {trap}, {}u, {}u }},\n",
            c_str(&name),
            bytes.len(),
            c_str(&entry),
            c_str(&expect),
            u8::from(needs_f32),
            u8::from(no_f32)
        ));
    }
    c += "\nconst struct pps_test pps_tests[] = {\n";
    for e in &entries {
        c += e;
    }
    c += &format!("}};\nconst unsigned pps_n_tests = {}u;\n", entries.len());
    Ok(c)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("golden") if args.len() == 2 => {
            report(check_golden(Path::new(&args[1]), std::env::var_os("PPS_BLESS").is_some()))
        }
        Some("error") if args.len() == 2 => report(check_error(Path::new(&args[1]))),
        Some("embed") => {
            let (mut check, mut out, mut files) = (false, None, Vec::new());
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--check" => check = true,
                    "-o" => out = it.next().map(PathBuf::from),
                    f => files.push(PathBuf::from(f)),
                }
            }
            let Some(out) = out else { return usage() };
            let r = embed(&files).and_then(|text| {
                if check {
                    let old = std::fs::read_to_string(&out).map_err(|e| format!("{}: {e}", out.display()))?;
                    if old != text {
                        return Err(format!(
                            "{} is out of date; run: ppsctest embed -o {} tests/e2e/*.pico",
                            out.display(),
                            out.display()
                        ));
                    }
                    Ok(())
                } else {
                    std::fs::write(&out, text).map_err(|e| format!("{}: {e}", out.display()))
                }
            });
            report(r)
        }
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
