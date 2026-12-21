//! pps keygen / pps sign — 署名つきの入れ物 .ppbs を作る（DESIGN.md §10.12、入れ物の形は `vm/port/sign/pps_signed.h`）
//!
//!   pps keygen <NAME>                       NAME.sec（秘密鍵）と NAME.pub（公開鍵）を作る（16 進 64 文字 + 改行）
//!   pps sign <module.ppb> --key NAME.sec [-o out.ppbs]    署名して .ppbs にする（既定は .ppb → .ppbs）
//!
//! 秘密鍵は seed（32 バイト）で、Unix では権限 0600 で書く。リポジトリに入れない（`.gitignore` の `*.sec`）。

use std::fs;
use std::io::Write;
use std::process::ExitCode;

use crate::ed25519;

const MAGIC: &[u8; 4] = b"PPSG";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex32(s: &str) -> Option<[u8; 32]> {
    let s = s.trim();
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

#[cfg(unix)]
fn random32() -> std::io::Result<[u8; 32]> {
    use std::io::Read;
    let mut b = [0u8; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b)
}

#[cfg(windows)]
fn random32() -> std::io::Result<[u8; 32]> {
    #[link(name = "advapi32")]
    extern "system" {
        // RtlGenRandom
        fn SystemFunction036(buf: *mut u8, len: u32) -> u8;
    }
    let mut b = [0u8; 32];
    // SAFETY: b は 32 バイトの書ける領域で、len と同じ
    let ok = unsafe { SystemFunction036(b.as_mut_ptr(), 32) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(b)
}

#[cfg(not(any(unix, windows)))]
fn random32() -> std::io::Result<[u8; 32]> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "no random source on this platform"))
}

fn write_secret(path: &str, text: &str) -> std::io::Result<()> {
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true); // 既にある鍵を上書きしない
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?.write_all(text.as_bytes())
}

pub fn keygen(args: &[String]) -> ExitCode {
    let [name] = args else {
        eprintln!("usage: pps keygen <NAME>   (writes NAME.sec and NAME.pub)");
        return ExitCode::from(2);
    };
    let seed = match random32() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("pps keygen: no random numbers: {e}");
            return ExitCode::from(1);
        }
    };
    let pubkey = ed25519::public_key(&seed);
    let (sec, publ) = (format!("{name}.sec"), format!("{name}.pub"));
    if let Err(e) = write_secret(&sec, &format!("{}\n", hex(&seed))) {
        eprintln!("pps keygen: {sec}: {e}");
        return ExitCode::from(1);
    }
    if let Err(e) = fs::write(&publ, format!("{}\n", hex(&pubkey))) {
        eprintln!("pps keygen: {publ}: {e}");
        return ExitCode::from(1);
    }
    println!("wrote {sec} (keep it secret) and {publ}");
    println!("public key: {}", hex(&pubkey));
    ExitCode::SUCCESS
}

/// .ppb の本体を入れ物に包んで署名する
pub fn sign_container(seed: &[u8; 32], body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 76);
    v.extend_from_slice(MAGIC);
    v.extend_from_slice(&[1, 0, 0, 0]);
    v.extend_from_slice(&(body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    let sig = ed25519::sign(seed, &v);
    v.extend_from_slice(&sig);
    v
}

pub fn sign(args: &[String]) -> ExitCode {
    let mut input = None;
    let mut key = None;
    let mut out = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--key" => key = it.next(),
            "-o" => out = it.next(),
            s if !s.starts_with('-') && input.is_none() => input = Some(a),
            _ => {
                input = None;
                break;
            }
        }
    }
    let (Some(input), Some(key)) = (input, key) else {
        eprintln!("usage: pps sign <module.ppb> --key NAME.sec [-o out.ppbs]");
        return ExitCode::from(2);
    };
    let out = out.cloned().unwrap_or_else(|| match input.strip_suffix(".ppb") {
        Some(stem) => format!("{stem}.ppbs"),
        None => format!("{input}s"),
    });
    let Some(seed) = fs::read_to_string(key).ok().and_then(|t| unhex32(&t)) else {
        eprintln!("pps sign: {key}: cannot read a secret key (64 hex digits)");
        return ExitCode::from(1);
    };
    let body = match fs::read(input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("pps sign: {input}: {e}");
            return ExitCode::from(1);
        }
    };
    if !body.starts_with(b"PPB0") {
        eprintln!("pps sign: {input}: not a .ppb module");
        return ExitCode::from(1);
    }
    if body.len() > u32::MAX as usize - 76 {
        eprintln!("pps sign: {input}: too large");
        return ExitCode::from(1);
    }
    if let Err(e) = fs::write(&out, sign_container(&seed, &body)) {
        eprintln!("pps sign: {out}: {e}");
        return ExitCode::from(1);
    }
    println!("wrote {out}");
    ExitCode::SUCCESS
}
