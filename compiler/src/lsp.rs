//! 言語サーバー（DESIGN.md §5.1）
use std::process::ExitCode;

pub fn serve_stdio() -> ExitCode {
    eprintln!("pps lsp: not implemented yet");
    ExitCode::from(2)
}
