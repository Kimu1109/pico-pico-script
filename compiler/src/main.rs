//! ppsc — pico-pico-script コンパイラ（DESIGN.md §5）
//!
//! ppsc <input.pico> -o <output.ppb> [--disasm]

use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: ppsc <input.pico> [-o <output.ppb>] [--disasm]");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut input, mut output, mut dis) = (None, None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => match it.next() {
                Some(o) => output = Some(o.clone()),
                None => return usage(),
            },
            "--disasm" => dis = true,
            "-h" | "--help" => return usage(),
            s if s.starts_with('-') => return usage(),
            s if input.is_none() => input = Some(s.to_string()),
            _ => return usage(),
        }
    }
    let Some(input) = input else { return usage() };
    if output.is_none() && !dis {
        return usage();
    }
    let src = match std::fs::read_to_string(&input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{input}: {e}");
            return ExitCode::from(1);
        }
    };
    let out = match ppsc::compile_str(&src) {
        Ok(o) => o,
        Err(d) => {
            eprintln!("{}", d.render(&input));
            return ExitCode::from(1);
        }
    };
    if let Some(o) = output {
        if let Err(e) = std::fs::write(&o, out.module.to_bytes()) {
            eprintln!("{o}: {e}");
            return ExitCode::from(1);
        }
    }
    if dis {
        print!("{}", ppsc::disasm(&out));
    }
    ExitCode::SUCCESS
}
