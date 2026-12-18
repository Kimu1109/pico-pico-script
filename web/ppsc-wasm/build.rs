// wasm のスタックを大きく取る（コンパイラは構文木を再帰でたどる。ppsc はふだん 64 MiB のスレッドで動かす）
fn main() {
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        println!("cargo:rustc-cdylib-link-arg=-zstack-size=16777216");
    }
}
