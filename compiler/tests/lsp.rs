//! 言語サーバー（pps lsp、DESIGN.md §5.1）のテスト：JSON-RPC のメッセージでやりとりする

use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ppsc::json::Json;
use ppsc::lsp::{path_to_uri, read_message, uri_to_path, write_message, Server, Step};

const MAIN: &str = r#"// with: lib.pico
struct Point {
    x: i32,
    y: i32,
}

enum Color { Red, Green = 5 }

const LIMIT: u8 = 200

var origin: Point = Point { x: 1, y: 2 }

export fn main() {
    var p: &Point = &origin
    var c = Color.Green
    var k = get(p.x)
    print_str("😀") ; print_i32(k)
    origin.y = k
}
"#;

const LIB: &str = r#"extern fn print_i32(v: i32)
extern fn print_str(s: str)

fn get(i: i32) -> i32 {
    return i + 1
}
"#;

struct Fixture {
    dir: PathBuf,
    server: Server,
    next_id: i64,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        let dir = std::env::temp_dir().join(format!("pps-lsp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.pico"), MAIN).unwrap();
        std::fs::write(dir.join("lib.pico"), LIB).unwrap();
        let mut f = Fixture { dir, server: Server::new(), next_id: 1 };
        let r = f.request("initialize", Json::obj([("capabilities", Json::obj::<&str>([]))]));
        assert_eq!(r.at("capabilities.textDocumentSync").as_i64(), Some(1));
        assert_eq!(r.at("capabilities.hoverProvider"), &Json::Bool(true));
        f.notify("initialized", Json::obj::<&str>([]));
        f
    }

    fn uri(&self, name: &str) -> String {
        path_to_uri(&self.dir.join(name))
    }

    fn send(&mut self, msg: Json) -> Vec<Json> {
        let (out, step) = self.server.handle(&msg);
        assert!(matches!(step, Step::Continue));
        out
    }

    fn request(&mut self, method: &str, params: Json) -> Json {
        let id = self.next_id;
        self.next_id += 1;
        let out = self.send(Json::obj([
            ("jsonrpc", Json::str("2.0")),
            ("id", Json::num(id as f64)),
            ("method", Json::str(method)),
            ("params", params),
        ]));
        let r = out.iter().find(|m| m.get("id").as_i64() == Some(id)).expect("no response");
        assert!(r.get("error").is_null(), "error: {r}");
        r.get("result").clone()
    }

    fn notify(&mut self, method: &str, params: Json) -> Vec<Json> {
        self.send(Json::obj([("jsonrpc", Json::str("2.0")), ("method", Json::str(method)), ("params", params)]))
    }

    fn open(&mut self, name: &str, text: &str) -> Vec<Json> {
        let td = Json::obj([
            ("uri", Json::str(self.uri(name))),
            ("languageId", Json::str("pico")),
            ("version", Json::num(1)),
            ("text", Json::str(text)),
        ]);
        self.notify("textDocument/didOpen", Json::obj([("textDocument", td)]))
    }

    fn change(&mut self, name: &str, text: &str) -> Vec<Json> {
        let td = Json::obj([("uri", Json::str(self.uri(name))), ("version", Json::num(2))]);
        let ch = Json::Arr(vec![Json::obj([("text", Json::str(text))])]);
        self.notify("textDocument/didChange", Json::obj([("textDocument", td), ("contentChanges", ch)]))
    }

    fn pos_params(&self, name: &str, line: usize, ch: usize) -> Json {
        Json::obj([
            ("textDocument", Json::obj([("uri", Json::str(self.uri(name)))])),
            ("position", Json::obj([("line", Json::num(line as f64)), ("character", Json::num(ch as f64))])),
        ])
    }

    /// `name` の、`needle` を含む行の `needle` の先頭から `off` 文字目（UTF-16）でホバー
    fn hover(&mut self, name: &str, text: &str, needle: &str, off: usize) -> String {
        let (l, c) = find(text, needle);
        let r = self.request("textDocument/hover", self.pos_params(name, l, c + off));
        r.at("contents.value").as_str().unwrap_or("<none>").to_string()
    }

    fn labels(&mut self, name: &str, line: usize, ch: usize) -> Vec<String> {
        let r = self.request("textDocument/completion", self.pos_params(name, line, ch));
        r.as_arr().iter().map(|i| i.get("label").as_str().unwrap().to_string()).collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// `needle` の (行, UTF-16 の列)、どちらも 0 から
fn find(text: &str, needle: &str) -> (usize, usize) {
    for (l, line) in text.lines().enumerate() {
        if let Some(b) = line.find(needle) {
            return (l, line[..b].encode_utf16().count());
        }
    }
    panic!("not found: {needle}");
}

fn diags_for<'a>(msgs: &'a [Json], uri: &str) -> &'a [Json] {
    msgs.iter()
        .find(|m| m.get("method").as_str() == Some("textDocument/publishDiagnostics") && m.at("params.uri").as_str() == Some(uri))
        .map(|m| m.at("params.diagnostics").as_arr())
        .expect("no diagnostics for the uri")
}

fn code(s: &str) -> String {
    format!("```pico\n{s}\n```")
}

#[test]
fn diagnostics_hover_definition() {
    let mut f = Fixture::new("hover");
    let out = f.open("main.pico", MAIN);
    assert_eq!(diags_for(&out, &f.uri("main.pico")), &[] as &[Json], "{out:?}");

    // ローカル変数・関数（ほかのファイル）・フィールド・enum の値・型の名前・定数・グローバル
    assert_eq!(f.hover("main.pico", MAIN, "print_i32(k)", 10), code("var k: i32"));
    assert_eq!(f.hover("main.pico", MAIN, "get(p.x)", 1), code("fn get(i: i32) -> i32"));
    assert_eq!(f.hover("main.pico", MAIN, "p.x)", 2), code("Point.x: i32"));
    assert_eq!(f.hover("main.pico", MAIN, "Color.Green", 7), code("Color.Green = 5"));
    assert_eq!(f.hover("main.pico", MAIN, "var p: &Point", 9), code("struct Point { x: i32, y: i32 }  // 8 bytes"));
    assert_eq!(f.hover("main.pico", MAIN, "enum Color", 6), code("enum Color: u8 { Red = 0, Green = 5 }"));
    assert_eq!(f.hover("main.pico", MAIN, "LIMIT", 0), code("const LIMIT: u8 = 200"));
    assert_eq!(f.hover("main.pico", MAIN, "origin.y", 2), code("var origin: Point"));
    assert_eq!(f.hover("main.pico", MAIN, "Point { x: 1", 8), code("Point.x: i32"));
    assert_eq!(f.hover("main.pico", MAIN, "print_i32(k)", 2), code("extern fn print_i32(v: i32)"));
    assert_eq!(f.hover("main.pico", MAIN, "var c", 4), code("var c: Color"));
    // 名前でないところ
    assert_eq!(f.hover("main.pico", MAIN, "export fn", 1), "<none>");

    // 定義へ移動：ほかのファイルの関数、ローカル変数
    let (l, c) = find(MAIN, "get(p.x)");
    let r = f.request("textDocument/definition", f.pos_params("main.pico", l, c));
    assert_eq!(r.get("uri").as_str(), Some(f.uri("lib.pico").as_str()));
    assert_eq!(r.at("range.start.line").as_i64(), Some(3));
    assert_eq!(r.at("range.start.character").as_i64(), Some(3));
    assert_eq!(r.at("range.end.character").as_i64(), Some(6));
    let (l, c) = find(MAIN, "print_i32(k)");
    let r = f.request("textDocument/definition", f.pos_params("main.pico", l, c + 10));
    assert_eq!(r.get("uri").as_str(), Some(f.uri("main.pico").as_str()));
    assert_eq!((r.at("range.start.line").as_i64(), r.at("range.start.character").as_i64()), (Some(15), Some(8)));

    // 型エラー：診断が1件、その範囲
    let bad = MAIN.replace("var c = Color.Green", "var c: bool = 3");
    let out = f.change("main.pico", &bad);
    let d = diags_for(&out, &f.uri("main.pico"));
    assert_eq!(d.len(), 1, "{out:?}");
    assert_eq!(d[0].at("range.start.line").as_i64(), Some(14));
    assert!(d[0].get("message").as_str().unwrap().contains("mismatched types"), "{}", d[0]);
    // エラーの前までの記録はホバーに使える
    assert_eq!(f.hover("main.pico", &bad, "var p: &Point", 4), code("var p: &Point"));

    // lib.pico を開く：main.pico の // with: にあるので main.pico を起点にコンパイルし、エラーは main.pico に
    let out = f.open("lib.pico", LIB);
    assert_eq!(diags_for(&out, &f.uri("lib.pico")), &[] as &[Json]);
    assert_eq!(diags_for(&out, &f.uri("main.pico")).len(), 1);
    // エラーの後ろの関数（lib.pico の get）も解析される（DESIGN.md §5）
    assert_eq!(f.hover("lib.pico", LIB, "return i", 7), code("var i: i32"));

    // 直すと診断が消える
    let out = f.change("main.pico", MAIN);
    assert_eq!(diags_for(&out, &f.uri("main.pico")), &[] as &[Json]);
    assert_eq!(f.hover("lib.pico", LIB, "return i", 7), code("var i: i32"));

    // 閉じた文書の診断は空にする
    f.change("main.pico", &bad);
    let out = f.notify(
        "textDocument/didClose",
        Json::obj([("textDocument", Json::obj([("uri", Json::str(f.uri("main.pico")))]))]),
    );
    assert_eq!(diags_for(&out, &f.uri("main.pico")), &[] as &[Json]);
}

#[test]
fn utf16_positions() {
    let mut f = Fixture::new("utf16");
    f.open("main.pico", MAIN);
    // "😀" は UTF-16 で 2 単位。その後ろの k の位置が合う
    assert_eq!(f.hover("main.pico", MAIN, "print_i32(k)", 10), code("var k: i32"));
    let (l, c) = find(MAIN, "print_i32(k)");
    assert_eq!(c, 22);
    let r = f.request("textDocument/hover", f.pos_params("main.pico", l, c + 9));
    assert!(r.is_null(), "'(' is not a name: {r}");
}

#[test]
fn missing_with_file() {
    let mut f = Fixture::new("missing");
    let text = "// with: nope.pico\nexport fn main() {\n}\n";
    let out = f.open("x.pico", text);
    let d = diags_for(&out, &f.uri("x.pico"));
    assert_eq!(d.len(), 1);
    assert!(d[0].get("message").as_str().unwrap().contains("nope.pico"));
    assert_eq!(d[0].at("range.start.line").as_i64(), Some(0));
}

#[test]
fn error_in_other_file() {
    let mut f = Fixture::new("other");
    std::fs::write(f.dir.join("lib.pico"), "extern fn print_i32(v: i32)\nextern fn print_str(s: str)\nfn get(i: i32) -> i32 {\n    return true\n}\n").unwrap();
    let out = f.open("main.pico", MAIN);
    let d = diags_for(&out, &f.uri("main.pico"));
    assert_eq!(d.len(), 1);
    let m = d[0].get("message").as_str().unwrap();
    assert!(m.contains("lib.pico:4:") && m.contains("mismatched types"), "{m}");
}

#[test]
fn completion() {
    let mut f = Fixture::new("complete");
    f.open("main.pico", MAIN);
    let (l, _) = find(MAIN, "origin.y = k");
    let all = f.labels("main.pico", l, 4);
    for want in ["get", "print_i32", "Point", "Color", "LIMIT", "origin", "while", "match", "u16", "min", "assert"] {
        assert!(all.iter().any(|x| x == want), "missing {want} in {all:?}");
    }
    // enum の値
    let t = MAIN.replace("origin.y = k", "c = Color.");
    f.change("main.pico", &t);
    let (l, c) = find(&t, "Color.");
    assert_eq!(f.labels("main.pico", l, c + 6), ["Red", "Green"]);
    // 構造体の変数のフィールド（書きかけで構文エラーでも、前の解析の名前と、その行の記録を使う）
    let t = MAIN.replace("origin.y = k", "origin.y = p.");
    f.change("main.pico", &t);
    let (l, c) = find(&t, "p.");
    let got = f.labels("main.pico", l, c + 2);
    // 構文エラーの文を読み飛ばして解析を続けるので、p の型が分かる（DESIGN.md §5）
    assert_eq!(got, ["x", "y"]);
    let t = MAIN.replace("origin.y = k", "origin.y = p.x");
    f.change("main.pico", &t);
    let (l, c) = find(&t, "p.x");
    assert_eq!(f.labels("main.pico", l, c + 2), ["x", "y"]);
    // 構文エラーのときもトップレベルの名前（前の解析）を出す
    let t = MAIN.replace("origin.y = k", "origin.y = (");
    f.change("main.pico", &t);
    let all = f.labels("main.pico", l, 4);
    assert!(all.iter().any(|x| x == "get"), "{all:?}");
}

#[test]
fn shutdown_and_unknown() {
    let mut f = Fixture::new("shutdown");
    let out = f.send(Json::obj([
        ("jsonrpc", Json::str("2.0")),
        ("id", Json::num(99)),
        ("method", Json::str("textDocument/formatting")),
        ("params", Json::obj::<&str>([])),
    ]));
    assert_eq!(out[0].at("error.code").as_i64(), Some(-32601));
    assert!(f.request("shutdown", Json::Null).is_null());
    let (_, step) = f.server.handle(&Json::obj([("jsonrpc", Json::str("2.0")), ("method", Json::str("exit"))]));
    assert!(matches!(step, Step::Exit(0)));
    let mut s = Server::new();
    let (_, step) = s.handle(&Json::obj([("jsonrpc", Json::str("2.0")), ("method", Json::str("exit"))]));
    assert!(matches!(step, Step::Exit(1)), "exit without shutdown");
}

#[test]
fn uris() {
    assert_eq!(uri_to_path("file:///home/a%20b/x.pico"), Path::new("/home/a b/x.pico"));
    assert_eq!(uri_to_path("file:///home/a/./b/../x.pico"), Path::new("/home/a/x.pico"));
    assert_eq!(path_to_uri(Path::new("/home/a b/日.pico")), "file:///home/a%20b/%E6%97%A5.pico");
    assert_eq!(uri_to_path(&path_to_uri(Path::new("/tmp/日 本.pico"))), Path::new("/tmp/日 本.pico"));
}

/// 実際のバイナリを標準入出力でつなぐ
#[test]
fn stdio() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pps"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let msg = |id: Option<i64>, method: &str, params: Json| {
        let mut kv = vec![("jsonrpc", Json::str("2.0")), ("method", Json::str(method)), ("params", params)];
        if let Some(i) = id {
            kv.push(("id", Json::num(i as f64)));
        }
        Json::obj(kv)
    };
    write_message(&mut stdin, &msg(Some(1), "initialize", Json::obj::<&str>([]))).unwrap();
    let r = Json::parse(&read_message(&mut stdout).unwrap().unwrap()).unwrap();
    assert_eq!(r.at("result.serverInfo.name").as_str(), Some("pps"));
    let td = Json::obj([
        ("uri", Json::str("file:///nonexistent/x.pico")),
        ("text", Json::str("export fn main() {\n    var x: i32 = true\n}\n")),
    ]);
    write_message(&mut stdin, &msg(None, "textDocument/didOpen", Json::obj([("textDocument", td)]))).unwrap();
    let d = Json::parse(&read_message(&mut stdout).unwrap().unwrap()).unwrap();
    assert_eq!(d.get("method").as_str(), Some("textDocument/publishDiagnostics"));
    assert_eq!(d.at("params.diagnostics").as_arr()[0].at("range.start.line").as_i64(), Some(1));
    // 壊れた JSON には parse error を返して続ける
    write!(stdin, "Content-Length: 2\r\n\r\n{{x").unwrap();
    let e = Json::parse(&read_message(&mut stdout).unwrap().unwrap()).unwrap();
    assert_eq!(e.at("error.code").as_i64(), Some(-32700));
    write_message(&mut stdin, &msg(Some(2), "shutdown", Json::Null)).unwrap();
    let r = Json::parse(&read_message(&mut stdout).unwrap().unwrap()).unwrap();
    assert_eq!(r.get("id").as_i64(), Some(2));
    write_message(&mut stdin, &msg(None, "exit", Json::Null)).unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn print_and_fstrings() {
    // print・println（DESIGN.md §4.8）：f"..." の { } の中の名前にもホバーでき、補完に println が出る
    let mut f = Fixture::new("print");
    let lib = format!("{LIB}extern fn write_str(s: str)\nfn write_i32(v: i32) {{\n    write_str(\"0\")\n}}\n");
    f.open("lib.pico", &lib);
    let t = MAIN.replace("origin.y = k", "var s: str = \"ab\"\n    println(f\"k={k} s={s[1..]}\")");
    let out = f.open("main.pico", &t);
    assert_eq!(diags_for(&out, &f.uri("main.pico")), &[] as &[Json], "{out:?}");
    assert_eq!(f.hover("main.pico", &t, "{k}", 1), code("var k: i32"));
    assert_eq!(f.hover("main.pico", &t, "{s[1..]}", 1), code("var s: str"));
    let (l, _) = find(&t, "println(f");
    let all = f.labels("main.pico", l, 4);
    for want in ["print", "println", "write_str", "write_i32"] {
        assert!(all.iter().any(|x| x == want), "missing {want} in {all:?}");
    }
    // f"..." の中のエラーは、その式の位置
    let bad = t.replace("{k}", "{nope}");
    let out = f.change("main.pico", &bad);
    let d = diags_for(&out, &f.uri("main.pico"));
    assert_eq!(d.len(), 1, "{out:?}");
    let (l, c) = find(&bad, "nope");
    assert_eq!(d[0].at("range.start.line").as_i64(), Some(l as i64));
    assert_eq!(d[0].at("range.start.character").as_i64(), Some(c as i64));
}

#[test]
fn multiple_errors() {
    // 複数のエラーをファイルごとに返す。エラーになった変数を使う文のエラーは出さない（DESIGN.md §5）
    let mut f = Fixture::new("multi");
    f.open("main.pico", MAIN);
    let bad_lib = LIB.replace("return i + 1", "var u = nope\n    return u + true");
    f.open("lib.pico", &bad_lib);
    let bad = MAIN
        .replace("var c = Color.Green", "var c: bool = 3")
        .replace("var k = get(p.x)", "var k = get(p.x\n    var m: i32 = c\n    k = k + 1");
    let out = f.change("main.pico", &bad);
    let d = diags_for(&out, &f.uri("main.pico"));
    let lines: Vec<i64> = d.iter().map(|x| x.at("range.start.line").as_i64().unwrap()).collect();
    // 構文のエラー（閉じかっこがない）だけ。構文のエラーがあるときは意味のエラーは出さない
    assert_eq!(lines, [16], "{out:?}");
    // 構文を直すと、意味のエラーは c の宣言の 1 つ（c を使う m の宣言のエラーは重ねて出さない）
    let bad = bad.replace("get(p.x\n", "get(p.x)\n");
    let out = f.change("main.pico", &bad);
    let d = diags_for(&out, &f.uri("main.pico"));
    let lines: Vec<i64> = d.iter().map(|x| x.at("range.start.line").as_i64().unwrap()).collect();
    assert_eq!(lines, [14], "{out:?}");
    // lib.pico のエラーは lib.pico に出る（nope の 1 つだけ。u を使う文は出さない）
    let d = diags_for(&out, &f.uri("lib.pico"));
    assert_eq!(d.len(), 1, "{out:?}");
    assert!(d[0].get("message").as_str().unwrap().contains("unknown name 'nope'"), "{}", d[0]);
}
