//! ppstest：VM テスト（tests/vm/*.ppsa）のランナー
//!
//!   ppstest run --pps-run <pps_run> --work <dir> <file.ppsa>
//!       アセンブルして pps_run で実行し、ファイル中の指示と比べる。
//!   ppstest coverage <dir>
//!       dir 内の .ppsa 全体で、全 opcode と全トラップコードが使われているかを確かめる。
//!
//! テストファイル中の指示（行頭の `; キー: 値`）：
//!   ; requires: f32 | !f32   VM の構成が合わなければスキップ（終了コード 77）
//!   ; entry: NAME            新しいケースを始める（省略時は main を呼ぶ 1 ケース）
//!   ; expect: TEXT           標準出力の 1 行（順に並べる）
//!   ; trap: CODE             pps_call が返すべき状態（TRAP, DIV0, MEM, ...）
//!   ; trap-at: LABEL         トラップ位置（コードラベル）
//!   ; trap-arg: N            TRAP 命令のオペランド
//!   ; backtrace: L1 L2 ...   トラップしたときの呼び出し元（CALL・CALLI の位置のラベル。近い方から。spec/debug.md §2）
//!   ; load: CODE             pps_load が返すべき状態
//!   ; patch: EXPR B0 B1 ...  このケースのモジュールの EXPR の位置にバイト列を上書きする
//!   ; truncate: EXPR         このケースのモジュールを EXPR バイトに切り詰める
//!   ; vm-args: ARGS          このケースで pps_run に渡すオプション（--ram N、--verify-buf N）
//!
//! EXPR は整数と名前を + と - でつないだ式。名前は hdr natives exports funcs rom code size
//! （各セクションの先頭とモジュールの大きさ）と、コードラベル（code からの位置）。

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use ppstools::asm::{assemble, parse_int};
use ppstools::module::{Module, ENTRY_SIZE, FUNC_SIZE, GEXP_SIZE, HEADER_SIZE};
use ppstools::opcodes::OPCODES;

const SKIP: u8 = 77;
const STATUSES: &[&str] = &["TRAP", "DIV0", "MEM", "BOUNDS", "OOM", "STACK", "BADMOD", "STOPPED"];

#[derive(Default, Debug)]
struct Case {
    entry: String,
    expect: Vec<String>,
    trap: Option<String>,
    trap_at: Option<String>,
    trap_arg: Option<String>,
    backtrace: Option<Vec<String>>,
    load: Option<String>,
    patches: Vec<(String, Vec<String>)>,
    truncate: Option<String>,
    vm_args: Vec<String>,
}

#[derive(Default)]
struct Spec {
    requires: Vec<String>,
    cases: Vec<Case>,
}

fn parse_spec(src: &str) -> Result<Spec, String> {
    let mut spec = Spec::default();
    let mut cur: Option<Case> = None;
    for (i, line) in src.lines().enumerate() {
        let Some(rest) = line.trim_start().strip_prefix(';') else { continue };
        let rest = rest.trim_start();
        let Some((key, val)) = rest.split_once(':') else { continue };
        let key = key.trim();
        if !matches!(
            key,
            "requires"
                | "entry"
                | "expect"
                | "trap"
                | "trap-at"
                | "trap-arg"
                | "backtrace"
                | "load"
                | "patch"
                | "truncate"
                | "vm-args"
        ) {
            continue;
        }
        // expect は先頭の空白 1 個だけを取り除き、残りはそのまま比べる
        let val = val.strip_prefix(' ').unwrap_or(val).trim_end_matches('\r').to_string();
        if key == "requires" {
            spec.requires.push(val.trim().to_string());
            continue;
        }
        if key == "entry" {
            if let Some(c) = cur.take() {
                spec.cases.push(c);
            }
            cur = Some(Case { entry: val.trim().to_string(), ..Default::default() });
            continue;
        }
        let c = cur.get_or_insert_with(|| Case { entry: "main".into(), ..Default::default() });
        let v = val.trim().to_string();
        match key {
            "expect" => c.expect.push(val),
            "trap" | "load" => {
                if !STATUSES.contains(&v.as_str()) {
                    return Err(format!("line {}: unknown status `{v}`", i + 1));
                }
                if key == "trap" {
                    c.trap = Some(v);
                } else {
                    c.load = Some(v);
                }
            }
            "trap-at" => c.trap_at = Some(v),
            "trap-arg" => c.trap_arg = Some(v),
            "backtrace" => c.backtrace = Some(v.split_whitespace().map(str::to_string).collect()),
            "patch" => {
                let mut it = v.split_whitespace().map(str::to_string);
                let at = it.next().ok_or(format!("line {}: patch needs a position", i + 1))?;
                let bytes: Vec<String> = it.collect();
                if bytes.is_empty() {
                    return Err(format!("line {}: patch needs bytes", i + 1));
                }
                c.patches.push((at, bytes));
            }
            "truncate" => c.truncate = Some(v),
            "vm-args" => c.vm_args.extend(v.split_whitespace().map(str::to_string)),
            _ => unreachable!(),
        }
    }
    if let Some(c) = cur.take() {
        spec.cases.push(c);
    }
    if spec.cases.is_empty() {
        spec.cases.push(Case { entry: "main".into(), ..Default::default() });
    }
    Ok(spec)
}

/// 整数と名前を + / - でつないだ式を評価する
fn eval(expr: &str, name: &dyn Fn(&str) -> Option<i64>) -> Result<i64, String> {
    let mut total = 0i64;
    let mut sign = 1i64;
    let mut term = String::new();
    let flush = |term: &mut String, sign: i64, total: &mut i64| -> Result<(), String> {
        let t = term.trim();
        if t.is_empty() {
            return Err(format!("bad expression `{expr}`"));
        }
        let v = parse_int(t).or_else(|| name(t)).ok_or(format!("unknown name `{t}` in `{expr}`"))?;
        *total += sign * v;
        term.clear();
        Ok(())
    };
    for ch in expr.chars() {
        if (ch == '+' || ch == '-') && !term.trim().is_empty() {
            flush(&mut term, sign, &mut total)?;
            sign = if ch == '+' { 1 } else { -1 };
        } else {
            term.push(ch);
        }
    }
    flush(&mut term, sign, &mut total)?;
    Ok(total)
}

/// ケースの patch と truncate をモジュールに当てる
fn apply(c: &Case, base: &[u8], m: &Module, labels: &HashMap<String, Option<u32>>) -> Result<Vec<u8>, String> {
    let natives = HEADER_SIZE as i64;
    let exports = natives + (ENTRY_SIZE * m.natives.len()) as i64;
    let gexports = exports + (ENTRY_SIZE * m.exports.len()) as i64;
    let funcs = gexports + (GEXP_SIZE * m.gexports.len()) as i64;
    let rom = funcs + (FUNC_SIZE * m.funcs.len()) as i64;
    let code = rom + m.rom.len() as i64;
    let size = base.len() as i64;
    let name = |n: &str| -> Option<i64> {
        Some(match n {
            "hdr" => 0,
            "natives" => natives,
            "exports" => exports,
            "gexports" => gexports,
            "funcs" => funcs,
            "rom" => rom,
            "code" => code,
            "size" => size,
            label => code + (*labels.get(label)?)? as i64,
        })
    };
    let mut out = base.to_vec();
    for (at, bytes) in &c.patches {
        let start = eval(at, &name)?;
        for (pos, b) in (start..).zip(bytes) {
            let v = eval(b, &name)?;
            if !(-128..=255).contains(&v) {
                return Err(format!("patch byte {v} out of range"));
            }
            if pos < 0 || pos as usize >= out.len() {
                return Err(format!("patch position {pos} is outside the module"));
            }
            out[pos as usize] = v as u8;
        }
    }
    if let Some(t) = &c.truncate {
        let n = eval(t, &name)?;
        if n < 0 || n as usize > out.len() {
            return Err(format!("truncate to {n} is outside the module"));
        }
        out.truncate(n as usize);
    }
    Ok(out)
}

fn features(pps_run: &Path) -> Result<Vec<String>, String> {
    let out = Command::new(pps_run).arg("--features").output().map_err(|e| format!("{}: {e}", pps_run.display()))?;
    Ok(String::from_utf8_lossy(&out.stdout).split_whitespace().map(str::to_string).collect())
}

fn run(pps_run: &Path, work: &Path, file: &Path) -> Result<bool, String> {
    let src = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let spec = parse_spec(&src)?;

    let feats = features(pps_run)?;
    for r in &spec.requires {
        let (neg, name) = match r.strip_prefix('!') {
            Some(n) => (true, n),
            None => (false, r.as_str()),
        };
        if feats.iter().any(|f| f == name) == neg {
            println!("skipped: requires {r} (VM features: {})", feats.join(" "));
            return Ok(false);
        }
    }

    let asm = assemble(&src).map_err(|e| format!("{}:{e}", file.display()))?;
    std::fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    let stem = file.file_stem().unwrap().to_string_lossy();
    let ppb = work.join(format!("{stem}.ppb"));
    std::fs::write(&ppb, asm.module.to_bytes()).map_err(|e| format!("{}: {e}", ppb.display()))?;

    let base = asm.module.to_bytes();
    let mut failures = Vec::new();
    for (ci, c) in spec.cases.iter().enumerate() {
        let path = if c.patches.is_empty() && c.truncate.is_none() {
            ppb.clone()
        } else {
            let bytes = apply(c, &base, &asm.module, &asm.labels).map_err(|e| format!("case `{}`: {e}", c.entry))?;
            let p = work.join(format!("{stem}.{ci}.ppb"));
            std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))?;
            p
        };
        let out = Command::new(pps_run)
            .args(&c.vm_args)
            .arg(&path)
            .arg(&c.entry)
            .output()
            .map_err(|e| format!("{}: {e}", pps_run.display()))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let code = out.status.code();
        let mut problems = Vec::new();

        let got: Vec<&str> = stdout.lines().collect();
        if got != c.expect.iter().map(String::as_str).collect::<Vec<_>>() {
            problems.push(format!("stdout differs\n  expected: {:?}\n  got:      {:?}", c.expect, got));
        }

        if let Some(l) = &c.load {
            let want = format!("load failed: {l} ");
            if code != Some(1) || !stderr.contains(&want) {
                problems.push(format!("expected load failure {l}, got exit {code:?}, stderr {stderr:?}"));
            }
        } else if let Some(t) = &c.trap {
            let mut want = format!("trap: {t} at pc=");
            if let Some(label) = &c.trap_at {
                match asm.labels.get(label) {
                    Some(Some(off)) => want.push_str(&off.to_string()),
                    Some(None) => return Err(format!("trap-at: label `{label}` is used in more than one function")),
                    None => return Err(format!("trap-at: no label `{label}`")),
                }
            }
            let line = stderr.lines().find(|l| l.starts_with("trap: ")).unwrap_or("");
            let pc_ok = if c.trap_at.is_some() {
                line.split_whitespace().take(4).collect::<Vec<_>>().join(" ") == want
            } else {
                line.starts_with(&want)
            };
            let arg_ok = c.trap_arg.as_ref().is_none_or(|a| line.contains(&format!(" arg={a}")));
            if let Some(bt) = &c.backtrace {
                let mut want_bt = Vec::new();
                for label in bt {
                    match asm.labels.get(label) {
                        Some(Some(off)) => want_bt.push(format!("  called from pc={off}")),
                        Some(None) => {
                            return Err(format!("backtrace: label `{label}` is used in more than one function"))
                        }
                        None => return Err(format!("backtrace: no label `{label}`")),
                    }
                }
                let got_bt: Vec<&str> = stderr.lines().filter(|l| l.starts_with("  called from ")).collect();
                if got_bt != want_bt.iter().map(String::as_str).collect::<Vec<_>>() {
                    problems.push(format!("backtrace differs\n  expected: {want_bt:?}\n  got:      {got_bt:?}"));
                }
            }
            if code != Some(1) || !pc_ok || !arg_ok {
                problems.push(format!(
                    "expected `{want}`{}, got exit {code:?}, stderr {stderr:?}",
                    c.trap_arg.as_ref().map(|a| format!(" arg={a}")).unwrap_or_default()
                ));
            }
        } else if code != Some(0) {
            problems.push(format!("expected success, got exit {code:?}, stderr {stderr:?}"));
        }

        if !problems.is_empty() {
            failures.push(format!("case `{}`:\n  {}", c.entry, problems.join("\n  ")));
        }
    }
    if failures.is_empty() {
        println!("ok: {} case(s)", spec.cases.len());
        Ok(true)
    } else {
        Err(failures.join("\n"))
    }
}

fn coverage(dir: &Path) -> Result<(), String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "ppsa"))
        .collect();
    files.sort();
    let mut ops = BTreeSet::new();
    let mut statuses = BTreeSet::new();
    for f in &files {
        let src = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let a = assemble(&src).map_err(|e| format!("{}:{e}", f.display()))?;
        ops.extend(a.used_ops);
        for c in parse_spec(&src)?.cases {
            statuses.extend(c.trap);
            statuses.extend(c.load);
        }
    }
    let missing_ops: Vec<&str> = OPCODES.iter().filter(|o| !ops.contains(&o.code)).map(|o| o.name).collect();
    let missing_st: Vec<&str> = STATUSES.iter().copied().filter(|s| !statuses.contains(*s)).collect();
    println!(
        "{} file(s), {}/{} opcodes, {}/{} statuses",
        files.len(),
        ops.len(),
        OPCODES.len(),
        statuses.len(),
        STATUSES.len()
    );
    if missing_ops.is_empty() && missing_st.is_empty() {
        Ok(())
    } else {
        Err(format!("not covered: opcodes {missing_ops:?}, statuses {missing_st:?}"))
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("run") => {
            let mut pps_run = None;
            let mut work = None;
            let mut file = None;
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--pps-run" => pps_run = it.next().map(PathBuf::from),
                    "--work" => work = it.next().map(PathBuf::from),
                    _ => file = Some(PathBuf::from(a)),
                }
            }
            match (pps_run, work, file) {
                (Some(t), Some(w), Some(f)) => match run(&t, &w, &f) {
                    Ok(true) => Ok(()),
                    Ok(false) => return ExitCode::from(SKIP),
                    Err(e) => Err(e),
                },
                _ => Err("usage: ppstest run --pps-run <pps_run> --work <dir> <file.ppsa>".into()),
            }
        }
        Some("coverage") if args.len() == 2 => coverage(Path::new(&args[1])),
        _ => Err("usage: ppstest run ... | ppstest coverage <dir>".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
