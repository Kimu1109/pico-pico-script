//! ブラウザのプレイグラウンド用のコンパイラ（DESIGN.md §5.2）。`wasm32-unknown-unknown` 向けの cdylib。
//!
//! JavaScript からの使い方：
//! 1. `alloc(n)` で n バイトを取り、入力の JSON（UTF-8）を書く：`{"files":[{"name":"main.pico","src":"..."}, ...]}`
//! 2. `compile(ptr, n)` が出力の JSON のバイト数を返す。`result_ptr()` がその先頭。入力は `dealloc(ptr, n)` で返す
//! 3. 出力：成功なら `{"ok":true,"ppb":"<base64>","ppd":"<.ppd のテキスト>","disasm":"..."}`、
//!    失敗なら `{"ok":false,"errors":[{"file":"main.pico","line":3,"col":5,"message":"..."}, ...],"error":<errors[0]>}`
//!    （エラーは見つけた順に 20 個まで。DESIGN.md §5）
//!
//! wasm ではスレッドを作れないので、今のスレッドでコンパイルする（スタックは build.rs で大きく取る）。

use ppsc::json::Json;

/// 入力の JSON をコンパイルして、出力の JSON を返す
pub fn compile_json(input: &str) -> String {
    let req = match Json::parse(input) {
        Ok(j) => j,
        Err(e) => return error("", 0, 0, &format!("bad request: {e}")),
    };
    let mut names = Vec::new();
    let mut srcs = Vec::new();
    for f in req.get("files").as_arr() {
        names.push(f.get("name").as_str().unwrap_or("?").to_string());
        srcs.push(f.get("src").as_str().unwrap_or("").to_string());
    }
    if srcs.is_empty() {
        return error("", 0, 0, "no input files");
    }
    match ppsc::compile_sources_all_on_this_thread(&srcs, ppsc::diag::DEFAULT_MAX_ERRORS) {
        Ok(out) => {
            let ppb = out.module.to_bytes();
            Json::obj([
                ("ok", Json::Bool(true)),
                ("ppb", Json::str(base64(&ppb))),
                ("ppd", Json::str(ppsc::debug_info(&out, &names).to_text())),
                ("disasm", Json::str(ppsc::disasm(&out))),
                ("size", Json::num(ppb.len() as f64)),
            ])
            .to_string()
        }
        Err(ds) => errors(
            ds.iter()
                .map(|d| {
                    let file = names.get(d.pos.file as usize).map_or("?", |s| s.as_str());
                    error_obj(file, d.pos.line, d.pos.col, &d.msg)
                })
                .collect(),
        ),
    }
}

fn error_obj(file: &str, line: u32, col: u32, msg: &str) -> Json {
    Json::obj([
        ("file", Json::str(file)),
        ("line", Json::num(line)),
        ("col", Json::num(col)),
        ("message", Json::str(msg)),
    ])
}

fn error(file: &str, line: u32, col: u32, msg: &str) -> String {
    errors(vec![error_obj(file, line, col, msg)])
}

/// 失敗の出力。`error` は最初のエラー（`errors[0]`）
fn errors(es: Vec<Json>) -> String {
    Json::obj([("ok", Json::Bool(false)), ("error", es[0].clone()), ("errors", Json::Arr(es))]).to_string()
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                s.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

// ---- wasm の入口 ----

static mut RESULT: Vec<u8> = Vec::new();

#[no_mangle]
pub extern "C" fn alloc(n: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(n.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `p` は `alloc(n)` が返したもので、まだ返していないこと
#[no_mangle]
pub unsafe extern "C" fn dealloc(p: *mut u8, n: usize) {
    drop(Vec::from_raw_parts(p, 0, n.max(1)));
}

/// # Safety
/// `p` から `n` バイトが読めること（`alloc` で取って書いたもの）
#[no_mangle]
pub unsafe extern "C" fn compile(p: *const u8, n: usize) -> usize {
    let input = String::from_utf8_lossy(std::slice::from_raw_parts(p, n)).into_owned();
    let out = compile_json(&input).into_bytes();
    let len = out.len();
    // wasm は単一スレッドなので、静的な置き場所を使ってよい
    *std::ptr::addr_of_mut!(RESULT) = out;
    len
}

#[no_mangle]
pub extern "C" fn result_ptr() -> *const u8 {
    // SAFETY: wasm は単一スレッド。compile の後に読むだけ
    unsafe { (*std::ptr::addr_of!(RESULT)).as_ptr() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(files: &[(&str, &str)]) -> String {
        Json::obj([(
            "files",
            Json::Arr(
                files.iter().map(|(n, s)| Json::obj([("name", Json::str(*n)), ("src", Json::str(*s))])).collect(),
            ),
        )])
        .to_string()
    }

    #[test]
    fn ok_and_error() {
        let board = include_str!("../../vm/board.pico");
        let std = include_str!("../../../std/std.pico");
        let r = Json::parse(&compile_json(&req(&[
            ("main.pico", "export fn main() {\n    var x = 1\n    println(x + 2)\n}\n"),
            ("std.pico", std),
            ("board.pico", board),
        ])))
        .unwrap();
        assert_eq!(r.get("ok"), &Json::Bool(true), "{r}");
        assert!(r.get("ppb").as_str().unwrap().starts_with("UFBCMA"), "magic PPB0");
        assert!(r.get("ppd").as_str().unwrap().contains("file 0 main.pico"));
        assert!(r.get("disasm").as_str().unwrap().contains("write_i32"));

        let r =
            Json::parse(&compile_json(&req(&[("a.pico", "export fn main() {\n    var x: bool = 1\n}\n")]))).unwrap();
        assert_eq!(r.get("ok"), &Json::Bool(false));
        assert_eq!(r.at("error.file").as_str(), Some("a.pico"));
        assert_eq!(r.at("error.line").as_i64(), Some(2));
        assert!(r.at("error.message").as_str().unwrap().contains("mismatched"));

        let r = Json::parse(&compile_json("{")).unwrap();
        assert_eq!(r.get("ok"), &Json::Bool(false));
        let r = Json::parse(&compile_json("{\"files\":[]}")).unwrap();
        assert_eq!(r.at("error.message").as_str(), Some("no input files"));
    }

    #[test]
    fn multiple_errors() {
        // エラーは配列で、見つけた順。エラーになった変数 x を使う文のエラーは重ねて出さない
        let src = "fn f() {\n    var x: bool = 1\n    var y = x + 1\n}\nexport fn main() {\n    var z: i32 = true\n}\n";
        let r = Json::parse(&compile_json(&req(&[("a.pico", src)]))).unwrap();
        assert_eq!(r.get("ok"), &Json::Bool(false));
        let es = r.get("errors").as_arr();
        let lines: Vec<i64> = es.iter().map(|e| e.get("line").as_i64().unwrap()).collect();
        assert_eq!(lines, [2, 6], "{r}");
        assert_eq!(r.get("error"), &es[0]);
    }

    #[test]
    fn b64() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
