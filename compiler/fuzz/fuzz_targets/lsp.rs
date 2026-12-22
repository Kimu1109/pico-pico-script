//! 言語サーバーに入力を文書として開かせ、いくつかの位置で要求を送る。パニックしないことと、応答の id が合うことを確かめる
#![no_main]

use libfuzzer_sys::fuzz_target;
use ppsc::json::Json;
use ppsc::lsp::Server;

const URI: &str = "file:///fuzz/main.pico";

fn req(id: i64, method: &str, params: Json) -> Json {
    Json::obj([
        ("jsonrpc", Json::str("2.0")),
        ("id", Json::num(id as f64)),
        ("method", Json::str(method)),
        ("params", params),
    ])
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data).into_owned();
    let mut s = Server::new();
    let open = Json::obj([
        ("jsonrpc", Json::str("2.0")),
        ("method", Json::str("textDocument/didOpen")),
        (
            "params",
            Json::obj([("textDocument", Json::obj([("uri", Json::str(URI)), ("text", Json::str(text.clone()))]))]),
        ),
    ]);
    s.handle(&open);
    // 位置：各行（16 行まで）の、入力から決めた列（行の外も含む）
    let lines: Vec<&str> = text.lines().collect();
    let mut id = 0;
    for (ln, l) in lines.iter().enumerate().take(16) {
        let n = l.encode_utf16().count() as u64;
        let pick = data.get(ln).copied().unwrap_or(0) as u64;
        let ch = if n == 0 { pick % 3 } else { pick % (n + 2) };
        let pos = Json::obj([("line", Json::num(ln as f64)), ("character", Json::num(ch as f64))]);
        let doc = Json::obj([("uri", Json::str(URI))]);
        let at = Json::obj([("textDocument", doc.clone()), ("position", pos.clone())]);
        let refs = Json::obj([
            ("textDocument", doc.clone()),
            ("position", pos.clone()),
            ("context", Json::obj([("includeDeclaration", Json::Bool(pick.is_multiple_of(2)))])),
        ]);
        let rename = Json::obj([("textDocument", doc.clone()), ("position", pos), ("newName", Json::str("renamed_x"))]);
        let method = match pick % 7 {
            0 => ("textDocument/hover", at),
            1 => ("textDocument/definition", at),
            2 => ("textDocument/completion", at),
            3 => ("textDocument/references", refs),
            4 => ("textDocument/rename", rename),
            5 => ("textDocument/signatureHelp", at),
            _ => ("textDocument/documentSymbol", Json::obj([("textDocument", doc)])),
        };
        id += 1;
        let (out, _) = s.handle(&req(id, method.0, method.1));
        let resp: Vec<&Json> = out.iter().filter(|m| !m.get("id").is_null()).collect();
        assert_eq!(resp.len(), 1, "{} must get one response", method.0);
        assert_eq!(resp[0].get("id").as_i64(), Some(id));
    }
});
