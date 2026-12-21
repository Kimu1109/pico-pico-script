//! ppsc — pico-pico-script コンパイラ（.pico → .ppb、DESIGN.md §5）
//!
//! 字句解析（lexer）→ 構文解析（parser）→ 意味解析とコード生成（compile、emit）→ モジュール出力。
//! max_stack は ppstools の抽象実行（VM の検証器と同じ規則）で求める。

pub mod ast;
pub mod bind;
pub mod cli;
pub mod compile;
pub mod diag;
pub mod ed25519;
pub mod emit;
pub mod fmt;
pub mod generic;
pub mod interrupt;
pub mod json;
pub mod lexer;
pub mod lint;
pub mod lsp;
pub mod parser;
pub mod project;
pub mod serial;
pub mod testing;
pub mod types;
pub mod upload;

pub use compile::Output;
pub use diag::Diag;

use ppstools::debug::{module_hash, Line, Ppd};
use ppstools::disasm::{disassemble_with, Names};

/// ソースをコンパイルする。最初のエラーを返す（複数のエラーは `compile_sources_all`）。
///
/// 構文木を再帰でたどるので、入れ子の深さ（parser の MAX_DEPTH）に見合うスタックを持つスレッドで動かす。
pub fn compile_str(src: &str) -> Result<Output, Diag> {
    compile_sources(&[src])
}

/// 複数の入力ファイルを1つのモジュールにコンパイルする（DESIGN.md §5）。
/// 宣言は指定順につなげて1つの名前空間として扱う。エラーの `pos.file` は `srcs` の添字。最初のエラーを返す
pub fn compile_sources<S: AsRef<str>>(srcs: &[S]) -> Result<Output, Diag> {
    compile_sources_all(srcs, 1).map_err(|mut e| e.swap_remove(0))
}

/// 複数のエラーを `max_errors` 個まで集めてコンパイルする（DESIGN.md §5）。エラーは見つけた順で、1つ以上
pub fn compile_sources_all<S: AsRef<str>>(srcs: &[S], max_errors: usize) -> Result<Output, Vec<Diag>> {
    let srcs: Vec<String> = srcs.iter().map(|s| s.as_ref().to_string()).collect();
    on_big_stack(move || compile_sources_all_on_this_thread(&srcs, max_errors))
}

/// 今のスレッドでコンパイルする（スタックが足りることは呼び出し側が保証する）
pub fn compile_on_this_thread(src: &str) -> Result<Output, Diag> {
    compile_sources_on_this_thread(&[src])
}

pub fn compile_sources_on_this_thread<S: AsRef<str>>(srcs: &[S]) -> Result<Output, Diag> {
    compile_sources_all_on_this_thread(srcs, 1).map_err(|mut e| e.swap_remove(0))
}

pub fn compile_sources_all_on_this_thread<S: AsRef<str>>(srcs: &[S], max_errors: usize) -> Result<Output, Vec<Diag>> {
    analyze_on_this_thread(srcs, max_errors).0
}

/// コンパイルして、言語サーバー用の解析結果（名前の使用と宣言、トップレベルの名前）も返す（DESIGN.md §5.1）。
/// 構文のエラーがあっても、読めた部分を解析する（そのときのエラーは字句・構文のものだけ）
pub fn analyze_sources<S: AsRef<str>>(srcs: &[S], max_errors: usize) -> (Result<Output, Vec<Diag>>, compile::Analysis) {
    let srcs: Vec<String> = srcs.iter().map(|s| s.as_ref().to_string()).collect();
    on_big_stack(move || analyze_on_this_thread(&srcs, max_errors))
}

fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .expect("cannot start compiler thread")
        .join()
        .expect("compiler thread panicked")
}

/// 字句・構文のエラーはファイルごとに集め（字句のエラーはファイルごとに最初の1つ）、あれば意味のエラーは出さない。
/// 意味のエラーは宣言・文ごとに続けて集める（DESIGN.md §5）
fn analyze_on_this_thread<S: AsRef<str>>(
    srcs: &[S],
    max_errors: usize,
) -> (Result<Output, Vec<Diag>>, compile::Analysis) {
    let max = max_errors.max(1);
    if srcs.len() > u16::MAX as usize {
        return (Err(vec![Diag::new(diag::Pos::default(), "too many input files")]), Default::default());
    }
    let mut decls = Vec::new();
    let mut errors = Vec::new();
    for (i, src) in srcs.iter().enumerate() {
        if errors.len() >= max {
            break;
        }
        match lexer::lex_file(src.as_ref(), i as u16) {
            Ok(toks) => {
                let (d, e) = parser::parse_recover(toks, max - errors.len());
                decls.extend(d);
                errors.extend(e);
            }
            Err(e) => errors.push(e),
        }
    }
    errors.truncate(max);
    let (r, analysis) = compile::compile_analyze(&decls, max);
    if errors.is_empty() {
        (r, analysis)
    } else {
        (Err(errors), analysis)
    }
}

/// 警告（使われない変数・到達しない文）を集める。構文のエラーがあれば空（先にエラーを直す）。`pos.file` は `srcs` の添字
pub fn warnings<S: AsRef<str>>(srcs: &[S]) -> Vec<Diag> {
    let mut decls = Vec::new();
    for (i, src) in srcs.iter().enumerate() {
        match lexer::lex_file(src.as_ref(), i as u16) {
            Ok(toks) => {
                let (d, e) = parser::parse_recover(toks, 1);
                if !e.is_empty() {
                    return Vec::new();
                }
                decls.extend(d);
            }
            Err(_) => return Vec::new(),
        }
    }
    lint::lint(&decls)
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
