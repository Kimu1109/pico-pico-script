//! ppsasm <input.ppsa> -o <output.ppb>

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (input, output) = match args.as_slice() {
        [i, o, out] if o == "-o" => (i, out),
        [o, out, i] if o == "-o" => (i, out),
        _ => {
            eprintln!("usage: ppsasm <input.ppsa> -o <output.ppb>");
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
    match ppstools::asm::assemble(&src) {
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
