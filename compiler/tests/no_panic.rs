//! 壊れた入力でもコンパイラがパニックしないこと（エラーを返すだけ）。
//! テスト用の .pico を各位置で切り詰めたものと、1 文字を別の記号に置き換えたものを全部コンパイルする。
//! 置き換えたものの一部（3 つに 1 つ）は、エラーを集める（上限 20。DESIGN.md §5）コンパイルでも試し、最初のエラーが上限 1 のときと同じことも確かめる。

use std::path::Path;

fn sources() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests");
    let mut out = Vec::new();
    for dir in ["compiler", "compiler/errors", "compiler/multi", "e2e"] {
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
            let first = ppsc::compile_on_this_thread(&m).err().map(|d| (d.pos, d.msg));
            if i % 3 != 0 {
                continue;
            }
            let all = ppsc::compile_sources_all_on_this_thread(&[&m], 20);
            let all_first = all.as_ref().err().map(|ds| {
                assert!(!ds.is_empty() && ds.len() <= 20);
                (ds[0].pos, ds[0].msg.clone())
            });
            assert_eq!(first, all_first, "first error differs with --max-errors 20:\n{m}");
        }
    }
}
