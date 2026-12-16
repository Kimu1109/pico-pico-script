//! ppsc — pico-pico-script コンパイラ（.pico → .ppb）
//!
//! P3 で実装する（docs/DESIGN.md §5）。今は引数の確認だけを行う。

use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: ppsc <input.pico> -o <output.ppb> [--disasm]");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        return usage();
    }
    eprintln!("ppsc: not implemented yet (phase P3)");
    ExitCode::from(1)
}
