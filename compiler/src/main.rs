//! ppsc — pico-pico-script コンパイラ（処理は `ppsc::cli::build::main`）

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ppsc::cli::build::main("ppsc", &args)
}
