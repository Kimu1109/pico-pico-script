//! ファズターゲットの共通部分（tests/fuzz/README.md の「コンパイラ」）

use ppsc::Output;
use ppstools::debug::Ppd;
use ppstools::module::Module;

/// 構文木を再帰でたどるので、大きなスタックのスレッドで動かす（ppsc::compile_str と同じ 64MB）
pub fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new().stack_size(64 << 20).spawn(f).unwrap().join().unwrap()
}

/// コンパイルできたモジュールについて確かめること：
/// - 書き出したバイト列を読み直すと同じモジュールになる
/// - 各関数が検証の規則（spec/bytecode.md §6 手順5・6）を通り、max_stack が一致する
/// - 逆アセンブルがパニックせず、デバッグ情報（spec/debug.md）を書いて読み直せる
pub fn check_output(out: &Output, n_files: usize) {
    let bytes = out.module.to_bytes();
    let m = Module::parse(&bytes).unwrap_or_else(|e| panic!("compiled module does not parse: {e}"));
    assert_eq!(m, out.module, "module changed after a round trip");
    assert_eq!(m.to_bytes(), bytes);
    for (i, f) in m.funcs.iter().enumerate() {
        let s = ppstools::stack::max_stack(&m, i).unwrap_or_else(|e| panic!("function {i} does not verify: {e}"));
        assert_eq!(s, f.max_stack, "function {i}: max_stack");
    }
    let _ = ppsc::disasm(out);
    let files: Vec<String> = (0..n_files).map(|i| format!("f{i}.pico")).collect();
    let ppd = ppsc::debug_info(out, &files);
    Ppd::parse(&ppd.to_text()).unwrap_or_else(|e| panic!(".ppd does not parse: {e}"));
}
