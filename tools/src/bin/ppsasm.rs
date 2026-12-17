//! ppsasm <input.ppsa> -o <output.ppb>（処理は `ppstools::cli::asm::main`）

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ppstools::cli::asm::main("ppsasm", &args)
}
