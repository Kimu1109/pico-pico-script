//! pps — pico-pico-script の道具をまとめたコマンド（DESIGN.md §5.1）（処理は `ppsc::cli::pps::main`）

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ppsc::cli::pps::main("pps", &args)
}
