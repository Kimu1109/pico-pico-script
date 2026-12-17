//! ppsbind — extern fn 宣言から C のグルーコードを生成する（処理は `ppsc::cli::bind::main`）

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ppsc::cli::bind::main("ppsbind", &args)
}
