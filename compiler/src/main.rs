//! tsc — tinyscript コンパイラ（.tsl → .tsb）
//!
//! P3 で実装する（docs/DESIGN.md §5）。今は引数の確認だけを行う。

use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: tsc <input.tsl> -o <output.tsb> [--disasm]");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        return usage();
    }
    eprintln!("tsc: not implemented yet (phase P3)");
    ExitCode::from(1)
}
