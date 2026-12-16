//! 壊れた入力でもコンパイラがパニックしないこと（エラーを返すだけ）。
//! テスト用の .pico を各位置で切り詰めたものと、1 文字を別の記号に置き換えたものを全部コンパイルする。

use std::path::Path;

fn sources() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests");
    let mut out = Vec::new();
    for dir in ["compiler", "compiler/errors", "e2e"] {
        for e in std::fs::read_dir(root.join(dir)).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "pico") {
                out.push(std::fs::read_to_string(p).unwrap());
            }
        }
    }
    out
}

#[test]
fn truncated_and_mutated_inputs_do_not_panic() {
    // 1回ごとにスレッドを作らないよう、大きなスタックのスレッド1つでまとめて回す
    std::thread::Builder::new().stack_size(64 << 20).spawn(run).unwrap().join().unwrap();
}

fn run() {
    let subst = ['(', ')', '{', '}', '[', ']', '-', '9', 'x', '\n', '"', '.', '=', ';', ':'];
    for src in sources() {
        let chars: Vec<char> = src.chars().collect();
        for i in 0..chars.len() {
            let t: String = chars[..i].iter().collect();
            let _ = ppsc::compile_on_this_thread(&t);
            let mut m = chars.clone();
            m[i] = subst[i % subst.len()];
            let m: String = m.into_iter().collect();
            let _ = ppsc::compile_on_this_thread(&m);
        }
    }
}
