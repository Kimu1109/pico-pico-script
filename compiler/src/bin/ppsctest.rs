//! ppsctest — コンパイラのテストランナー（CTest から呼ばれる）
//!
//!   ppsctest golden FILE.pico            逆アセンブル結果を FILE.dis と比べる（PPS_BLESS=1 で書き直す）
//!   ppsctest error FILE.pico             `// error: LINE:COL: MESSAGE` のとおりにエラーになること
//!   ppsctest errors FILE.pico            複数の `// error:` 行のとおりのエラーを、この順に出すこと（DESIGN.md §5）
//!   ppsctest e2e --pps-run PATH --work DIR FILE.pico
//!                                        コンパイルして pps_run で実行し、`// expect:` 行と標準出力を比べる
//!
//!   ppsctest embed [--check] -o OUT.c FILE.pico...
//!                                        e2e テストをコンパイルし、モジュールと期待出力を C の配列にする
//!                                        （NuttX ポートのセルフテスト用。--check は OUT.c が最新か確かめる）
//!   ppsctest bench-embed [--check] -o OUT.c FILE.pico...
//!                                        Lua との比較（bench/）の処理を C の配列にする。FILE.pico ごとに、
//!                                        同じ名前の FILE.lua と `// n-host:`・`// n-device:`（繰り返し回数）を読む
//!
//! e2e の指示：`// expect: TEXT`（標準出力の1行、順に並べる）、`// trap: NAME`（pps_run がそのトラップで
//! 止まること）、`// entry: NAME`（呼ぶエクスポート。省略時は main）、`// requires: f32` / `!f32`（`bind`・`libm` も。pps_run --features の名前）、
//! `// with: FILE`（一緒にコンパイルする入力ファイル。同じディレクトリからの相対パス）、
//! `// load: NAME`（pps_run がロードでそのエラーになること。ホストのネイティブとの sig の不一致など）、
//! `// args: ...`（pps_run に渡すオプション。`--set NAME=V`・`--get NAME` で export var をホストから読み書きする）、
//! `// where: TEXT`（トラップしたときに pps_run が表示する位置とバックトレースの1行。`at …`・`called from …` を順に）、
//! `// stdin: TEXT`（pps_run の標準入力の1行。順に並べ、各行の後に改行を付ける。`\r` は CR。std/io.pico の read_byte が読む）。
//! e2e はデバッグ情報（spec/debug.md）も `.ppb` の隣に書くので、pps_run はソースの位置で表示する。
//! 終了コード：0 成功、1 失敗、2 使い方の誤り、77 スキップ（CTest の SKIP_RETURN_CODE）。

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use ppsc::testing::{check_error, check_errors, check_golden, compile_with, directives};

fn usage() -> ExitCode {
    eprintln!(
        "usage: ppsctest golden FILE.pico | error FILE.pico | errors FILE.pico | e2e --pps-run PATH --work DIR FILE.pico | \
         embed [--check] -o OUT.c FILE.pico... | bench-embed [--check] -o OUT.c FILE.pico..."
    );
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
    let mut names = vec![pico.file_name().unwrap().to_string_lossy().to_string()];
    names.extend(directives(&src, "with"));
    let ppd = work.join(format!("{stem}.ppd"));
    std::fs::write(&ppd, ppsc::debug_info(&out, &names).to_text()).map_err(|e| format!("{}: {e}", ppd.display()))?;

    let entry = directives(&src, "entry").pop().unwrap_or_else(|| "main".into());
    let args: Vec<String> = directives(&src, "args")
        .iter()
        .flat_map(|a| a.split_whitespace().map(String::from).collect::<Vec<_>>())
        .collect();
    let mut cmd = Command::new(pps_run);
    cmd.args(&args).arg(&ppb).arg(&entry);
    if let Some(input) = stdin_text(&src) {
        // ファイルにして渡す（パイプだと、書き終わる前に read_byte が -1 を返すことがある）
        let path = work.join(format!("{stem}.stdin"));
        std::fs::write(&path, input).map_err(|e| format!("{}: {e}", path.display()))?;
        cmd.stdin(std::fs::File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    let run = cmd.output().map_err(|e| format!("pps_run: {e}"))?;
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
    let wheres = directives(&src, "where");
    if !wheres.is_empty() {
        let got: Vec<&str> = stderr
            .lines()
            .filter(|l| l.starts_with("  at ") || l.starts_with("  called from "))
            .map(str::trim)
            .collect();
        if got != wheres {
            errs.push(format!(
                "backtrace differs\n--- want ---\n{}\n--- got ---\n{}",
                wheres.join("\n"),
                got.join("\n")
            ));
        }
    }
    if errs.is_empty() {
        Ok(E2e::Pass)
    } else {
        Err(format!("{}: {}", pico.display(), errs.join("\n")))
    }
}

/// `// stdin:` の行をつないだ入力（各行の後に改行。`\r` は CR）。指示がなければ None
fn stdin_text(src: &str) -> Option<String> {
    let lines = directives(src, "stdin");
    if lines.is_empty() {
        return None;
    }
    Some(lines.iter().map(|l| l.replace("\\r", "\r") + "\n").collect())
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
/// `// requires: bind`・`// requires: hal`・`// requires: event`（posix の偽の機器・イベントのループ）・`// load:`・`// args:` のテストと、std/std_f32.pico を使うテストは入れない（そのポートには
/// テスト用のバインドや pps_run のオプション、任意の標準の write_f32 がない）。`// requires: libm` のテストは、数学の
/// ネイティブ（CONFIG_PPS_MATH_LIBM）があるときだけ走らせる印を付けて入れる。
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
        if req.iter().any(|r| r == "bind" || r == "hal" || r == "event")
            || !directives(&src, "load").is_empty()
            || !directives(&src, "args").is_empty()
            || directives(&src, "with").iter().any(|w| w.ends_with("std_f32.pico"))
        {
            continue;
        }
        let (_, out) = compile_with(f)?;
        let bytes = out.module.to_bytes();
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let id: String = name.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' }).collect();
        c += &format!("\n/* {name}.pico */\n");
        c += &c_bytes(&format!("m_{id}"), &bytes);
        let mut expect = directives(&src, "expect").join("\n");
        if !expect.is_empty() {
            expect.push('\n');
        }
        let needs_f32 = req.iter().any(|r| r == "f32") || out.module.flags & ppstools::module::FLAG_F32 != 0;
        let no_f32 = req.iter().any(|r| r == "!f32");
        let needs_libm = req.iter().any(|r| r == "libm");
        let entry = directives(&src, "entry").pop().unwrap_or_else(|| "main".into());
        let trap = directives(&src, "trap").pop().map_or("NULL".to_string(), |t| c_str(&t));
        let input = stdin_text(&src).map_or("NULL".to_string(), |t| c_str(&t));
        entries.push(format!(
            "    {{ {}, m_{id}.b, {}u, {}, {}, {input}, {trap}, {}u, {}u, {}u }},\n",
            c_str(&name),
            bytes.len(),
            c_str(&entry),
            c_str(&expect),
            u8::from(needs_f32),
            u8::from(no_f32),
            u8::from(needs_libm)
        ));
    }
    c += "\nconst struct pps_test pps_tests[] = {\n";
    for e in &entries {
        c += e;
    }
    c += &format!("}};\nconst unsigned pps_n_tests = {}u;\n", entries.len());
    Ok(c)
}

/// モジュールのバイト列を、4 バイト境界にそろえた C の配列にする。
fn c_bytes(id: &str, bytes: &[u8]) -> String {
    let mut c = format!("static const union {{ uint32_t align; uint8_t b[{}]; }} {id} = {{ .b = {{", bytes.len());
    for (i, b) in bytes.iter().enumerate() {
        if i % 16 == 0 {
            c += "\n   ";
        }
        c += &format!(" 0x{b:02x},");
    }
    c += "\n} };\n";
    c
}

/// `ppsctest bench-embed`：Lua との比較（bench/）の処理を、PC と NuttX で共用する C ソースにする。
fn bench_embed(files: &[PathBuf]) -> Result<String, String> {
    let mut c = String::from(
        "/* ppsctest bench-embed が bench/workloads/ から生成しました。手で編集しないでください。\n \
         * 作り直し：cargo run -q -p ppsc --bin ppsctest -- bench-embed -o bench/bench_data.c bench/workloads/ の .pico すべて\n \
         * （ctest の bench.data_up_to_date が、このファイルが最新かを確かめる） */\n\
         #include \"bench.h\"\n",
    );
    let mut entries = Vec::new();
    let mut files = files.to_vec();
    files.sort();
    for f in &files {
        let src = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let lua_path = f.with_extension("lua");
        let lua = std::fs::read_to_string(&lua_path).map_err(|e| format!("{}: {e}", lua_path.display()))?;
        let num = |key: &str| -> Result<u32, String> {
            directives(&src, key)
                .pop()
                .and_then(|v| v.trim().parse().ok())
                .ok_or_else(|| format!("{}: missing or bad `// {key}:`", f.display()))
        };
        let (n_host, n_device) = (num("n-host")?, num("n-device")?);
        let (_, out) = compile_with(f)?;
        let bytes = out.module.to_bytes();
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let id: String = name.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' }).collect();
        c += &format!("\n/* {name}.pico */\n");
        c += &c_bytes(&format!("m_{id}"), &bytes);
        c += &format!("\n/* {name}.lua */\nstatic const char l_{id}[] =");
        // コメントだけの行は空行にする（行番号は保つ。マイコンの Flash に日本語のコメントを置かない）
        for line in lua.split_inclusive('\n') {
            let line = if line.trim_start().starts_with("--") { "\n" } else { line };
            c += &format!("\n    {}", c_str(line));
        }
        c += ";\n";
        entries.push(format!(
            "    {{ {}, m_{id}.b, {}u, l_{id}, sizeof(l_{id}) - 1u, {n_host}, {n_device} }},\n",
            c_str(&name),
            bytes.len()
        ));
    }
    c += "\nconst struct bench_workload bench_workloads[] = {\n";
    for e in &entries {
        c += e;
    }
    c += &format!("}};\nconst unsigned bench_n_workloads = {}u;\n", entries.len());
    Ok(c)
}

/// 生成した text を out に書く。check なら out が text と同じかを確かめるだけ。
fn write_or_check(out: &Path, text: &str, check: bool, how: &str) -> Result<(), String> {
    if check {
        let old = std::fs::read_to_string(out).map_err(|e| format!("{}: {e}", out.display()))?;
        if old != text {
            return Err(format!("{} is out of date; run: {how}", out.display()));
        }
        Ok(())
    } else {
        std::fs::write(out, text).map_err(|e| format!("{}: {e}", out.display()))
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("golden") if args.len() == 2 => {
            report(check_golden(Path::new(&args[1]), std::env::var_os("PPS_BLESS").is_some()))
        }
        Some("error") if args.len() == 2 => report(check_error(Path::new(&args[1]))),
        Some("errors") if args.len() == 2 => report(check_errors(Path::new(&args[1]))),
        Some(cmd @ ("embed" | "bench-embed")) => {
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
            let r = if cmd == "embed" {
                let how = format!("ppsctest embed -o {} tests/e2e/*.pico", out.display());
                embed(&files).and_then(|text| write_or_check(&out, &text, check, &how))
            } else {
                let how = format!("ppsctest bench-embed -o {} bench/workloads/*.pico", out.display());
                bench_embed(&files).and_then(|text| write_or_check(&out, &text, check, &how))
            };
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
