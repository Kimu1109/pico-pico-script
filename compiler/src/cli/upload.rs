//! pps upload — モジュールを実機の NSH に送る（DESIGN.md §10.3・§8 P14、通信は `crate::upload`）
//!
//!   pps upload <in.pico>... | <module.ppb> [--port PORT | --exec CMD] [--run [EXPORT]] [--save PATH] [--timeout SECS]
//!
//! - `.pico` は `-g` 付きでコンパイルする（`// with:` も読む）。`.ppb` なら隣の `.ppd` があれば使う。
//! - `--save` がなければ `pps recv - EXPORT` で受けてすぐ実行し、出力を `nsh> ` が出るまで流す。
//!   `--save PATH` なら `pps recv PATH` でファイルに書き、`--run` があれば続けて `pps PATH EXPORT` を実行する。
//! - トラップの pc は手元のデバッグ情報でソースの位置にして表示する（マイコンにデバッグ情報を置かない）。
//! - シリアルポートは普通のファイルとして開き、`stty` で raw・115200 bps にする（Linux・macOS）。
//!   既定のポートは Linux が `/dev/ttyACM0`、macOS が最初の `/dev/cu.usbmodem*`。
//! - Windows（P17）：`\\.\COMn` を開き、`kernel32` で設定する（`crate::serial`）。`--port` がなければ
//!   レジストリの SERIALCOMM で COM ポートを調べ、1 つだけならそれを使う。
//! - `--exec CMD`：シリアルポートの代わりに、`sh -c CMD`（Windows は `cmd /C CMD`）の標準入出力と話す
//!   （NuttX の sim、テストの偽の機器）。
//! - 実行の出力を流している間に Ctrl-C を押すと、機器に Ctrl-C（0x03）を送ってスクリプトを止め、
//!   `trap: STOPPED at pc=N` をソースの位置にして `nsh> ` が出るまで（3 秒まで）待つ。終了コードは 130。2 回目はすぐ終える。
//! - 環境変数 `PPS_UPLOAD_TRACE` があれば、やりとりを標準エラーに出す。

use std::fs::OpenOptions;
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use ppstools::debug::Ppd;

use crate::upload::{session, Options};

const U: &str =
    "upload <in.pico>... | <module.ppb> [--port PORT | --exec CMD] [--run [EXPORT]] [--save PATH] [--timeout SECS]";

fn usage() -> ExitCode {
    eprintln!("usage: pps {U}");
    ExitCode::from(2)
}

fn is_input(s: &str) -> bool {
    s.ends_with(".pico") || s.ends_with(".ppb") || s.ends_with(".ppbs")
}

pub fn main(args: &[String]) -> ExitCode {
    let (mut inputs, mut port, mut exec) = (Vec::new(), None::<String>, None::<String>);
    let mut opts = Options::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let mut value = || {
            i += 1;
            args.get(i).cloned()
        };
        match a {
            "--port" => match value() {
                Some(v) => port = Some(v),
                None => return usage(),
            },
            "--exec" => match value() {
                Some(v) => exec = Some(v),
                None => return usage(),
            },
            "--save" => match value() {
                Some(v) => opts.save = Some(v),
                None => return usage(),
            },
            "--timeout" => match value().and_then(|v| v.parse::<f64>().ok()).filter(|t| *t > 0.0) {
                Some(t) => opts.timeout = Some(Duration::from_secs_f64(t)),
                None => return usage(),
            },
            "--run" => {
                opts.run = true;
                // 続く引数が入力でもオプションでもなければ、呼ぶエクスポートの名前
                if let Some(n) = args.get(i + 1).filter(|n| !n.starts_with('-') && !is_input(n)) {
                    opts.export = Some(n.clone());
                    i += 1;
                }
            }
            s if s.starts_with('-') => return usage(),
            s => inputs.push(s.to_string()),
        }
        i += 1;
    }
    if inputs.is_empty() || (port.is_some() && exec.is_some()) {
        return usage();
    }
    let (module, ppd) = match load(&inputs) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    // 実行の出力を流している間の Ctrl-C は、機器のスクリプトを止める（DESIGN.md §10.10）。終了コードは 130
    let _watch = crate::interrupt::watch();
    opts.interrupt = Some(&crate::interrupt::COUNT);
    let result = match exec {
        Some(cmd) => via_command(&cmd, &module, ppd.as_ref(), &opts),
        None => via_serial(port.as_deref(), &module, ppd.as_ref(), &opts),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) if crate::interrupt::count() > 0 => ExitCode::from(130),
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("pps upload: {e}");
            ExitCode::from(1)
        }
    }
}

/// 送るモジュールとデバッグ情報
fn load(inputs: &[String]) -> Result<(Vec<u8>, Option<Ppd>), String> {
    // .ppbs（署名つきの入れ物、DESIGN.md §10.12）はそのまま送る。署名は機器が確かめる
    if inputs.len() == 1 && (inputs[0].ends_with(".ppb") || inputs[0].ends_with(".ppbs")) {
        let bytes = std::fs::read(&inputs[0]).map_err(|e| format!("{}: {e}", inputs[0]))?;
        let stem = inputs[0].strip_suffix(".ppbs").or_else(|| inputs[0].strip_suffix(".ppb")).unwrap_or(&inputs[0]);
        let ppd_path = format!("{stem}.ppd");
        let ppd = std::fs::read_to_string(&ppd_path).ok().and_then(|t| Ppd::parse(&t).ok());
        return Ok((bytes, ppd));
    }
    if inputs.iter().any(|i| !i.ends_with(".pico")) {
        return Err("pps upload: give .pico files or one .ppb (.ppbs)".into());
    }
    let all = super::pps::expand_with(inputs)?;
    let mut srcs = Vec::new();
    for f in &all {
        srcs.push(std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?);
    }
    let out = crate::compile_sources(&srcs).map_err(|d| d.render(&all))?;
    let ppd = crate::debug_info(&out, &all);
    Ok((out.module.to_bytes(), Some(ppd)))
}

fn via_command(cmd: &str, module: &[u8], ppd: Option<&Ppd>, opts: &Options) -> Result<bool, String> {
    let (shell, flag) = if cfg!(windows) { ("cmd", "/C") } else { ("sh", "-c") };
    let mut command = Command::new(shell);
    command.arg(flag).arg(cmd).stdin(Stdio::piped()).stdout(Stdio::piped());
    // 端末の Ctrl-C は前面のプロセスグループ全体に届く。子（NuttX の sim など）は別のグループにして、止めるのは pps upload の役目にする
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|e| format!("{cmd}: {e}"))?;
    let stdout = child.stdout.take().expect("piped stdout");
    let mut stdin = child.stdin.take().expect("piped stdin");
    let r = session(stdout, &mut stdin, module, ppd, opts, &mut std::io::stdout());
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    r
}

fn default_port() -> Result<String, String> {
    if cfg!(windows) {
        // COM ポートがひとつもないとキーがなく、reg は失敗する（そのときは 0 個）
        let out = Command::new("reg")
            .args(["query", r"HKLM\HARDWARE\DEVICEMAP\SERIALCOMM"])
            .stderr(Stdio::null())
            .output()
            .map_err(|e| format!("reg query: {e}"))?;
        crate::serial::choose_port(&crate::serial::parse_serialcomm(&String::from_utf8_lossy(&out.stdout)))
    } else if cfg!(target_os = "macos") {
        let mut found: Vec<String> = std::fs::read_dir("/dev")
            .map_err(|e| format!("/dev: {e}"))?
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("cu.usbmodem"))
            .map(|n| format!("/dev/{n}"))
            .collect();
        found.sort();
        found.into_iter().next().ok_or_else(|| "no /dev/cu.usbmodem* found; give --port".into())
    } else {
        Ok("/dev/ttyACM0".into())
    }
}

fn via_serial(port: Option<&str>, module: &[u8], ppd: Option<&Ppd>, opts: &Options) -> Result<bool, String> {
    let port = match port {
        Some(p) => p.to_string(),
        None => default_port()?,
    };
    open_serial(&port, module, ppd, opts)
}

#[cfg(windows)]
fn open_serial(port: &str, module: &[u8], ppd: Option<&Ppd>, opts: &Options) -> Result<bool, String> {
    let path = crate::serial::windows_port_path(port);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| format!("{port}: {e} (connect the board, or give --port COMn)"))?;
    crate::serial::configure(&file).map_err(|e| format!("{port}: {e}"))?;
    let reader = crate::serial::RetryZero(file.try_clone().map_err(|e| format!("{port}: {e}"))?);
    let mut writer = file;
    session(reader, &mut writer, module, ppd, opts, &mut std::io::stdout())
}

#[cfg(not(windows))]
fn open_serial(port: &str, module: &[u8], ppd: Option<&Ppd>, opts: &Options) -> Result<bool, String> {
    let port = port.to_string();
    if !std::path::Path::new(&port).exists() {
        return Err(format!("{port}: no such port (connect the board, or give --port)"));
    }
    let file = OpenOptions::new().read(true).write(true).open(&port).map_err(|e| format!("{port}: {e}"))?;
    // raw モード（行の編集・エコー・改行の変換をしない）と速さ。stty は標準入力の端末を設定する（Linux・macOS 共通）
    let st = Command::new("stty")
        .args(["raw", "-echo", "115200"])
        .stdin(file.try_clone().map_err(|e| format!("{port}: {e}"))?)
        .status()
        .map_err(|e| format!("stty: {e}"))?;
    if !st.success() {
        return Err(format!("stty could not configure {port}"));
    }
    let reader = file.try_clone().map_err(|e| format!("{port}: {e}"))?;
    let mut writer = file;
    session(reader, &mut writer, module, ppd, opts, &mut std::io::stdout())
}
