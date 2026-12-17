//! 一緒にコンパイルするファイルの決め方（DESIGN.md §5.1）：行頭の `// with: パス`

use std::path::{Path, PathBuf};

/// 行頭の `// key: value` を集める
pub fn directives(src: &str, key: &str) -> Vec<String> {
    let pre = format!("// {key}:");
    src.lines()
        .filter_map(|l| l.trim_start().strip_prefix(&pre))
        .map(|v| v.strip_prefix(' ').unwrap_or(v).trim_end().to_string())
        .collect()
}

/// `file`（ソースは `src`）の `// with:` で挙げたファイルのパス（`file` のディレクトリからの相対パスをつないだもの）
pub fn with_paths(file: &Path, src: &str) -> Vec<PathBuf> {
    let dir = file.parent().unwrap_or(Path::new(""));
    directives(src, "with").into_iter().filter(|w| !w.is_empty()).map(|w| dir.join(w)).collect()
}
