//! ppsdis <module.ppb> [--name NAME]... [--ppd FILE] [--pc PC]...（処理は `ppstools::cli::dis::main`）

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ppstools::cli::dis::main("ppsdis", &args)
}
