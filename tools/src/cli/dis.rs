//! ppsdis <module.ppb> [--name NAME]... [--ppd FILE] [--pc PC]...
//!
//! ネイティブ表とエクスポート表は名前のハッシュしか持たないので、
//! 既知の名前（標準のネイティブ関数・テスト用の関数と main）と --name で渡した名前で表示する。
//!
//! デバッグ情報（spec/debug.md）：--ppd で渡すか、module.ppb の隣に module.ppd があれば読み、
//! 関数の名前を付け、文の先頭の命令の前にソースの位置と行をはさむ。
//! --pc PC（10 進、0x を付ければ 16 進）は、逆アセンブルの代わりに pc（pps_run やマイコンが表示したトラップの位置・
//! 呼び出し元）を `PC: 関数 (ファイル:行:列)` の形で示す。

use std::collections::HashMap;
use std::process::ExitCode;

use crate::debug::{module_hash, Ppd};
use crate::disasm::{disassemble_with, Names};
use crate::module::Module;

const USAGE_ARGS: &str = "<module.ppb> [--name NAME]... [--ppd FILE] [--pc PC]...";

fn parse_pc(s: &str) -> Option<u32> {
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

/// .ppd を読む。explicit でなければ（隣を探したなら）、ないときは黙って None、合わなければ警告して None
fn load_ppd(path: &str, explicit: bool, bytes: &[u8]) -> Result<Option<Ppd>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) if !explicit => return Ok(None),
        Err(e) => return Err(format!("{path}: {e}")),
    };
    let d = Ppd::parse(&text).map_err(|e| format!("{path}: {e}"))?;
    if d.hash != module_hash(bytes) {
        let msg = format!("{path}: does not match the module (rebuild with ppsc -g)");
        if explicit {
            return Err(msg);
        }
        eprintln!("warning: {msg}");
        return Ok(None);
    }
    Ok(Some(d))
}

/// 逆アセンブルの命令の行（"  0015  LDL0"）の pc
fn line_pc(l: &str) -> Option<u32> {
    let rest = l.strip_prefix("  ")?;
    let (hex, _) = rest.split_once("  ")?;
    u32::from_str_radix(hex, 16).ok()
}

/// ソースの行（読めなければ None）
fn source_line<'a>(cache: &'a mut HashMap<String, Option<Vec<String>>>, file: &str, line: u32) -> Option<&'a str> {
    let lines = cache
        .entry(file.to_string())
        .or_insert_with(|| std::fs::read_to_string(file).ok().map(|s| s.lines().map(str::to_string).collect()));
    lines.as_ref()?.get(line.checked_sub(1)? as usize).map(|s| s.trim())
}

/// `args` はプログラム名を除いた引数。`prog` は使い方の表示に使う名前（`ppsasm` や `pps asm`）
pub fn main(prog: &str, args: &[String]) -> ExitCode {
    let mut names =
        Names::new(["print_i32", "print_u32", "print_str", "millis", "check", "test_add", "main"]);
    let (mut input, mut ppd_path, mut pcs) = (None, None, Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--name" | "--ppd" | "--pc" => {
                let Some(v) = it.next() else {
                    eprintln!("{a} needs a value");
                    return ExitCode::from(2);
                };
                match a.as_str() {
                    "--name" => names.add(v.clone()),
                    "--ppd" => ppd_path = Some(v.clone()),
                    _ => match parse_pc(v) {
                        Some(pc) => pcs.push(pc),
                        None => {
                            eprintln!("bad pc: {v}");
                            return ExitCode::from(2);
                        }
                    },
                }
            }
            _ if input.is_none() && !a.starts_with('-') => input = Some(a.clone()),
            _ => {
                eprintln!("usage: {prog} {USAGE_ARGS}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(input) = input else {
        eprintln!("usage: {prog} {USAGE_ARGS}");
        return ExitCode::from(2);
    };
    let bytes = match std::fs::read(&input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{input}: {e}");
            return ExitCode::from(2);
        }
    };
    let m = match Module::parse(&bytes) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{input}: {e}");
            return ExitCode::from(1);
        }
    };
    let ppd = match &ppd_path {
        Some(p) => load_ppd(p, true, &bytes),
        None => match input.strip_suffix(".ppb") {
            Some(stem) => load_ppd(&format!("{stem}.ppd"), false, &bytes),
            None => Ok(None),
        },
    };
    let ppd = match ppd {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };

    if !pcs.is_empty() {
        let Some(d) = &ppd else {
            eprintln!("--pc needs debug information (ppsc -g, or --ppd FILE)");
            return ExitCode::from(1);
        };
        let mut ok = true;
        for pc in pcs {
            match d.lookup(pc).filter(|_| (pc as usize) < m.code.len()) {
                Some(w) => println!("{pc}: {w}"),
                None => {
                    println!("{pc}: outside the code");
                    ok = false;
                }
            }
        }
        return if ok { ExitCode::SUCCESS } else { ExitCode::from(1) };
    }

    let func_names: Vec<String> = ppd.as_ref().map(|d| d.funcs.iter().map(|(_, n)| n.clone()).collect()).unwrap_or_default();
    let text = disassemble_with(&m, &names, &func_names);
    let Some(d) = &ppd else {
        print!("{text}");
        return ExitCode::SUCCESS;
    };
    let mut cache = HashMap::new();
    let mut out = String::new();
    for l in text.lines() {
        if let Some(pc) = line_pc(l) {
            if let Ok(i) = d.lines.binary_search_by_key(&pc, |x| x.pc) {
                let x = &d.lines[i];
                let file = &d.files[x.file as usize];
                out.push_str(&format!("        ; {file}:{}:{}", x.line, x.col));
                if let Some(src) = source_line(&mut cache, file, x.line) {
                    out.push_str(&format!("  {src}"));
                }
                out.push('\n');
            }
        }
        out.push_str(l);
        out.push('\n');
    }
    print!("{out}");
    ExitCode::SUCCESS
}
