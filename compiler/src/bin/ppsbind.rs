//! ppsbind — `extern fn` 宣言ファイルから C のグルーコードを生成する（DESIGN.md §6.1）
//!
//!   ppsbind DECL.pico... -o OUT.c --table NAME [--header OUT.h]
//!
//! 宣言ファイルの書き方は `ppsc::bind` と bind/README.md を参照。

use std::process::ExitCode;

use ppsc::bind::{generate, Input, Options};

fn usage() -> ExitCode {
    eprintln!("usage: ppsbind DECL.pico... -o OUT.c --table NAME [--header OUT.h]");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut inputs, mut out, mut table, mut header) = (Vec::new(), None, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let slot = match a.as_str() {
            "-o" => &mut out,
            "--table" => &mut table,
            "--header" => &mut header,
            "-h" | "--help" => return usage(),
            s if s.starts_with('-') => return usage(),
            s => {
                inputs.push(s.to_string());
                continue;
            }
        };
        match it.next() {
            Some(v) => *slot = Some(v.clone()),
            None => return usage(),
        }
    }
    let (Some(out), Some(table)) = (out, table) else { return usage() };
    if inputs.is_empty() {
        return usage();
    }
    let mut ins = Vec::new();
    for name in inputs {
        match std::fs::read_to_string(&name) {
            Ok(src) => ins.push(Input { name, src }),
            Err(e) => {
                eprintln!("{name}: {e}");
                return ExitCode::from(1);
            }
        }
    }
    // C ファイルからはヘッダをファイル名だけで #include する（同じディレクトリに置く前提）
    let hname = header.as_ref().map(|h| {
        std::path::Path::new(h).file_name().map_or(h.clone(), |f| f.to_string_lossy().into_owned())
    });
    let g = match generate(&ins, &Options { table, header: hname }) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    if let Err(e) = std::fs::write(&out, g.c) {
        eprintln!("{out}: {e}");
        return ExitCode::from(1);
    }
    if let (Some(h), Some(text)) = (header, g.h) {
        if let Err(e) = std::fs::write(&h, text) {
            eprintln!("{h}: {e}");
            return ExitCode::from(1);
        }
    }
    ExitCode::SUCCESS
}
