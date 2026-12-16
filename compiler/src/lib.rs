//! ppsc — pico-pico-script コンパイラ（.pico → .ppb、DESIGN.md §5）
//!
//! 字句解析（lexer）→ 構文解析（parser）→ 意味解析とコード生成（compile、emit）→ モジュール出力。
//! max_stack は ppstools の抽象実行（VM の検証器と同じ規則）で求める。

pub mod ast;
pub mod compile;
pub mod diag;
pub mod emit;
pub mod lexer;
pub mod parser;
pub mod testing;
pub mod types;

pub use compile::Output;
pub use diag::Diag;

use ppstools::disasm::{disassemble_with, Names};

/// ソースをコンパイルする。エラーは最初の1つで止める（v0）。
///
/// 構文木を再帰でたどるので、入れ子の深さ（parser の MAX_DEPTH）に見合うスタックを持つスレッドで動かす。
pub fn compile_str(src: &str) -> Result<Output, Diag> {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || compile_on_this_thread(&src))
        .expect("cannot start compiler thread")
        .join()
        .expect("compiler thread panicked")
}

/// 今のスレッドでコンパイルする（スタックが足りることは呼び出し側が保証する）
pub fn compile_on_this_thread(src: &str) -> Result<Output, Diag> {
    let toks = lexer::lex(src)?;
    let decls = parser::parse(toks)?;
    compile::compile(&decls)
}

/// `--disasm` の出力（関数名・ネイティブ名・エクスポート名つき）
pub fn disasm(out: &Output) -> String {
    let names = Names::new(out.native_names.iter().chain(&out.export_names).cloned());
    disassemble_with(&out.module, &names, &out.func_names)
}
