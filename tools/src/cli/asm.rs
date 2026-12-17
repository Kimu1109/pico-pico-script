//! ppsasm <input.ppsa> -o <output.ppb>

use std::process::ExitCode;

/// `args` はプログラム名を除いた引数。`prog` は使い方の表示に使う名前（`ppsasm` や `pps asm`）
pub fn main(prog: &str, args: &[String]) -> ExitCode {
    let (input, output) = match args {
        [i, o, out] if o == "-o" => (i, out),
        [o, out, i] if o == "-o" => (i, out),
        _ => {
            eprintln!("usage: {prog} <input.ppsa> -o <output.ppb>");
            return ExitCode::from(2);
        }
    };
    let src = match std::fs::read_to_string(input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{input}: {e}");
            return ExitCode::from(2);
        }
    };
    match crate::asm::assemble(&src) {
        Ok(a) => {
            if let Err(e) = std::fs::write(output, a.module.to_bytes()) {
                eprintln!("{output}: {e}");
                return ExitCode::from(2);
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{input}:{e}");
            ExitCode::from(1)
        }
    }
}
