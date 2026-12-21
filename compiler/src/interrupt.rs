//! Ctrl-C を数える（DESIGN.md §10.10。`pps upload` が実行中のスクリプトを止める）
//!
//! 外部のクレートは使わず、Linux・macOS は libc の `signal`、Windows は `kernel32` の `SetConsoleCtrlHandler` を
//! `extern` で直接呼ぶ（§9 の 16 の `kernel32` と同じ方針）。ハンドラは数を 1 つ増やすだけ（シグナルの中で安全な操作）。

use std::sync::atomic::{AtomicU32, Ordering};

/// 受け取った Ctrl-C の数
pub static COUNT: AtomicU32 = AtomicU32::new(0);

/// 今までに受け取った Ctrl-C の数
pub fn count() -> u32 {
    COUNT.load(Ordering::SeqCst)
}

#[cfg(unix)]
mod sys {
    use super::*;

    extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
    }
    const SIGINT: i32 = 2;

    extern "C" fn on_sigint(_: i32) {
        COUNT.fetch_add(1, Ordering::SeqCst);
    }

    pub fn install() {
        // SAFETY: signal(2) に、ハンドラ（アトミックの加算だけ）か SIG_DFL（0）を渡すだけ
        unsafe {
            signal(SIGINT, on_sigint as extern "C" fn(i32) as usize);
        }
    }

    pub fn uninstall() {
        // SAFETY: 同上
        unsafe {
            signal(SIGINT, 0);
        }
    }
}

#[cfg(windows)]
mod sys {
    use super::*;

    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
    }

    unsafe extern "system" fn on_ctrl(kind: u32) -> i32 {
        // CTRL_C_EVENT = 0。処理したら TRUE（既定の終了をしない）
        if kind == 0 {
            COUNT.fetch_add(1, Ordering::SeqCst);
            1
        } else {
            0
        }
    }

    pub fn install() {
        // SAFETY: kernel32 の SetConsoleCtrlHandler に、アトミックの加算だけをするハンドラを渡す
        unsafe {
            SetConsoleCtrlHandler(Some(on_ctrl), 1);
        }
    }

    pub fn uninstall() {
        // SAFETY: 同上（remove）
        unsafe {
            SetConsoleCtrlHandler(Some(on_ctrl), 0);
        }
    }
}

/// wasm など：Ctrl-C は受けない（プレイグラウンドは Worker ごと止める）
#[cfg(not(any(unix, windows)))]
mod sys {
    pub fn install() {}
    pub fn uninstall() {}
}

/// Ctrl-C を数え始める（既定の動作＝プロセスの終了を止める）。`Guard` を落とすと既定の動作に戻す
pub fn watch() -> Guard {
    COUNT.store(0, Ordering::SeqCst);
    sys::install();
    Guard
}

pub struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        sys::uninstall();
    }
}
