//! ppsc — pico-pico-script コンパイラ（.pico → .ppb、DESIGN.md §5）
//!
//! 字句解析（lexer）→ 構文解析（parser）→ 意味解析とコード生成（compile、emit）→ モジュール出力。
//! max_stack は ppstools の抽象実行（VM の検証器と同じ規則）で求める。

pub mod ast;
pub mod bind;
pub mod cli;
pub mod compile;
pub mod diag;
pub mod emit;
pub mod lexer;
pub mod lsp;
pub mod parser;
pub mod project;
pub mod testing;
pub mod types;

pub use compile::Output;
pub use diag::Diag;

use ppstools::debug::{module_hash, Line, Ppd};
use ppstools::disasm::{disassemble_with, Names};

/// ソースをコンパイルする。エラーは最初の1つで止める（v0）。
///
/// 構文木を再帰でたどるので、入れ子の深さ（parser の MAX_DEPTH）に見合うスタックを持つスレッドで動かす。
pub fn compile_str(src: &str) -> Result<Output, Diag> {
    compile_sources(&[src])
}

/// 複数の入力ファイルを1つのモジュールにコンパイルする（DESIGN.md §5）。
/// 宣言は指定順につなげて1つの名前空間として扱う。エラーの `pos.file` は `srcs` の添字。
pub fn compile_sources<S: AsRef<str>>(srcs: &[S]) -> Result<Output, Diag> {
    let srcs: Vec<String> = srcs.iter().map(|s| s.as_ref().to_string()).collect();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || compile_sources_on_this_thread(&srcs))
        .expect("cannot start compiler thread")
        .join()
        .expect("compiler thread panicked")
}

/// 今のスレッドでコンパイルする（スタックが足りることは呼び出し側が保証する）
pub fn compile_on_this_thread(src: &str) -> Result<Output, Diag> {
    compile_sources_on_this_thread(&[src])
}

pub fn compile_sources_on_this_thread<S: AsRef<str>>(srcs: &[S]) -> Result<Output, Diag> {
    if srcs.len() > u16::MAX as usize {
        return Err(Diag::new(diag::Pos::default(), "too many input files"));
    }
    let mut decls = Vec::new();
    for (i, src) in srcs.iter().enumerate() {
        let toks = lexer::lex_file(src.as_ref(), i as u16)?;
        decls.extend(parser::parse(toks)?);
    }
    compile::compile(&decls)
}

/// `--disasm` の出力（関数名・ネイティブ名・エクスポート名つき）
pub fn disasm(out: &Output) -> String {
    let names = Names::new(out.native_names.iter().chain(&out.export_names).chain(&out.gexport_names).cloned());
    disassemble_with(&out.module, &names, &out.func_names)
}

/// デバッグ情報（spec/debug.md）。`files` は入力ファイル名（コマンドラインの指定順）
pub fn debug_info<S: AsRef<str>>(out: &Output, files: &[S]) -> Ppd {
    Ppd {
        hash: module_hash(&out.module.to_bytes()),
        files: files.iter().map(|f| f.as_ref().to_string()).collect(),
        funcs: out.module.funcs.iter().zip(&out.func_names).map(|(f, n)| (f.code_off, n.clone())).collect(),
        lines: out.lines.iter().map(|(pc, p)| Line { pc: *pc, file: p.file, line: p.line, col: p.col }).collect(),
    }
}
