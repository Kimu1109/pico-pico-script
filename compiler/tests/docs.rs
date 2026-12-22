//! 資料（README.md・docs/language.md・docs/tutorial.md）の ```pico の例が、std/std.pico（`// with: std/math.pico` などの行がある例は、その数学の
//! ライブラリ（std/math.pico・math_f32・math_libm・str・bits・crc・time・io とボードの入出力）も）と一緒にコンパイルできること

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
    let libs: Vec<(String, String)> = [
        "math.pico",
        "math_f32.pico",
        "math_libm.pico",
        "str.pico",
        "bits.pico",
        "crc.pico",
        "time.pico",
        "io.pico",
        "gpio.pico",
        "i2c.pico",
        "spi.pico",
        "uart.pico",
        "adc.pico",
        "pwm.pico",
        "hal.pico",
        "event.pico",
        "collections.pico",
    ]
    .iter()
    .map(|n| (n.to_string(), std::fs::read_to_string(root.join("std").join(n)).unwrap()))
    .collect();
    let blocks = pico_blocks(&doc);
    assert!(blocks.len() >= min_blocks, "{path}: found only {} examples", blocks.len());
    let fails: Vec<String> = blocks
        .iter()
        .filter_map(|(start, src)| {
            // `// with: std/math.pico` などの行がある例は、その標準のライブラリも一緒にコンパイルする
            let withs: Vec<&str> =
                src.lines().filter_map(|l| l.trim().strip_prefix("// with:")).map(str::trim).collect();
            let mut srcs = vec![src.as_str(), std_decls.as_str()];
            let mut names = vec!["example".to_string(), "std/std.pico".to_string()];
            for (n, lib) in &libs {
                if withs.iter().any(|w| w.rsplit('/').next() == Some(n.as_str())) {
                    srcs.push(lib.as_str());
                    names.push(format!("std/{n}"));
                }
            }
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            ppsc::compile_sources(&srcs).err().map(|d| format!("{path}: example at line {start}: {}", d.render(&names)))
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

#[test]
fn tutorial_examples_compile() {
    check("docs/tutorial.md", 1);
}
