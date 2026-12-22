//! `pps upload`：モジュールを実機の NSH に送る（DESIGN.md §10.3・§8 P14）
//!
//! NuttX のアプリの `pps recv`（`vm/port/nuttx/pps_recv.h`）と話す。送る形：
//!
//! ```text
//! PPB <長さ> <CRC32 の 16 進 8 桁>
//! <base64 の行>...
//! end
//! ```
//!
//! 機器との通信は `Read`・`Write` の組なら何でもよい（シリアルポート、子プロセスの標準入出力、テストの偽の機器）。
//! 機器が入力をこだまで返しても（端末のエコー）、目印の行（`pps recv: ...`）とプロンプト `nsh> ` だけを見るので困らない。

use std::io::{Read, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use ppstools::debug::{module_hash, Ppd};

/// NSH のプロンプト
pub const PROMPT: &str = "nsh> ";
/// base64 の 1 行の文字数（pps recv の行のバッファ 160 B に収まる）
const B64_LINE: usize = 76;

/// CRC32（zlib・PNG と同じ。pps_recv.c の pps_crc32 と同じもの）
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// RFC 4648 の base64（= で埋める）
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                s.push(T[(n >> (18 - 6 * k)) as usize & 63] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

/// `pps recv` に送る本体（見出し、base64 の行、`end`）
pub fn encode(module: &[u8]) -> String {
    let mut s = format!("PPB {} {:08x}\n", module.len(), crc32(module));
    let b = base64(module);
    for i in (0..b.len()).step_by(B64_LINE) {
        s.push_str(&b[i..(i + B64_LINE).min(b.len())]);
        s.push('\n');
    }
    s.push_str("end\n");
    s
}

/// 送り方
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// `Some(PATH)` なら `pps recv PATH` でファイルに書く。`None` なら `pps recv -` で受けてすぐ実行する
    pub save: Option<String>,
    /// save のとき、書いた後に `pps PATH` で実行する（save がなければ常に実行する）
    pub run: bool,
    /// 呼ぶエクスポート（既定 main）
    pub export: Option<String>,
    /// プロンプトや目印を待つ時間（既定 5 秒）
    pub timeout: Option<Duration>,
    /// Ctrl-C の数（`crate::interrupt::COUNT`）。実行の出力を流している間に 1 になったら機器に Ctrl-C（0x03）を送って
    /// スクリプトを止め、2 になったらすぐ終える（DESIGN.md §10.10）。`None` なら見ない
    pub interrupt: Option<&'static AtomicU32>,
}

/// 端末の制御列（ESC [ ... 英字。NSH はプロンプトの後ろに行の消去 `ESC [ K` を出す）を取り除く。
/// 途中で切れた制御列は残す
fn strip_escapes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        let rest = &s[i + 1..];
        if !rest.starts_with('[') {
            if rest.is_empty() {
                out.push(c);
            }
            continue;
        }
        match rest[1..].find(|ch: char| ch.is_ascii_alphabetic() || ch == '~') {
            Some(end) => {
                let skip = 1 + end + 1; // '[' と引数と終わりの文字
                for _ in 0..skip {
                    it.next();
                }
            }
            None => {
                out.push_str(&s[i..]);
                break;
            }
        }
    }
    out
}

/// 機器から読んだものを行に分ける。読むのは別のスレッドで、時間切れを扱えるようにする
struct Lines {
    rx: Receiver<Vec<u8>>,
    buf: Vec<u8>,
    eof: bool,
}

enum Got {
    Line(String),
    /// 行の途中がプロンプト `nsh> ` だけ
    Prompt,
    Timeout,
    Eof,
}

impl Lines {
    fn new<R: Read + Send + 'static>(mut r: R) -> Lines {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut b = [0u8; 512];
            loop {
                match r.read(&mut b) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx.send(b[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        Lines { rx, buf: Vec::new(), eof: false }
    }

    /// 次の行かプロンプトを、deadline まで（None なら終わりまで）待つ
    fn next(&mut self, deadline: Option<Instant>) -> Got {
        loop {
            if let Some(i) = self.buf.iter().position(|&b| b == b'\n') {
                let raw: Vec<u8> = self.buf.drain(..=i).collect();
                let s = strip_escapes(&String::from_utf8_lossy(&raw));
                return Got::Line(s.trim_end_matches(['\n', '\r']).trim_start_matches('\r').to_string());
            }
            // 行の途中がプロンプトで終わっていればプロンプト（続けて出たプロンプトは 1 つにまとめる）。
            // 前に改行なしの出力があれば、先にそれを 1 行として返す
            let partial = strip_escapes(&String::from_utf8_lossy(&self.buf));
            if partial.ends_with(PROMPT) {
                let mut before = partial.as_str();
                while let Some(b) = before.strip_suffix(PROMPT) {
                    before = b.trim_end_matches('\r');
                }
                let before = before.to_string();
                self.buf.clear();
                if before.is_empty() {
                    return Got::Prompt;
                }
                self.buf.extend_from_slice(PROMPT.as_bytes());
                return Got::Line(before);
            }
            if self.eof {
                if self.buf.is_empty() {
                    return Got::Eof;
                }
                let s = strip_escapes(&String::from_utf8_lossy(&self.buf)).trim_end_matches('\r').to_string();
                self.buf.clear();
                return Got::Line(s);
            }
            let r = match deadline {
                Some(d) => self.rx.recv_timeout(d.saturating_duration_since(Instant::now())),
                None => self.rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match r {
                Ok(b) => {
                    if std::env::var_os("PPS_UPLOAD_TRACE").is_some() {
                        eprintln!("<< {:?}", String::from_utf8_lossy(&b));
                    }
                    self.buf.extend_from_slice(&b)
                }
                Err(RecvTimeoutError::Timeout) => return Got::Timeout,
                Err(RecvTimeoutError::Disconnected) => self.eof = true,
            }
        }
    }
}

fn send<W: Write>(w: &mut W, s: &str) -> Result<(), String> {
    if std::env::var_os("PPS_UPLOAD_TRACE").is_some() {
        eprintln!(">> {:?}", if s.len() > 60 { &s[..60] } else { s });
    }
    w.write_all(s.as_bytes()).and_then(|_| w.flush()).map_err(|e| format!("write to device: {e}"))
}

/// プロンプトを待つ。usbnsh は Enter を押すまでプロンプトを出さないので、出なければ改行を送り直す
fn wait_prompt<W: Write>(lines: &mut Lines, w: &mut W, timeout: Duration) -> Result<(), String> {
    send(w, "\n")?;
    for _ in 0..3 {
        let deadline = Instant::now() + timeout;
        loop {
            match lines.next(Some(deadline)) {
                Got::Prompt => {
                    // 続けて届いたプロンプト（送った改行の数だけ出る）を読み捨てる
                    while let Got::Prompt | Got::Line(_) = lines.next(Some(Instant::now() + Duration::from_millis(200)))
                    {
                    }
                    return Ok(());
                }
                Got::Line(_) => {}
                Got::Timeout => break,
                Got::Eof => return Err("device closed the connection".into()),
            }
        }
        send(w, "\n")?;
    }
    Err(format!("no `{}` prompt from the device (is NSH running on this port?)", PROMPT.trim_end()))
}

/// 機器の出力の 1 行を表示する。トラップの pc は .ppd でソースの位置にする（spec/debug.md §2、表示は pps_run と同じ形）。
/// トラップ・ロードの失敗なら true
fn show_line(out: &mut dyn Write, line: &str, ppd: Option<&Ppd>) -> bool {
    let pc_after = |s: &str, key: &str| -> Option<u32> {
        let i = s.find(key)? + key.len();
        let digits: String = s[i..].chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse().ok()
    };
    if let Some(rest) = line.strip_prefix("  called from pc=") {
        if let Some(w) = rest.trim().parse::<u32>().ok().and_then(|pc| ppd?.lookup(pc)) {
            let _ = writeln!(out, "  called from {w}");
            return false;
        }
    }
    let _ = writeln!(out, "{line}");
    let failed = line.starts_with("trap: ") || line.starts_with("load failed: ");
    if failed && !line.contains("BADMOD") {
        if let Some(w) = pc_after(line, "pc=").and_then(|pc| ppd?.lookup(pc)) {
            let _ = writeln!(out, "  at {w}");
        }
    }
    failed || line.starts_with("export not found: ")
}

/// 実行の出力をプロンプトが出るまで流す。トラップなどで失敗したら false
fn stream_output<W: Write>(
    lines: &mut Lines,
    w: &mut W,
    out: &mut dyn Write,
    ppd: Option<&Ppd>,
    skip_echo: Option<&str>,
    opts: &Options,
) -> bool {
    let mut ok = true;
    let mut skip = skip_echo;
    let mut sent_stop = false;
    let mut give_up = None::<Instant>;
    loop {
        // Ctrl-C を見るため、Ctrl-C を見る設定のときは短い間隔で待つ
        let got = match opts.interrupt {
            None => lines.next(None),
            Some(count) => {
                let n = count.load(Ordering::SeqCst);
                if n >= 2 || give_up.is_some_and(|t| Instant::now() >= t) {
                    let _ = writeln!(out, "(stopped waiting for the device)");
                    return false;
                }
                if n >= 1 && !sent_stop {
                    // 機器の端末が Ctrl-C をシグナルにして、実行中の pps が止まる（NuttX の TTY_SIGINT）
                    let _ = w.write_all(&[0x03]).and_then(|_| w.flush());
                    sent_stop = true;
                    ok = false;
                    give_up = Some(Instant::now() + Duration::from_secs(3));
                }
                lines.next(Some(Instant::now() + Duration::from_millis(50)))
            }
        };
        match got {
            Got::Line(l) => {
                if let Some(cmd) = skip {
                    if l.trim_end().ends_with(cmd) {
                        skip = None;
                        continue;
                    }
                }
                if show_line(out, &l, ppd) {
                    ok = false;
                }
            }
            Got::Prompt | Got::Eof => return ok,
            Got::Timeout => {}
        }
    }
}

/// 機器と話して、モジュールを送る（と実行する）。実行がトラップしたら Ok(false)
///
/// `reader`・`writer` は機器との通信路、`ppd` は送るモジュールのデバッグ情報（ハッシュが合わなければ使わない）、
/// `out` は機器の出力を流す先。
pub fn session<R: Read + Send + 'static, W: Write>(
    reader: R,
    writer: &mut W,
    module: &[u8],
    ppd: Option<&Ppd>,
    opts: &Options,
    out: &mut dyn Write,
) -> Result<bool, String> {
    let timeout = opts.timeout.unwrap_or(Duration::from_secs(5));
    let ppd = ppd.filter(|d| d.hash == module_hash(module));
    let export = opts.export.as_deref().unwrap_or("main");
    let mut lines = Lines::new(reader);

    wait_prompt(&mut lines, writer, timeout)?;
    let cmd = match &opts.save {
        Some(p) => format!("pps recv {p}"),
        None => format!("pps recv - {export}"),
    };
    send(writer, &format!("{cmd}\n"))?;
    let deadline = Instant::now() + timeout;
    loop {
        match lines.next(Some(deadline)) {
            Got::Line(l) if l.ends_with("pps recv: ready") => break,
            Got::Line(l) if l.starts_with("pps recv: error") => return Err(l),
            Got::Line(l) if l.contains("not found") || l.starts_with("usage: pps") => {
                return Err(format!("the device does not have `pps recv` (update its firmware): {l}"))
            }
            Got::Line(_) => {}
            Got::Prompt => return Err(format!("the device did not start `{cmd}`")),
            Got::Timeout => return Err(format!("no reply to `{cmd}` from the device")),
            Got::Eof => return Err("device closed the connection".into()),
        }
    }

    send(writer, &encode(module))?;
    // 115200 bps でも 1 KB あたり 0.2 秒ほど。余裕を持たせる
    let deadline = Instant::now() + timeout + Duration::from_millis(module.len() as u64);
    loop {
        match lines.next(Some(deadline)) {
            Got::Line(l) if l.starts_with("pps recv: ok") => break,
            Got::Line(l) if l.starts_with("pps recv: error") => return Err(l),
            Got::Line(_) => {} // 送った行のこだま
            Got::Prompt => return Err("the device stopped receiving".into()),
            Got::Timeout => return Err("timed out while sending (no `pps recv: ok`)".into()),
            Got::Eof => return Err("device closed the connection".into()),
        }
    }

    match &opts.save {
        None => Ok(stream_output(&mut lines, writer, out, ppd, None, opts)),
        Some(path) => {
            let _ = writeln!(out, "saved {} bytes to {path}", module.len());
            if !opts.run {
                // 次のプロンプトまで待ってから終える
                let _ = lines.next(Some(Instant::now() + timeout));
                return Ok(true);
            }
            if !matches!(lines.next(Some(Instant::now() + timeout)), Got::Prompt) {
                return Err("no prompt after saving".into());
            }
            let run_cmd = format!("pps {path} {export}");
            send(writer, &format!("{run_cmd}\n"))?;
            Ok(stream_output(&mut lines, writer, out, ppd, Some(&run_cmd), opts))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_and_base64() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        let e = encode(&[0u8; 100]);
        let lines: Vec<&str> = e.lines().collect();
        assert_eq!(lines[0], format!("PPB 100 {:08x}", crc32(&[0u8; 100])));
        assert_eq!(lines[1].len(), 76);
        assert_eq!(*lines.last().unwrap(), "end");
    }

    #[test]
    fn escapes() {
        assert_eq!(strip_escapes("nsh> \u{1b}[K"), "nsh> ");
        assert_eq!(strip_escapes("a\u{1b}[1;31mb\u{1b}[0mc"), "abc");
        assert_eq!(strip_escapes("nsh> \u{1b}["), "nsh> \u{1b}[");
    }
}
