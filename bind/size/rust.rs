//! サイズ計測用（bind/size/measure.sh）：hal.pico と同じ5関数を pps-native でバインドする
#![no_std]

use pps_native::{natives, Status};

extern "C" {
    fn hal_gpio_write(pin: u8, on: bool);
    fn hal_millis() -> u32;
    fn hal_add(a: i32, b: i32) -> i32;
    fn hal_slen(s: *const u8, len: u32) -> u32;
    fn hal_check(v: i32) -> i32;
}

fn gpio_write(pin: u8, on: bool) {
    unsafe { hal_gpio_write(pin, on) }
}
fn millis() -> u32 {
    unsafe { hal_millis() }
}
fn add(a: i32, b: i32) -> i32 {
    unsafe { hal_add(a, b) }
}
fn slen(s: &[u8]) -> u32 {
    unsafe { hal_slen(s.as_ptr(), s.len() as u32) }
}
fn check(v: i32) -> Result<(), Status> {
    if unsafe { hal_check(v) } == 0 {
        Ok(())
    } else {
        Err(Status::Trap)
    }
}

natives! {
    #[no_mangle]
    pub static HAL_NATIVES = [
        gpio_write(pin: u8, on: bool) => gpio_write,
        millis() -> u32 => millis,
        add(a: i32, b: i32) -> i32 => add,
        slen(s: &[u8]) -> u32 => slen,
        check(v: i32) -> Result<(), Status> => check,
    ];
}
