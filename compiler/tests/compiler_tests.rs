//! cargo test でも tests/compiler のゴールデンと型エラーのテストを回す（e2e は VM が要るので CTest のみ）

use std::path::{Path, PathBuf};

fn picos(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "pico"))
        .collect();
    v.sort();
    v
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/compiler")
}

#[test]
fn golden() {
    let files = picos(&root());
    assert!(!files.is_empty());
    let fails: Vec<String> = files
        .iter()
        .filter_map(|p| ppsc::testing::check_golden(p, std::env::var_os("PPS_BLESS").is_some()).err())
        .collect();
    assert!(fails.is_empty(), "{}", fails.join("\n\n"));
}

#[test]
fn type_errors() {
    let files = picos(&root().join("errors"));
    assert!(files.len() >= 20, "DESIGN.md §8: 型エラーのテストは 20 個以上");
    let fails: Vec<String> = files.iter().filter_map(|p| ppsc::testing::check_error(p).err()).collect();
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

#[test]
fn multiple_errors() {
    let files = picos(&root().join("multi"));
    assert!(!files.is_empty());
    let fails: Vec<String> = files.iter().filter_map(|p| ppsc::testing::check_errors(p).err()).collect();
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}
