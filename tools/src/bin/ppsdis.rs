//! ppsdis <module.ppb> [--name NAME]...
//!
//! ネイティブ表とエクスポート表は名前のハッシュしか持たないので、
//! 既知の名前（posix ポートのネイティブ関数と main）と --name で渡した名前で表示する。

use std::process::ExitCode;

use ppstools::disasm::{disassemble, Names};
use ppstools::module::Module;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut names = Names::new(["print_i32", "print_u32", "print_str", "assert", "test_add", "main"]);
    let mut input = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--name" {
            match it.next() {
                Some(n) => names.add(n.clone()),
                None => {
                    eprintln!("--name needs a value");
                    return ExitCode::from(2);
                }
            }
        } else if input.is_none() {
            input = Some(a.clone());
        } else {
            input = None;
            break;
        }
    }
    let Some(input) = input else {
        eprintln!("usage: ppsdis <module.ppb> [--name NAME]...");
        return ExitCode::from(2);
    };
    let bytes = match std::fs::read(&input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{input}: {e}");
            return ExitCode::from(2);
        }
    };
    match Module::parse(&bytes) {
        Ok(m) => {
            print!("{}", disassemble(&m, &names));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{input}: {e}");
            ExitCode::from(1)
        }
    }
}
