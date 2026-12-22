//! pps upload のシリアルポートの準備のうち、Windows の分（DESIGN.md §5.1「実機への転送」・§10.7、P17）
//!
//! ポートの名前・`reg query` の読み取り・DCB の設定値・0 バイトの読み出しの扱いは、どの OS でも単体テストできるように
//! ここに分けている。`kernel32` を呼ぶ [`configure`] だけが Windows 専用。

use std::io::{self, Read};

/// `COM3` を開ける名前 `\\.\COM3` にする（COM10 以上はこの形でないと開けない）。すでにその形ならそのまま
pub fn windows_port_path(port: &str) -> String {
    if port.starts_with(r"\\.\") {
        port.to_string()
    } else {
        format!(r"\\.\{port}")
    }
}

/// `reg query HKLM\HARDWARE\DEVICEMAP\SERIALCOMM` の出力から COM ポートの名前を取り出し、番号の順に並べる
///
/// 出力の行は `    \Device\USBSER000    REG_SZ    COM3` の形。
pub fn parse_serialcomm(text: &str) -> Vec<String> {
    let mut ports: Vec<String> = text
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let (_name, ty, value) = (it.next()?, it.next()?, it.next()?);
            (ty == "REG_SZ" && it.next().is_none()).then(|| value.to_string())
        })
        .collect();
    ports.sort_by_key(|p| (com_number(p), p.clone()));
    ports.dedup();
    ports
}

fn com_number(p: &str) -> u32 {
    p.strip_prefix("COM").and_then(|n| n.parse().ok()).unwrap_or(u32::MAX)
}

/// `--port` がないときのポート：1 つだけならそれ、0 個か 2 個以上ならエラー
pub fn choose_port(ports: &[String]) -> Result<String, String> {
    match ports {
        [] => Err("no COM port found (connect the board, or give --port COMn)".into()),
        [one] => Ok(one.clone()),
        many => Err(format!("several COM ports found ({}); give --port COMn", many.join(", "))),
    }
}

/// DCB のビットフィールド：バイナリ、パリティの検査なし、フロー制御なし（CTS・DSR・XON/XOFF）、
/// DTR・RTS を立てる（NuttX の USB の CDC/ACM は DTR が立つまで送ってこないことがある）、エラーで止めない。
/// `fTXContinueOnXoff`（bit 7）と予約のビットはそのまま
pub fn dcb_flags(old: u32) -> u32 {
    const KEEP: u32 = 1 << 7 | !0x7FFF;
    const BINARY: u32 = 1; // fBinary
    const DTR_ENABLE: u32 = 1 << 4; // fDtrControl = DTR_CONTROL_ENABLE（bit 4〜5）
    const RTS_ENABLE: u32 = 1 << 12; // fRtsControl = RTS_CONTROL_ENABLE（bit 12〜13）
    (old & KEEP) | BINARY | DTR_ENABLE | RTS_ENABLE
}

/// 読み出しのタイムアウトで返る 0 バイトを「まだ来ていない」として読み直す（Windows のポート用）。
/// 接続が切れたときは `read` がエラーを返すので、そこで終わる
pub struct RetryZero<R>(pub R);

impl<R: Read> Read for RetryZero<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            match self.0.read(buf) {
                Ok(0) => continue,
                r => return r,
            }
        }
    }
}

/// ポートを 115200 bps・8N1・フロー制御なしにし、読み出しは 100 ms で戻る、書き込みは 5 秒までにする
#[cfg(windows)]
pub fn configure(file: &std::fs::File) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    #[derive(Default)]
    struct Dcb {
        dcb_length: u32,
        baud_rate: u32,
        flags: u32,
        w_reserved: u16,
        xon_lim: u16,
        xoff_lim: u16,
        byte_size: u8,
        parity: u8,
        stop_bits: u8,
        xon_char: i8,
        xoff_char: i8,
        error_char: i8,
        eof_char: i8,
        evt_char: i8,
        w_reserved1: u16,
    }
    #[repr(C)]
    struct CommTimeouts {
        read_interval: u32,
        read_total_multiplier: u32,
        read_total_constant: u32,
        write_total_multiplier: u32,
        write_total_constant: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCommState(h: *mut c_void, dcb: *mut Dcb) -> i32;
        fn SetCommState(h: *mut c_void, dcb: *const Dcb) -> i32;
        fn SetCommTimeouts(h: *mut c_void, t: *const CommTimeouts) -> i32;
    }
    const _: () = assert!(std::mem::size_of::<Dcb>() == 28);

    let h: *mut c_void = file.as_raw_handle();
    let last = |what: &str| format!("{what}: {}", io::Error::last_os_error());
    let mut dcb = Dcb { dcb_length: std::mem::size_of::<Dcb>() as u32, ..Default::default() };
    // SAFETY: h は開いているポートのハンドル（file が持っている間は有効）、dcb は DCB と同じ並びの構造体で、
    // dcb_length に大きさを入れてある
    if unsafe { GetCommState(h, &mut dcb) } == 0 {
        return Err(last("GetCommState (is this a serial port?)"));
    }
    dcb.baud_rate = 115_200;
    dcb.flags = dcb_flags(dcb.flags);
    dcb.byte_size = 8;
    dcb.parity = 0; // NOPARITY
    dcb.stop_bits = 0; // ONESTOPBIT
                       // SAFETY: 同上
    if unsafe { SetCommState(h, &dcb) } == 0 {
        return Err(last("SetCommState"));
    }
    // 読み出し：来ているものがあればすぐ返し、なければ 100 ms 待って 0 バイトで返る（MAXDWORD・MAXDWORD・定数の組み合わせ）
    let t = CommTimeouts {
        read_interval: u32::MAX,
        read_total_multiplier: u32::MAX,
        read_total_constant: 100,
        write_total_multiplier: 0,
        write_total_constant: 5000,
    };
    // SAFETY: h は上と同じ。t は COMMTIMEOUTS と同じ並び
    if unsafe { SetCommTimeouts(h, &t) } == 0 {
        return Err(last("SetCommTimeouts"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_path() {
        assert_eq!(windows_port_path("COM3"), r"\\.\COM3");
        assert_eq!(windows_port_path("COM12"), r"\\.\COM12");
        assert_eq!(windows_port_path(r"\\.\COM3"), r"\\.\COM3");
    }

    #[test]
    fn serialcomm() {
        let out = "\r\nHKEY_LOCAL_MACHINE\\HARDWARE\\DEVICEMAP\\SERIALCOMM\r\n    \\Device\\USBSER001    REG_SZ    COM10\r\n    \\Device\\Serial0    REG_SZ    COM1\r\n    \\Device\\USBSER000    REG_SZ    COM9\r\n\r\n";
        assert_eq!(parse_serialcomm(out), ["COM1", "COM9", "COM10"]);
        assert!(parse_serialcomm("").is_empty());
        assert!(
            parse_serialcomm("ERROR: The system was unable to find the specified registry key or value.").is_empty()
        );
    }

    #[test]
    fn choose() {
        assert!(choose_port(&[]).is_err());
        assert_eq!(choose_port(&["COM4".into()]).unwrap(), "COM4");
        let e = choose_port(&["COM3".into(), "COM4".into()]).unwrap_err();
        assert!(e.contains("COM3, COM4"), "{e}");
    }

    #[test]
    fn flags() {
        // 0：fBinary・DTR・RTS だけ
        assert_eq!(dcb_flags(0), 0x1011);
        // 古い設定のフロー制御・パリティ・DTR のハンドシェイクなどは消し、fTXContinueOnXoff と予約のビットは残す
        assert_eq!(dcb_flags(0x7FFF), 0x1091);
        assert_eq!(dcb_flags(0xFFFF_8000), 0xFFFF_9011);
    }

    #[test]
    fn retry_zero() {
        struct Chunks(Vec<io::Result<Vec<u8>>>);
        impl Read for Chunks {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                match self.0.remove(0) {
                    Ok(b) => {
                        buf[..b.len()].copy_from_slice(&b);
                        Ok(b.len())
                    }
                    Err(e) => Err(e),
                }
            }
        }
        let mut r = RetryZero(Chunks(vec![
            Ok(vec![]),
            Ok(vec![]),
            Ok(b"ab".to_vec()),
            Ok(vec![]),
            Err(io::ErrorKind::BrokenPipe.into()),
        ]));
        let mut b = [0u8; 8];
        assert_eq!(r.read(&mut b).unwrap(), 2);
        assert_eq!(&b[..2], b"ab");
        assert!(r.read(&mut b).is_err());
    }
}
