//! 資料（README.md・docs/language.md）の ```pico の例が、std/std.pico と一緒にコンパイルできること

use std::path::Path;

fn pico_blocks(doc: &str) -> Vec<(usize, String)> {
    let mut blocks = Vec::new();
    let mut cur: Option<(usize, String)> = None;
    for (n, line) in doc.lines().enumerate() {
        match &mut cur {
            None if line.trim_end() == "```pico" => cur = Some((n + 2, String::new())),
            Some((start, body)) if line.trim_end() == "```" => {
                blocks.push((*start, std::mem::take(body)));
                cur = None;
            }
            Some((_, body)) => {
                body.push_str(line);
                body.push('\n');
            }
            None => {}
        }
    }
    blocks
}

fn check(path: &str, min_blocks: usize) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let doc = std::fs::read_to_string(root.join(path)).unwrap();
    let std_decls = std::fs::read_to_string(root.join("std/std.pico")).unwrap();
    let blocks = pico_blocks(&doc);
    assert!(blocks.len() >= min_blocks, "{path}: found only {} examples", blocks.len());
    let fails: Vec<String> = blocks
        .iter()
        .filter_map(|(start, src)| {
            ppsc::compile_sources(&[src.as_str(), std_decls.as_str()])
                .err()
                .map(|d| format!("{path}: example at line {start}: {}", d.render(&["example", "std/std.pico"])))
        })
        .collect();
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

#[test]
fn language_guide_examples_compile() {
    check("docs/language.md", 10);
}

#[test]
fn readme_examples_compile() {
    check("README.md", 1);
}
