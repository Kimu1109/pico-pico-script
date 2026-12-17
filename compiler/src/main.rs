//! ppsc — pico-pico-script コンパイラ（DESIGN.md §5）
//!
//! ppsc <input.pico>... -o <output.ppb> [--disasm] [-g]
//!
//! -g：デバッグ情報を output の拡張子を .ppd にしたファイルに書く（spec/debug.md）。.ppb は変わらない。
//!
//! 入力ファイルは複数指定でき、宣言を指定順につなげて1つのモジュールにする（DESIGN.md §5）。

use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: ppsc <input.pico>... [-o <output.ppb>] [--disasm] [-g]");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut inputs, mut output, mut dis, mut debug) = (Vec::new(), None::<String>, false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => match it.next() {
                Some(o) => output = Some(o.clone()),
                None => return usage(),
            },
            "--disasm" => dis = true,
            "-g" => debug = true,
            "-h" | "--help" => return usage(),
            s if s.starts_with('-') => return usage(),
            s => inputs.push(s.to_string()),
        }
    }
    if inputs.is_empty() || (output.is_none() && !dis) || (debug && output.is_none()) {
        return usage();
    }
    let mut srcs = Vec::new();
    for input in &inputs {
        match std::fs::read_to_string(input) {
            Ok(s) => srcs.push(s),
            Err(e) => {
                eprintln!("{input}: {e}");
                return ExitCode::from(1);
            }
        }
    }
    let out = match ppsc::compile_sources(&srcs) {
        Ok(o) => o,
        Err(d) => {
            eprintln!("{}", d.render(&inputs));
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
            if let Err(e) = std::fs::write(&path, ppsc::debug_info(&out, &inputs).to_text()) {
                eprintln!("{path}: {e}");
                return ExitCode::from(1);
            }
        }
    }
    if dis {
        print!("{}", ppsc::disasm(&out));
    }
    ExitCode::SUCCESS
}
