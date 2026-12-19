//! 言語サーバー `pps lsp`（DESIGN.md §5.1）：標準入出力の JSON-RPC（LSP）
//!
//! - 文書全体の同期。開いている文書を、行頭の `// with:` の規則でまとめてコンパイルする
//!   （ほかの開いている文書から `// with:` で参照されていれば、その文書を起点にする）
//! - 診断（最初のエラー1件）・ホバー・定義へ移動・補完
//!
//! 位置：コンパイラは行・列を 1 から（列は文字＝Unicode のコードポイントで数える）、LSP は 0 から UTF-16 で数える。

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use crate::compile::{Analysis, SymRef, TopName, BUILTINS};
use crate::diag::{Diag, Pos};
use crate::json::Json;

/// 一緒にコンパイルするファイルの組
struct Group {
    /// 正規化したパス（先頭が起点）
    files: Vec<PathBuf>,
    srcs: Vec<String>,
    /// コンパイルのエラー（見つけた順。Ok なら空）
    errors: Vec<Diag>,
    analysis: Analysis,
}

#[derive(Default)]
pub struct Server {
    /// 開いている文書：正規化したパス → (URI, 内容)
    docs: HashMap<PathBuf, (String, String)>,
    /// 最後にトップレベルの名前が取れた解析（構文エラーで書きかけのときの補完に使う）。起点のパス → 名前
    last_names: HashMap<PathBuf, Vec<TopName>>,
    shutdown: bool,
    /// 診断を出したことのある URI（消すときに空の診断を送る）
    diag_uris: Vec<String>,
}

/// 1つのメッセージを処理した結果
pub enum Step {
    Continue,
    Exit(u8),
}

impl Server {
    pub fn new() -> Server {
        Server::default()
    }

    /// メッセージ1つを処理し、送るメッセージ（応答と通知）を返す
    pub fn handle(&mut self, msg: &Json) -> (Vec<Json>, Step) {
        let method = msg.get("method").as_str().unwrap_or("");
        let id = msg.get("id").clone();
        let params = msg.get("params");
        let mut out = Vec::new();
        let reply = |result: Json| Json::obj([("jsonrpc", Json::str("2.0")), ("id", id.clone()), ("result", result)]);
        match method {
            "initialize" => out.push(reply(Json::obj([
                (
                    "capabilities",
                    Json::obj([
                        ("textDocumentSync", Json::num(1)),
                        ("hoverProvider", Json::Bool(true)),
                        ("definitionProvider", Json::Bool(true)),
                        ("completionProvider", Json::obj([("triggerCharacters", Json::Arr(vec![Json::str(".")]))])),
                    ]),
                ),
                (
                    "serverInfo",
                    Json::obj([("name", Json::str("pps")), ("version", Json::str(env!("CARGO_PKG_VERSION")))]),
                ),
            ]))),
            "initialized" | "$/setTrace" | "$/cancelRequest" | "workspace/didChangeConfiguration" => {}
            "shutdown" => {
                self.shutdown = true;
                out.push(reply(Json::Null));
            }
            "exit" => return (out, Step::Exit(if self.shutdown { 0 } else { 1 })),
            "textDocument/didOpen" => {
                let uri = params.at("textDocument.uri").as_str().unwrap_or("").to_string();
                let text = params.at("textDocument.text").as_str().unwrap_or("").to_string();
                self.docs.insert(uri_to_path(&uri), (uri, text));
                out.extend(self.diagnostics());
            }
            "textDocument/didChange" => {
                let uri = params.at("textDocument.uri").as_str().unwrap_or("");
                // 全体の同期なので、最後の変更が文書全体
                if let Some(text) = params.get("contentChanges").as_arr().last().and_then(|c| c.get("text").as_str()) {
                    self.docs.insert(uri_to_path(uri), (uri.to_string(), text.to_string()));
                }
                out.extend(self.diagnostics());
            }
            "textDocument/didClose" => {
                let uri = params.at("textDocument.uri").as_str().unwrap_or("");
                self.docs.remove(&uri_to_path(uri));
                out.extend(self.diagnostics());
            }
            "textDocument/hover" => {
                let r = self.at_cursor(params).map_or(Json::Null, |(_, _, r)| {
                    Json::obj([(
                        "contents",
                        Json::obj([
                            ("kind", Json::str("markdown")),
                            ("value", Json::str(format!("```pico\n{}\n```", r.info))),
                        ]),
                    )])
                });
                out.push(reply(r));
            }
            "textDocument/definition" => {
                let r = self.at_cursor(params).map_or(Json::Null, |(g, _, r)| {
                    let f = &g.files[r.def.file as usize];
                    let len = name_len_at(&g.srcs[r.def.file as usize], r.def);
                    Json::obj([
                        ("uri", Json::str(self.uri_of(f))),
                        ("range", range(&g.srcs[r.def.file as usize], r.def, len)),
                    ])
                });
                out.push(reply(r));
            }
            "textDocument/completion" => {
                let r = self.completion(params);
                out.push(reply(r));
            }
            _ if !id.is_null() => out.push(Json::obj([
                ("jsonrpc", Json::str("2.0")),
                ("id", id.clone()),
                ("error", Json::obj([("code", Json::num(-32601)), ("message", Json::str(format!("unknown method {method}")))])),
            ])),
            _ => {}
        }
        (out, Step::Continue)
    }

    fn uri_of(&self, p: &Path) -> String {
        self.docs.get(p).map_or_else(|| path_to_uri(p), |(u, _)| u.clone())
    }

    fn text_of(&self, p: &Path) -> Option<String> {
        match self.docs.get(p) {
            Some((_, t)) => Some(t.clone()),
            None => std::fs::read_to_string(p).ok(),
        }
    }

    /// `p` を起点にした組のファイル（起点 + `// with:`）
    fn group_files(&self, p: &Path) -> Vec<PathBuf> {
        let mut files = vec![p.to_path_buf()];
        if let Some(src) = self.text_of(p) {
            for w in crate::project::with_paths(p, &src) {
                let w = normalize(&w);
                if !files.contains(&w) {
                    files.push(w);
                }
            }
        }
        files
    }

    /// 文書 `p` をコンパイルするときの起点：ほかの開いている文書の `// with:` に `p` があればその文書、なければ `p`
    fn root_of(&self, p: &Path) -> PathBuf {
        let mut roots: Vec<&PathBuf> = self.docs.keys().filter(|d| d.as_path() != p).collect();
        roots.sort();
        roots.into_iter().find(|d| self.group_files(d)[1..].iter().any(|f| f == p)).cloned().unwrap_or(p.to_path_buf())
    }

    fn analyze(&mut self, root: &Path) -> Group {
        let files = self.group_files(root);
        let mut srcs = Vec::new();
        for f in &files {
            match self.text_of(f) {
                Some(t) => srcs.push(t),
                None => {
                    let msg = format!("cannot read '{}' (listed in // with:)", f.display());
                    let line = srcs[0].lines().position(|l: &str| l.trim_start().starts_with("// with:")).unwrap_or(0);
                    return Group {
                        errors: vec![Diag::new(Pos { file: 0, line: line as u32 + 1, col: 1 }, msg)],
                        files,
                        srcs,
                        analysis: Analysis::default(),
                    };
                }
            }
        }
        let (r, analysis) = crate::analyze_sources(&srcs, crate::diag::DEFAULT_MAX_ERRORS);
        if !analysis.names.is_empty() {
            self.last_names.insert(root.to_path_buf(), analysis.names.clone());
        }
        Group { files, srcs, errors: r.err().unwrap_or_default(), analysis }
    }

    /// すべての開いている文書の診断（publishDiagnostics）
    fn diagnostics(&mut self) -> Vec<Json> {
        let mut paths: Vec<PathBuf> = self.docs.keys().cloned().collect();
        paths.sort();
        let mut out = Vec::new();
        let mut uris = Vec::new();
        for p in paths {
            let root = self.root_of(&p);
            let g = self.analyze(&root);
            let Some(me) = g.files.iter().position(|f| *f == p) else { continue };
            let mut diags = Vec::new();
            // ほかのファイルのエラーは、そのファイルが開いていれば（そちらに出るので）出さず、開いていなければ1行目に出す
            let shown = g.errors.iter().filter(|d| {
                d.pos.file as usize == me || g.files.get(d.pos.file as usize).is_none_or(|f| !self.docs.contains_key(f))
            });
            for d in shown {
                let (pos, msg) = if d.pos.file as usize == me {
                    (d.pos, d.msg.clone())
                } else {
                    let dir = p.parent().unwrap_or(Path::new(""));
                    let other = g.files.get(d.pos.file as usize).map_or("?".into(), |f| {
                        f.strip_prefix(dir).unwrap_or(f).display().to_string()
                    });
                    (Pos { file: me as u16, line: 1, col: 1 }, format!("{other}:{}:{}: {}", d.pos.line, d.pos.col, d.msg))
                };
                let src = &g.srcs[me];
                let len = name_len_at(src, pos).max(1);
                diags.push(Json::obj([
                    ("range", range(src, pos, len)),
                    ("severity", Json::num(1)),
                    ("source", Json::str("pps")),
                    ("message", Json::str(msg)),
                ]));
            }
            let uri = self.docs[&p].0.clone();
            out.push(publish(&uri, diags));
            uris.push(uri);
        }
        // 閉じた文書の診断を消す
        for u in &self.diag_uris {
            if !uris.contains(u) {
                out.push(publish(u, Vec::new()));
            }
        }
        self.diag_uris = uris;
        out
    }

    /// カーソルの位置の文書と、その組・文書の番号・名前の記録
    fn at_cursor(&mut self, params: &Json) -> Option<(Group, usize, SymRef)> {
        let p = uri_to_path(params.at("textDocument.uri").as_str()?);
        let line = params.at("position.line").as_i64()? as usize;
        let ch = params.at("position.character").as_i64()? as usize;
        let root = self.root_of(&p);
        let g = self.analyze(&root);
        let me = g.files.iter().position(|f| *f == p)?;
        let col = utf16_to_col(g.srcs[me].lines().nth(line).unwrap_or(""), ch);
        let r = g
            .analysis
            .refs
            .iter()
            .find(|r| r.pos.file as usize == me && r.pos.line as usize == line + 1 && r.pos.col <= col && col < r.pos.col + r.len)?
            .clone();
        Some((g, me, r))
    }

    fn completion(&mut self, params: &Json) -> Json {
        let Some(uri) = params.at("textDocument.uri").as_str() else { return Json::Null };
        let p = uri_to_path(uri);
        let line = params.at("position.line").as_i64().unwrap_or(0) as usize;
        let ch = params.at("position.character").as_i64().unwrap_or(0) as usize;
        let root = self.root_of(&p);
        let g = self.analyze(&root);
        let names = if g.analysis.names.is_empty() {
            self.last_names.get(&root).cloned().unwrap_or_default()
        } else {
            g.analysis.names.clone()
        };
        let text = self.text_of(&p).unwrap_or_default();
        let ltext = text.lines().nth(line).unwrap_or("");
        let col = utf16_to_col(ltext, ch) as usize; // カーソルの前の文字数 + 1
        let before: Vec<char> = ltext.chars().take(col.saturating_sub(1)).collect();
        // カーソルの前の識別子（入力中の語）を飛ばして、その前が `.` か
        let mut k = before.len();
        while k > 0 && is_ident_char(before[k - 1]) {
            k -= 1;
        }
        let mut items = Vec::new();
        let item = |label: &str, kind: i64, detail: &str| {
            Json::obj([("label", Json::str(label)), ("kind", Json::num(kind as f64)), ("detail", Json::str(detail))])
        };
        if k > 0 && before[k - 1] == '.' {
            let mut j = k - 1;
            while j > 0 && is_ident_char(before[j - 1]) {
                j -= 1;
            }
            let base: String = before[j..k - 1].iter().collect();
            // enum の名前ならその値、変数なら型（ホバーの説明の `: T`）の構造体のフィールド
            let me = g.files.iter().position(|f| *f == p);
            let ty_name = names.iter().find(|n| n.name == base && n.kind == "enum").map(|n| n.name.clone()).or_else(|| {
                let me = me? as u16;
                let r = g.analysis.refs.iter().find(|r| {
                    r.pos.file == me && r.pos.line as usize == line + 1 && r.pos.col as usize == j + 1
                })?;
                let t = r.info.rsplit(": ").next()?.trim_start_matches("&mut ").trim_start_matches('&');
                Some(t.to_string())
            });
            if let Some(t) = ty_name {
                if let Some(n) = names.iter().find(|n| n.name == t) {
                    for (m, info) in &n.members {
                        items.push(item(m, if n.kind == "enum" { 20 } else { 5 }, info));
                    }
                }
            }
            if base.is_empty() || items.is_empty() {
                items.push(item("len", 10, "length of an array or slice"));
            }
            return Json::Arr(items);
        }
        for (kw, _) in crate::lexer::KEYWORDS {
            items.push(item(kw, 14, "keyword"));
        }
        for t in ["bool", "i8", "u8", "i16", "u16", "i32", "u32", "f32", "str"] {
            items.push(item(t, 25, "built-in type"));
        }
        for b in BUILTINS {
            items.push(item(b, 3, "built-in function"));
        }
        for n in &names {
            let kind = match n.kind {
                "fn" | "extern" => 3,
                "var" => 6,
                "const" => 21,
                "struct" => 22,
                "enum" => 13,
                _ => 1,
            };
            items.push(item(&n.name, kind, &n.info));
        }
        Json::Arr(items)
    }
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn publish(uri: &str, diags: Vec<Json>) -> Json {
    Json::obj([
        ("jsonrpc", Json::str("2.0")),
        ("method", Json::str("textDocument/publishDiagnostics")),
        ("params", Json::obj([("uri", Json::str(uri)), ("diagnostics", Json::Arr(diags))])),
    ])
}

/// 位置にある識別子の長さ（文字数。識別子でなければ 0）
fn name_len_at(src: &str, pos: Pos) -> u32 {
    let Some(l) = src.lines().nth(pos.line.saturating_sub(1) as usize) else { return 0 };
    l.chars().skip(pos.col.saturating_sub(1) as usize).take_while(|c| is_ident_char(*c)).count() as u32
}

/// 1 からの列（文字）→ 0 からの UTF-16 の位置
fn col_to_utf16(line: &str, col: u32) -> usize {
    line.chars().take(col.saturating_sub(1) as usize).map(char::len_utf16).sum::<usize>()
        + (col.saturating_sub(1) as usize).saturating_sub(line.chars().count())
}

/// 0 からの UTF-16 の位置 → 1 からの列（文字）
fn utf16_to_col(line: &str, ch: usize) -> u32 {
    let mut u = 0;
    for (k, c) in line.chars().enumerate() {
        if u >= ch {
            return k as u32 + 1;
        }
        u += c.len_utf16();
    }
    (line.chars().count() + ch.saturating_sub(u)) as u32 + 1
}

fn range(src: &str, pos: Pos, len: u32) -> Json {
    let line = pos.line.saturating_sub(1);
    let l = src.lines().nth(line as usize).unwrap_or("");
    let p = |c: u32| Json::obj([("line", Json::num(line)), ("character", Json::num(col_to_utf16(l, c) as f64))]);
    Json::obj([("start", p(pos.col)), ("end", p(pos.col + len))])
}

/// パスを字句の上で正規化する（`.`・`..` を畳む。ファイルがなくてもよい）
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

pub fn uri_to_path(uri: &str) -> PathBuf {
    let rest = uri.strip_prefix("file://").unwrap_or(uri);
    let mut bytes = Vec::new();
    let b = rest.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                bytes.push(v);
                i += 3;
                continue;
            }
        }
        bytes.push(b[i]);
        i += 1;
    }
    let mut s = String::from_utf8_lossy(&bytes).into_owned();
    // file:///C:/x → C:/x
    let sb = s.as_bytes();
    if sb.len() >= 3 && sb[0] == b'/' && sb[1].is_ascii_alphabetic() && sb[2] == b':' {
        s.remove(0);
    }
    normalize(Path::new(&s))
}

pub fn path_to_uri(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// LSP のメッセージを1つ読む（`Content-Length` のヘッダと本体）。入力の終わりなら None
pub fn read_message(r: &mut impl BufRead) -> std::io::Result<Option<String>> {
    let mut len = None;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            if len.is_some() {
                break;
            }
            continue;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            len = v.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0u8; len.unwrap()];
    r.read_exact(&mut body)?;
    Ok(Some(String::from_utf8_lossy(&body).into_owned()))
}

pub fn write_message(w: &mut impl Write, msg: &Json) -> std::io::Result<()> {
    let body = msg.to_string();
    write!(w, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    w.flush()
}

pub fn serve_stdio() -> ExitCode {
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    let mut server = Server::new();
    loop {
        let msg = match read_message(&mut input) {
            Ok(Some(m)) => m,
            Ok(None) => return ExitCode::from(1),
            Err(e) => {
                eprintln!("pps lsp: {e}");
                return ExitCode::from(1);
            }
        };
        let msg = match Json::parse(&msg) {
            Ok(m) => m,
            Err(e) => {
                let err = Json::obj([
                    ("jsonrpc", Json::str("2.0")),
                    ("id", Json::Null),
                    ("error", Json::obj([("code", Json::num(-32700)), ("message", Json::str(e))])),
                ]);
                let _ = write_message(&mut output, &err);
                continue;
            }
        };
        let (out, step) = server.handle(&msg);
        for m in &out {
            if write_message(&mut output, m).is_err() {
                return ExitCode::from(1);
            }
        }
        if let Step::Exit(c) = step {
            return ExitCode::from(c);
        }
    }
}
