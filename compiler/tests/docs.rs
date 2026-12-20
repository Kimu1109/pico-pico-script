//! 資料（README.md・docs/language.md）の ```pico の例が、std/std.pico（`// with: std/math.pico` で始まる例は std/math.pico も）と一緒にコンパイルできること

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
    let math = std::fs::read_to_string(root.join("std/math.pico")).unwrap();
    let blocks = pico_blocks(&doc);
    assert!(blocks.len() >= min_blocks, "{path}: found only {} examples", blocks.len());
    let fails: Vec<String> = blocks
        .iter()
        .filter_map(|(start, src)| {
            // `// with: std/math.pico` で始まる例は、数学のライブラリも一緒にコンパイルする
            let r = if src.starts_with("// with: std/math.pico") {
                ppsc::compile_sources(&[src.as_str(), std_decls.as_str(), math.as_str()])
            } else {
                ppsc::compile_sources(&[src.as_str(), std_decls.as_str()])
            };
            r.err().map(|d| format!("{path}: example at line {start}: {}", d.render(&["example", "std/std.pico", "std/math.pico"])))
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
