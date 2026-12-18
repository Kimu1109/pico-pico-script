//! tests/bind/rs.pico の関数を pps-native でバインドする（動作は rs.pico の説明のとおり）。
//! staticlib として pps_run（PPS_RUN_BIND）にリンクする。

use core::sync::atomic::{AtomicI32, Ordering};

use pps_native::{natives, NativeDef, PpsStr, Status};

static STORED: AtomicI32 = AtomicI32::new(0);

fn not(b: bool) -> bool {
    !b
}
fn i8_inv(x: i8) -> i8 {
    !x
}
fn u8_inc(x: u8) -> u8 {
    x.wrapping_add(1)
}
fn i16_inv(x: i16) -> i16 {
    !x
}
fn u16_inc(x: u16) -> u16 {
    x.wrapping_add(1)
}
fn sub(a: i32, b: i32) -> i32 {
    a.wrapping_sub(b)
}
fn inv(x: u32) -> u32 {
    !x
}
fn mul(a: f32, b: f32) -> f32 {
    a * b
}
fn len(s: &[u8]) -> u32 {
    s.len() as u32 + 100 * s.iter().filter(|&&c| c == b'a').count() as u32
}
#[allow(clippy::too_many_arguments)]
fn mix(a: i8, b: u8, c: i16, e: i32, f: u32, g: bool, s: PpsStr) -> i32 {
    a as i32 + b as i32 + c as i32 + e + (f >> 16) as i32 + if g { 7 } else { 0 } + s.as_bytes().len() as i32
}
fn store(v: i32) {
    STORED.store(v, Ordering::Relaxed);
}
fn load() -> i32 {
    STORED.load(Ordering::Relaxed)
}
fn check(v: i32) -> Result<(), Status> {
    if v < 0 {
        Err(Status::Bounds)
    } else {
        Ok(())
    }
}

fn sum(a: &[u8]) -> u32 {
    a.iter().map(|&x| x as u32).sum()
}
fn sum16(a: &[i16]) -> i32 {
    a.iter().map(|&x| x as i32).sum()
}
fn fill(a: &mut [i32], v: i32) {
    for (i, x) in a.iter_mut().enumerate() {
        *x = v + i as i32;
    }
}
fn count(a: &[bool]) -> u32 {
    a.iter().filter(|&&b| b).count() as u32
}

natives! {
    #[no_mangle]
    #[allow(non_upper_case_globals)]
    pub static pps_test_rust_natives = [
        rs_not(b: bool) -> bool => not,
        rs_i8(x: i8) -> i8 => i8_inv,
        rs_u8(x: u8) -> u8 => u8_inc,
        rs_i16(x: i16) -> i16 => i16_inv,
        rs_u16(x: u16) -> u16 => u16_inc,
        rs_sub(a: i32, b: i32) -> i32 => sub,
        rs_inv(x: u32) -> u32 => inv,
        rs_mul(a: f32, b: f32) -> f32 => mul,
        rs_len(s: &[u8]) -> u32 => len,
        rs_mix(a: i8, b: u8, c: i16, e: i32, f: u32, g: bool, s: PpsStr) -> i32 => mix,
        rs_store(v: i32) => store,
        rs_load() -> i32 => load,
        rs_check(v: i32) -> Result<(), Status> => check,
        rs_sum(a: &[u8]) -> u32 => sum,
        rs_sum16(a: &[i16]) -> i32 => sum16,
        rs_fill(a: &mut [i32], v: i32) => fill,
        rs_count(a: &[bool]) -> u32 => count,
    ];
}

#[no_mangle]
#[allow(non_upper_case_globals)]
pub static pps_test_rust_natives_count: u16 = pps_test_rust_natives.len() as u16;

// sig は言語をまたいで同じ
const _: () = assert!(pps_native::sig(&[6, 6, 6]) == 0xc283);
const _: [NativeDef; 17] = pps_test_rust_natives;
