//! pps — pico-pico-script の道具をまとめたコマンド（DESIGN.md §5.1）
//!
//!   pps build <in.pico>... [-o out.ppb] [-g] [--disasm]
//!   pps check <in.pico>...
//!   pps run <in.pico>... [--export NAME] [-- pps_run のオプション...]
//!   pps run <module.ppb> [--export NAME] [-- pps_run のオプション...]
//!   pps upload <in.pico|module.ppb>... [--port PORT | --exec CMD] [--run [EXPORT]] [--save PATH]
//!                                実機の NSH に送る（NuttX の pps recv、DESIGN.md §10.3）
//!   pps keygen NAME | pps sign M.ppb --key NAME.sec
//!                                署名の鍵を作る・署名つきの入れ物 .ppbs を作る（DESIGN.md §10.12）
//!   pps dis | asm | bind ...     ppsdis・ppsasm・ppsbind と同じ
//!   pps lsp                      言語サーバー（標準入出力）
//!
//! build・check・run は、最初の入力の行頭の `// with: パス` で挙げたファイル（そのファイルからの相対パス）を入力の後ろに足す。

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const USAGE: &str = "usage: pps <command> [args...]

commands:
  build <in.pico>... [-o out.ppb] [-g] [--disasm] [--max-errors N]
                                                    compile (-o defaults to the first input with .ppb)
  check <in.pico>... [--max-errors N]               type-check only (at most N errors, default 20, 0 = no limit)
  fmt [--check] <in.pico>... | -                   format in place (--check: only report; -: stdin to stdout)
  run <in.pico|module.ppb>... [--export NAME] [-- pps_run options...]
                                                    compile with -g and run with pps_run
  upload <in.pico|module.ppb>... [--port PORT | --exec CMD] [--run [EXPORT]] [--save PATH]
                                                    send to NSH on a board (pps recv) and run it,
                                                    or save it with --save (and run it with --run)
  keygen <NAME>                                     make a signing key pair (NAME.sec, NAME.pub; Ed25519)
  sign <module.ppb> --key NAME.sec [-o out.ppbs]    sign a module into a .ppbs container (DESIGN.md 10.12)
  dis <module.ppb> [--ppd FILE] [--pc PC]...        disassemble (ppsdis)
  asm <in.ppsa> -o <out.ppb>                        assemble (ppsasm)
  bind DECL.pico... -o OUT.c --table NAME [--header OUT.h]   C bindings (ppsbind)
  lsp                                               language server on stdin/stdout

`// with: PATH` lines in the first input add more inputs (relative to that file).
pps run looks for pps_run in $PPS_RUN, next to pps, in ./build/vm/, then in PATH.";

pub fn main(prog: &str, args: &[String]) -> ExitCode {
    let Some((cmd, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match cmd.as_str() {
        "build" => build(rest),
        "check" => check(rest),
        "fmt" => fmt_files(rest),
        "run" => run(rest),
        "upload" => super::upload::main(rest),
        "keygen" => super::sign::keygen(rest),
        "sign" => super::sign::sign(rest),
        "dis" => ppstools::cli::dis::main(&format!("{prog} dis"), rest),
        "asm" => ppstools::cli::asm::main(&format!("{prog} asm"), rest),
        "bind" => super::bind::main(&format!("{prog} bind"), rest),
        "lsp" => crate::lsp::serve_stdio(),
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        "-V" | "--version" => {
            println!("pps {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("pps: unknown command '{cmd}'\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// `pps fmt [--check] FILE...`（`-` は標準入力を整形して標準出力へ）
fn fmt_files(args: &[String]) -> ExitCode {
    const U: &str = "fmt [--check] <in.pico>... | -";
    let (mut check, mut inputs) = (false, Vec::new());
    for a in args {
        match a.as_str() {
            "--check" => check = true,
            "-" => inputs.push(a.clone()),
            s if s.starts_with('-') => return usage(U),
            s => inputs.push(s.to_string()),
        }
    }
    if inputs.is_empty() {
        return usage(U);
    }
    let mut code = ExitCode::SUCCESS;
    for f in &inputs {
        let src = if f == "-" { std::io::read_to_string(std::io::stdin()) } else { std::fs::read_to_string(f) };
        let src = match src {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{f}: {e}");
                code = ExitCode::from(1);
                continue;
            }
        };
        let out = match crate::fmt::format(&src) {
            Ok(o) => o,
            Err(d) => {
                eprintln!("{}", d.render(std::slice::from_ref(f)));
                code = ExitCode::from(1);
                continue;
            }
        };
        if check {
            if out != src {
                eprintln!("{f}: not formatted (run `pps fmt {f}`)");
                code = ExitCode::from(1);
            }
        } else if f == "-" {
            print!("{out}");
        } else if out != src {
            if let Err(e) = std::fs::write(f, out) {
                eprintln!("{f}: {e}");
                code = ExitCode::from(1);
            }
        }
    }
    code
}

fn usage(line: &str) -> ExitCode {
    eprintln!("usage: pps {line}");
    ExitCode::from(2)
}

/// 入力に、最初の入力の `// with:` のファイルを足す（すでに入力にあるものは足さない）
pub(crate) fn expand_with(inputs: &[String]) -> Result<Vec<String>, String> {
    let mut all: Vec<String> = inputs.to_vec();
    let first = Path::new(&inputs[0]);
    let src = std::fs::read_to_string(first).map_err(|e| format!("{}: {e}", first.display()))?;
    for p in crate::project::with_paths(first, &src) {
        let s = p.to_string_lossy().into_owned();
        if !all.iter().any(|a| same_file(Path::new(a), &p)) {
            all.push(s);
        }
    }
    Ok(all)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

fn with_suffix(input: &str, ext: &str) -> String {
    match input.strip_suffix(".pico") {
        Some(stem) => format!("{stem}.{ext}"),
        None => format!("{input}.{ext}"),
    }
}

fn build(args: &[String]) -> ExitCode {
    const U: &str = "build <in.pico>... [-o out.ppb] [-g] [--disasm] [--max-errors N]";
    let (mut inputs, mut output, mut dis, mut debug) = (Vec::new(), None::<String>, false, false);
    let mut max_errors = crate::diag::DEFAULT_MAX_ERRORS;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--max-errors" => match it.next().and_then(|n| super::build::parse_max_errors(n)) {
                Some(n) => max_errors = n,
                None => return usage(U),
            },
            "-o" => match it.next() {
                Some(o) => output = Some(o.clone()),
                None => return usage(U),
            },
            "--disasm" => dis = true,
            "-g" => debug = true,
            s if s.starts_with('-') => return usage(U),
            s => inputs.push(s.to_string()),
        }
    }
    if inputs.is_empty() {
        return usage(U);
    }
    let output = output.unwrap_or_else(|| with_suffix(&inputs[0], "ppb"));
    let all = match expand_with(&inputs) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    super::build::compile_files(&all, Some(&output), dis, debug, max_errors)
}

fn check(args: &[String]) -> ExitCode {
    const U: &str = "check <in.pico>... [--max-errors N]";
    let (mut inputs, mut max_errors) = (Vec::new(), crate::diag::DEFAULT_MAX_ERRORS);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--max-errors" => match it.next().and_then(|n| super::build::parse_max_errors(n)) {
                Some(n) => max_errors = n,
                None => return usage(U),
            },
            s if s.starts_with('-') => return usage(U),
            s => inputs.push(s.to_string()),
        }
    }
    if inputs.is_empty() {
        return usage(U);
    }
    let all = match expand_with(&inputs) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    super::build::compile_files(&all, None, false, false, max_errors)
}

/// pps_run を探す：$PPS_RUN、pps と同じディレクトリ、./build/vm/、PATH の順
pub fn find_pps_run() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "pps_run.exe" } else { "pps_run" };
    if let Some(p) = std::env::var_os("PPS_RUN").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let mut cands = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        cands.push(dir.join(exe));
    }
    cands.push(Path::new("build").join("vm").join(exe));
    if let Some(path) = std::env::var_os("PATH") {
        cands.extend(std::env::split_paths(&path).map(|d| d.join(exe)));
    }
    cands.into_iter().find(|p| p.is_file())
}

fn run(args: &[String]) -> ExitCode {
    const U: &str =
        "run <in.pico>... | <module.ppb> [--export NAME] [--task NAME]... [--rounds N] [-- pps_run options...]";
    let (mut inputs, mut export, mut opts) = (Vec::new(), None::<String>, Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--export" => match it.next() {
                Some(e) => export = Some(e.clone()),
                None => return usage(U),
            },
            // タスクを動かす（pps_run の --task・--rounds と同じ。`--` の後ろに書かなくてよい）
            f @ ("--task" | "--rounds") => match it.next() {
                Some(v) => opts.extend([f.to_string(), v.clone()]),
                None => return usage(U),
            },
            "--" => {
                opts.extend(it.by_ref().cloned());
            }
            s if s.starts_with('-') => return usage(U),
            s => inputs.push(s.to_string()),
        }
    }
    if inputs.is_empty() {
        return usage(U);
    }
    let Some(pps_run) = find_pps_run() else {
        eprintln!(
            "pps: pps_run not found (looked at $PPS_RUN, next to pps, ./build/vm/ and PATH).\n\
             build it with: cmake -S . -B build && cmake --build build"
        );
        return ExitCode::from(2);
    };
    let ppb_input = inputs.len() == 1 && inputs[0].ends_with(".ppb");
    let tmp = std::env::temp_dir().join(format!("pps-run-{}", std::process::id()));
    let module = if ppb_input {
        PathBuf::from(&inputs[0])
    } else {
        let all = match expand_with(&inputs) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(1);
            }
        };
        if let Err(e) = std::fs::create_dir_all(&tmp) {
            eprintln!("{}: {e}", tmp.display());
            return ExitCode::from(1);
        }
        let stem = Path::new(&inputs[0]).file_stem().map_or("out".into(), |s| s.to_string_lossy().into_owned());
        let out = tmp.join(format!("{stem}.ppb"));
        // .ppd のファイル名は入力のとおり（カレントディレクトリからの相対）なので、pps_run はソースの行を引ける
        let code = super::build::compile_files(
            &all,
            Some(&out.to_string_lossy()),
            false,
            true,
            crate::diag::DEFAULT_MAX_ERRORS,
        );
        if code != ExitCode::SUCCESS {
            let _ = std::fs::remove_dir_all(&tmp);
            return code;
        }
        out
    };
    let mut cmd = Command::new(&pps_run);
    cmd.args(&opts).arg(&module);
    if let Some(e) = &export {
        cmd.arg(e);
    }
    let status = cmd.status();
    if !ppb_input {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    match status {
        Ok(s) => match s.code() {
            Some(c) => ExitCode::from(c.clamp(0, 255) as u8),
            None => ExitCode::from(1),
        },
        Err(e) => {
            eprintln!("{}: {e}", pps_run.display());
            ExitCode::from(2)
        }
    }
}
