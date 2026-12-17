//! ppsc — pico-pico-script コンパイラ（DESIGN.md §5）
//!
//! ppsc <input.pico>... -o <output.ppb> [--disasm] [-g]
//!
//! -g：デバッグ情報を output の拡張子を .ppd にしたファイルに書く（spec/debug.md）。.ppb は変わらない。
//!
//! 入力ファイルは複数指定でき、宣言を指定順につなげて1つのモジュールにする（DESIGN.md §5）。

use std::process::ExitCode;

fn usage(prog: &str) -> ExitCode {
    eprintln!("usage: {prog} <input.pico>... [-o <output.ppb>] [--disasm] [-g]");
    ExitCode::from(2)
}

/// `args` はプログラム名を除いた引数。`prog` は使い方の表示に使う名前（`ppsasm` や `pps asm`）
pub fn main(prog: &str, args: &[String]) -> ExitCode {
    let (mut inputs, mut output, mut dis, mut debug) = (Vec::new(), None::<String>, false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => match it.next() {
                Some(o) => output = Some(o.clone()),
                None => return usage(prog),
            },
            "--disasm" => dis = true,
            "-g" => debug = true,
            "-h" | "--help" => return usage(prog),
            s if s.starts_with('-') => return usage(prog),
            s => inputs.push(s.to_string()),
        }
    }
    if inputs.is_empty() || (output.is_none() && !dis) || (debug && output.is_none()) {
        return usage(prog);
    }
    compile_files(&inputs, output.as_deref(), dis, debug)
}

/// 入力をコンパイルして、output（.ppb、debug なら隣に .ppd）に書き、dis なら逆アセンブルを表示する
pub fn compile_files(inputs: &[String], output: Option<&str>, dis: bool, debug: bool) -> ExitCode {
    let mut srcs = Vec::new();
    for input in inputs {
        match std::fs::read_to_string(input) {
            Ok(s) => srcs.push(s),
            Err(e) => {
                eprintln!("{input}: {e}");
                return ExitCode::from(1);
            }
        }
    }
    let out = match crate::compile_sources(&srcs) {
        Ok(o) => o,
        Err(d) => {
            eprintln!("{}", d.render(inputs));
            return ExitCode::from(1);
        }
    };
    if let Some(o) = output {
        if let Err(e) = std::fs::write(&o, out.module.to_bytes()) {
            eprintln!("{o}: {e}");
            return ExitCode::from(1);
        }
        if debug {
            let path = match o.strip_suffix(".ppb") {
                Some(stem) => format!("{stem}.ppd"),
                None => format!("{o}.ppd"),
            };
            if let Err(e) = std::fs::write(&path, crate::debug_info(&out, inputs).to_text()) {
                eprintln!("{path}: {e}");
                return ExitCode::from(1);
            }
        }
    }
    if dis {
        print!("{}", crate::disasm(&out));
    }
    ExitCode::SUCCESS
}
