//! 言語サーバー `pps lsp`（DESIGN.md §5.1）：標準入出力の JSON-RPC（LSP）
//!
//! - 文書全体の同期。開いている文書を、行頭の `// with:` の規則でまとめてコンパイルする
//!   （ほかの開いている文書から `// with:` で参照されていれば、その文書を起点にする）
//! - 診断・ホバー・定義へ移動・補完・シグネチャ（引数の説明）・参照・名前の変更・アウトライン（文書のシンボル）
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
                        (
                            "signatureHelpProvider",
                            Json::obj([("triggerCharacters", Json::Arr(vec![Json::str("("), Json::str(",")]))]),
                        ),
                        ("referencesProvider", Json::Bool(true)),
                        ("renameProvider", Json::obj([("prepareProvider", Json::Bool(true))])),
                        ("documentSymbolProvider", Json::Bool(true)),
                        ("documentFormattingProvider", Json::Bool(true)),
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
            "textDocument/signatureHelp" => {
                let r = self.signature_help(params);
                out.push(reply(r));
            }
            "textDocument/references" => {
                let r = self.at_cursor(params).map_or(Json::Arr(Vec::new()), |(g, _, r)| {
                    let decl = params.at("context.includeDeclaration") != &Json::Bool(false);
                    let locs = same_symbol(&g, &r)
                        .filter(|x| decl || x.pos != x.def)
                        .map(|x| {
                            let (pos, len) = name_span(&g, x);
                            self.location(&g, pos, len)
                        })
                        .collect();
                    Json::Arr(locs)
                });
                out.push(reply(r));
            }
            "textDocument/prepareRename" => {
                let r = self.at_cursor(params).map_or(Json::Null, |(g, me, r)| {
                    if renamable(&g, &r) {
                        let (pos, len) = name_span(&g, &r);
                        range(&g.srcs[me], pos, len)
                    } else {
                        Json::Null
                    }
                });
                out.push(reply(r));
            }
            "textDocument/rename" => match self.rename(params) {
                Ok(r) => out.push(reply(r)),
                Err(msg) => out.push(Json::obj([
                    ("jsonrpc", Json::str("2.0")),
                    ("id", id.clone()),
                    ("error", Json::obj([("code", Json::num(-32803)), ("message", Json::str(msg))])),
                ])),
            },
            "textDocument/formatting" => {
                let r = self.formatting(params);
                out.push(reply(r));
            }
            "textDocument/documentSymbol" => {
                let r = self.document_symbols(params);
                out.push(reply(r));
            }
            _ if !id.is_null() => out.push(Json::obj([
                ("jsonrpc", Json::str("2.0")),
                ("id", id.clone()),
                (
                    "error",
                    Json::obj([
                        ("code", Json::num(-32601)),
                        ("message", Json::str(format!("unknown method {method}"))),
                    ]),
                ),
            ])),
            _ => {}
        }
        (out, Step::Continue)
    }

    /// 文書全体を `pps fmt` と同じ形にする編集。整形しても同じ、または字句のエラーなら編集なし
    fn formatting(&self, params: &Json) -> Json {
        let uri = params.at("textDocument.uri").as_str().unwrap_or("");
        let edits = self.docs.get(&uri_to_path(uri)).and_then(|(_, text)| {
            let new = crate::fmt::format(text).ok()?;
            if new == *text {
                return None;
            }
            let lines = text.split('\n').count() - 1;
            let last = text.rsplit('\n').next().unwrap_or("").encode_utf16().count();
            let pos =
                |l: usize, c: usize| Json::obj([("line", Json::num(l as f64)), ("character", Json::num(c as f64))]);
            let range = Json::obj([("start", pos(0, 0)), ("end", pos(lines, last))]);
            Some(Json::obj([("range", range), ("newText", Json::str(new))]))
        });
        Json::Arr(edits.into_iter().collect())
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
                    let other = g
                        .files
                        .get(d.pos.file as usize)
                        .map_or("?".into(), |f| f.strip_prefix(dir).unwrap_or(f).display().to_string());
                    (
                        Pos { file: me as u16, line: 1, col: 1 },
                        format!("{other}:{}:{}: {}", d.pos.line, d.pos.col, d.msg),
                    )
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
            .find(|r| {
                r.pos.file as usize == me
                    && r.pos.line as usize == line + 1
                    && r.pos.col <= col
                    && col < r.pos.col + r.len
            })?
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
            let ty_name =
                names.iter().find(|n| n.name == base && n.kind == "enum").map(|n| n.name.clone()).or_else(|| {
                    let me = me? as u16;
                    let r =
                        g.analysis.refs.iter().find(|r| {
                            r.pos.file == me && r.pos.line as usize == line + 1 && r.pos.col as usize == j + 1
                        })?;
                    let t = r.info.rsplit(": ").next()?.trim_start_matches("&mut ").trim_start_matches('&');
                    Some(t.to_string())
                });
            if let Some(t) = ty_name {
                if let Some(n) = names.iter().find(|n| n.name == t) {
                    for (m, info, _) in &n.members {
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

    fn location(&self, g: &Group, pos: Pos, len: u32) -> Json {
        let f = pos.file as usize;
        Json::obj([("uri", Json::str(self.uri_of(&g.files[f]))), ("range", range(&g.srcs[f], pos, len))])
    }

    /// 名前の変更：同じ宣言を指す名前をすべて書き換える。変更の後もコンパイルできること（前にエラーがなければ）を確かめる
    fn rename(&mut self, params: &Json) -> Result<Json, String> {
        let new = params.get("newName").as_str().unwrap_or("");
        let ok_ident = new.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && new.chars().all(is_ident_char)
            && !crate::lexer::KEYWORDS.iter().any(|(k, _)| *k == new)
            && !BUILTINS.contains(&new);
        if !ok_ident {
            return Err(format!("'{new}' is not a valid name"));
        }
        let Some((g, _, r)) = self.at_cursor(params) else { return Err("no symbol to rename here".into()) };
        if !renamable(&g, &r) {
            return Err("this name cannot be renamed".into());
        }
        let mut occ: Vec<(Pos, u32)> = same_symbol(&g, &r).map(|x| name_span(&g, x)).collect();
        occ.sort_by_key(|b| std::cmp::Reverse(b.0));
        // 書き換えた後のソースで、エラーが増えないことを確かめる
        let mut srcs = g.srcs.clone();
        for &(pos, len) in &occ {
            let f = pos.file as usize;
            let src = &srcs[f];
            let start = char_offset(src, pos);
            let end = start + src[start..].chars().take(len as usize).map(char::len_utf8).sum::<usize>();
            srcs[f].replace_range(start..end, new);
        }
        if g.errors.is_empty() {
            if let (Err(e), _) = crate::analyze_sources(&srcs, 1) {
                return Err(format!("renaming to '{new}' would break the program: {}", e[0].msg));
            }
        }
        // 文書ごとの TextEdit（URI の順）
        let mut by_file: Vec<(usize, Vec<Json>)> = Vec::new();
        occ.reverse();
        for (pos, len) in occ {
            let f = pos.file as usize;
            let edit = Json::obj([("range", range(&g.srcs[f], pos, len)), ("newText", Json::str(new))]);
            match by_file.iter_mut().find(|(k, _)| *k == f) {
                Some((_, v)) => v.push(edit),
                None => by_file.push((f, vec![edit])),
            }
        }
        let changes = by_file.into_iter().map(|(f, v)| (self.uri_of(&g.files[f]), Json::Arr(v)));
        Ok(Json::obj([("changes", Json::obj(changes))]))
    }

    /// 文書のトップレベルの宣言（構造体のフィールドと enum の値は子）
    fn document_symbols(&mut self, params: &Json) -> Json {
        let Some(uri) = params.at("textDocument.uri").as_str() else { return Json::Null };
        let p = uri_to_path(uri);
        let root = self.root_of(&p);
        let g = self.analyze(&root);
        let Some(me) = g.files.iter().position(|f| *f == p) else { return Json::Arr(Vec::new()) };
        let names = if g.analysis.names.is_empty() {
            self.last_names.get(&root).cloned().unwrap_or_default()
        } else {
            g.analysis.names.clone()
        };
        let src = &g.srcs[me];
        let sym = |name: &str, detail: &str, kind: i64, pos: Pos, children: Vec<Json>| {
            let r = range(src, pos, name.chars().count() as u32);
            let mut kv = vec![
                ("name", Json::str(name)),
                ("detail", Json::str(detail)),
                ("kind", Json::num(kind as f64)),
                ("range", r.clone()),
                ("selectionRange", r),
            ];
            if !children.is_empty() {
                kv.push(("children", Json::Arr(children)));
            }
            Json::obj(kv)
        };
        let out = names
            .iter()
            .filter(|n| n.pos.file as usize == me)
            .map(|n| {
                let (kind, child_kind) = match n.kind {
                    "fn" | "extern" => (12, 0),
                    "var" => (13, 0),
                    "const" => (14, 0),
                    "struct" => (23, 8),
                    "enum" => (10, 22),
                    _ => (13, 0),
                };
                let children =
                    n.members.iter().map(|(m, info, pos)| sym(m, info, child_kind, *pos, Vec::new())).collect();
                sym(&n.name, &n.info, kind, n.pos, children)
            })
            .collect();
        Json::Arr(out)
    }

    /// シグネチャ：カーソルを囲む呼び出しの関数と、何番目の引数か
    fn signature_help(&mut self, params: &Json) -> Json {
        let Some(uri) = params.at("textDocument.uri").as_str() else { return Json::Null };
        let p = uri_to_path(uri);
        let line = params.at("position.line").as_i64().unwrap_or(0).max(0) as usize;
        let ch = params.at("position.character").as_i64().unwrap_or(0).max(0) as usize;
        let Some(text) = self.text_of(&p) else { return Json::Null };
        let Some((callee, active)) = enclosing_call(&text, line, ch) else { return Json::Null };
        let root = self.root_of(&p);
        let g = self.analyze(&root);
        let me = g.files.iter().position(|f| *f == p);
        // 呼ぶ名前の記録（ローカルの fn 型の変数も）、なければトップレベルの名前、組み込み関数
        let info = me
            .and_then(|me| {
                g.analysis
                    .refs
                    .iter()
                    .find(|r| r.pos.file as usize == me && r.pos == Pos { file: me as u16, ..callee.1 })
            })
            .map(|r| r.info.clone())
            .or_else(|| {
                let names =
                    if g.analysis.names.is_empty() { self.last_names.get(&root) } else { Some(&g.analysis.names) };
                names?.iter().find(|n| n.name == callee.0).map(|n| n.info.clone())
            })
            .or_else(|| BUILTIN_SIGS.iter().find(|(n, _)| *n == callee.0).map(|(_, s)| s.to_string()));
        let Some(label) = info else { return Json::Null };
        let Some(ps) = param_spans(&label) else { return Json::Null };
        let parameters: Vec<Json> = ps
            .iter()
            .map(|&(a, b)| {
                let u = |k: usize| label[..k].encode_utf16().count() as f64;
                Json::obj([("label", Json::Arr(vec![Json::num(u(a)), Json::num(u(b))]))])
            })
            .collect();
        let variadic = label.contains("...");
        let n = parameters.len();
        let act = if variadic || n == 0 { active.min(n.saturating_sub(1)) } else { active.min(n - 1) };
        Json::obj([
            (
                "signatures",
                Json::Arr(vec![Json::obj([("label", Json::str(label)), ("parameters", Json::Arr(parameters))])]),
            ),
            ("activeSignature", Json::num(0)),
            ("activeParameter", Json::num(act as f64)),
        ])
    }
}

/// 組み込み関数の形（シグネチャの表示用。言語ガイド §8・§10）
const BUILTIN_SIGS: &[(&str, &str)] = &[
    ("min", "min(a, b)"),
    ("max", "max(a, b)"),
    ("abs", "abs(x)"),
    ("assert", "assert(cond: bool)"),
    ("trap", "trap(code: u8)"),
    ("print", "print(value, ...)"),
    ("println", "println(value, ...)"),
    ("format", "format(buf: &mut [u8], value, ...) -> str"),
    ("f32_bits", "f32_bits(x: f32) -> u32"),
    ("f32_from_bits", "f32_from_bits(b: u32) -> f32"),
];

/// `r` と同じ宣言を指す名前の記録（宣言そのものを含む）
fn same_symbol<'a>(g: &'a Group, r: &'a SymRef) -> impl Iterator<Item = &'a SymRef> + 'a {
    g.analysis.refs.iter().filter(move |x| x.def == r.def)
}

/// 名前を変えられるか：宣言が組のファイルにあり、記録のすべての位置にその名前が書いてある
fn renamable(g: &Group, r: &SymRef) -> bool {
    let Some(src) = g.srcs.get(r.def.file as usize) else { return false };
    let len = name_len_at(src, r.def);
    let name = name_at(src, r.def, len);
    len > 0
        && same_symbol(g, r).all(|x| {
            let (pos, l) = name_span(g, x);
            l == len && name_at(&g.srcs[pos.file as usize], pos, l) == name
        })
}

/// 記録の位置と長さから、名前だけの範囲（フィールドと enum の値の記録は前の `.` を含む）
fn name_span(g: &Group, x: &SymRef) -> (Pos, u32) {
    let src = g.srcs.get(x.pos.file as usize).map_or("", |s| s.as_str());
    if x.len > 1 && name_at(src, x.pos, 1) == "." {
        (Pos { col: x.pos.col + 1, ..x.pos }, x.len - 1)
    } else {
        (x.pos, x.len)
    }
}

fn name_at(src: &str, pos: Pos, len: u32) -> String {
    let l = src.lines().nth(pos.line.saturating_sub(1) as usize).unwrap_or("");
    l.chars().skip(pos.col.saturating_sub(1) as usize).take(len as usize).collect()
}

/// 位置（1 からの行・列）のバイトの位置
fn char_offset(src: &str, pos: Pos) -> usize {
    let mut off = 0;
    for (k, l) in src.split_inclusive('\n').enumerate() {
        if k + 1 == pos.line as usize {
            return off + l.chars().take(pos.col.saturating_sub(1) as usize).map(char::len_utf8).sum::<usize>();
        }
        off += l.len();
    }
    src.len()
}

/// カーソル（0 からの行と UTF-16 の位置）を囲む呼び出し：(呼ぶ名前とその位置, 何番目の引数か)。
/// 前へ戻りながら括弧の深さと `,` を数える（文字列とコメントは読み飛ばす）。`{`・`}`・`;` で止める
fn enclosing_call(text: &str, line: usize, ch: usize) -> Option<((String, Pos), usize)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let first = line.saturating_sub(40);
    // 対象の行々の文字（位置つき）から、コメントと文字列を空白にしたもの
    let mut cs: Vec<(char, Pos)> = Vec::new();
    for (ln, l) in lines.iter().enumerate().take(line + 1).skip(first) {
        let l = l.strip_suffix('\r').unwrap_or(l);
        let end = if ln == line { utf16_to_col(l, ch) as usize - 1 } else { usize::MAX };
        let mut in_str = false;
        let mut prev = ' ';
        let chars: Vec<char> = l.chars().collect();
        for (k, &c) in chars.iter().enumerate().take(end) {
            let pos = Pos { file: 0, line: ln as u32 + 1, col: k as u32 + 1 };
            if !in_str && c == '/' && chars.get(k + 1) == Some(&'/') {
                break;
            }
            if c == '"' && !(in_str && prev == '\\') {
                in_str = !in_str;
                cs.push((' ', pos));
            } else {
                cs.push((if in_str { ' ' } else { c }, pos));
            }
            prev = if prev == '\\' && in_str { ' ' } else { c };
        }
        cs.push(('\n', Pos { file: 0, line: ln as u32 + 1, col: chars.len() as u32 + 1 }));
    }
    if line < lines.len() {
        cs.pop();
    }
    let mut depth = 0usize;
    let mut commas = 0;
    let mut k = cs.len();
    while k > 0 {
        k -= 1;
        match cs[k].0 {
            ')' | ']' => depth += 1,
            '[' if depth > 0 => depth -= 1,
            '(' if depth > 0 => depth -= 1,
            '(' => {
                let mut j = k;
                while j > 0 && cs[j - 1].0.is_whitespace() {
                    j -= 1;
                }
                let end = j;
                while j > 0 && is_ident_char(cs[j - 1].0) {
                    j -= 1;
                }
                if j == end || cs[j].0.is_ascii_digit() {
                    return None;
                }
                let name: String = cs[j..end].iter().map(|(c, _)| c).collect();
                if crate::lexer::KEYWORDS.iter().any(|(kw, _)| *kw == name) {
                    return None;
                }
                return Some(((name, cs[j].1), commas));
            }
            '[' => return None,
            ',' if depth == 0 => commas += 1,
            '{' | '}' | ';' => return None,
            _ => {}
        }
    }
    None
}

/// シグネチャの文字列（`fn f(a: i32, b: fn(u8) -> u8) -> i32` など）の、最初の括弧の中の各引数の範囲（バイト）
fn param_spans(label: &str) -> Option<Vec<(usize, usize)>> {
    let open = label.find('(')?;
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start = open + 1;
    for (i, c) in label[open + 1..].char_indices() {
        let i = i + open + 1;
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' if depth > 0 => depth -= 1,
            ')' => {
                if label[start..i].trim().is_empty() {
                    return Some(out);
                }
                out.push(trim_span(label, start, i));
                return Some(out);
            }
            ',' if depth == 0 => {
                out.push(trim_span(label, start, i));
                start = i + 1;
            }
            _ => {}
        }
    }
    None
}

fn trim_span(s: &str, a: usize, b: usize) -> (usize, usize) {
    let t = &s[a..b];
    let lead = t.len() - t.trim_start().len();
    (a + lead, a + t.trim_end().len())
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
