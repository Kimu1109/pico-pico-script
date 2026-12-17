//! pps-native — Rust の関数を pico-pico-script のネイティブ関数としてバインドする（`no_std`、DESIGN.md §6.1）
//!
//! ```ignore
//! pps_native::natives! {
//!     pub static NATIVES = [
//!         gpio_write(pin: u8, on: bool)  => hal::gpio_write,
//!         millis() -> u32                => hal::millis,
//!     ];
//! }
//! // C 側：cfg.natives = NATIVES のアドレス、cfg.n_natives = 個数、cfg.natives_sorted = 1
//! ```
//!
//! - 左の名前がスクリプトの `extern fn` の名前、`=>` の右が呼ぶ Rust の関数（パス）です。
//! - `extern "C"` のサンクと、name_hash の昇順に並べた `static` の登録表をコンパイル時に作ります。
//!   name_hash と sig は `const fn` で計算し、`name` は NULL です。名前のハッシュが重なるとコンパイルエラーです。
//! - 引数の型：`bool` `i8` `u8` `i16` `u16` `i32` `u32` `f32` と [`PpsStr`]（str）、
//!   スライスの `&[T]`・`&mut [T]`（T は上の数値型と `bool`。ref と要素数の 2 セル）。
//!   2・4 バイトの要素のスライスはリトルエンディアンのターゲットだけで使え、要素が整列していなければ
//!   （VM の RAM やモジュールを整列していない場所に置いたとき）サンクは `Status::Mem` を返します。
//!   `bool` のスライスは中身が 0 か 1 でなければ `Status::Mem` です。引数の上限 8 はセルで数えます。
//! - 戻り値の型：省略（なし）、上の型（`PpsStr` を除く）、`Result<T, Status>`（`Err` でスクリプトを止める）。
//! - C から表を名前で参照するときは、属性を付けられます（`#[no_mangle] pub static NAME = [...]`）。
//!   個数は `NAME.len()` です。
//!
//! VM の型（`pps_vm`・`pps_native_def`・`pps_status`）は `#[repr(C)]` で写したものを持ちます。
//! リンクには VM（`ppsvm`）の `pps_rom_str`（`PpsStr`）・`pps_mem_ro`・`pps_mem_rw`（スライス）が要ります。

#![no_std]

use core::ffi::c_char;
use core::marker::{PhantomData, PhantomPinned};

/// `pps_vm`（中身は見ない）
#[repr(C)]
pub struct Vm {
    _p: [u8; 0],
    _m: PhantomData<(*mut u8, PhantomPinned)>,
}

/// `pps_status`（vm/include/pps_opcodes.h と同じ値。C の列挙型と同じ大きさになる）
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok = 0,
    Trap,
    Div0,
    Mem,
    Bounds,
    Oom,
    Stack,
    BadMod,
}

/// `pps_native_fn`
pub type NativeFn = unsafe extern "C" fn(vm: *mut Vm, args: *const u32, ret: *mut u32) -> Status;

/// `pps_native_def`
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeDef {
    pub name: *const c_char,
    pub name_hash: u32,
    pub n_args: u8,
    pub n_ret: u8,
    pub sig: u16,
    pub fn_: NativeFn,
}

// name は常に NULL（または 'static な文字列）で、表は読み取り専用
unsafe impl Sync for NativeDef {}

extern "C" {
    fn pps_rom_str(vm: *const Vm, r: u32, len: *mut u16) -> *const u8;
    fn pps_mem_ro(vm: *const Vm, r: u32, len: u32) -> *const u8;
    fn pps_mem_rw(vm: *mut Vm, r: u32, len: u32) -> *mut u8;
}

/// 型コード（spec/bytecode.md §6 の sig）
pub mod tcode {
    pub const VOID: u8 = 0;
    pub const BOOL: u8 = 1;
    pub const I8: u8 = 2;
    pub const U8: u8 = 3;
    pub const I16: u8 = 4;
    pub const U16: u8 = 5;
    pub const I32: u8 = 6;
    pub const U32: u8 = 7;
    pub const F32: u8 = 8;
    pub const STR: u8 = 9;
    /// `&[T]` は `SLICE + T`
    pub const SLICE: u8 = 0x40;
    /// `&mut [T]` は `SLICE_MUT + T`
    pub const SLICE_MUT: u8 = 0x80;
}

/// FNV-1a 32bit
pub const fn fnv1a(s: &[u8]) -> u32 {
    let mut h: u32 = 2166136261;
    let mut i = 0;
    while i < s.len() {
        h ^= s[i] as u32;
        h = h.wrapping_mul(16777619);
        i += 1;
    }
    h
}

/// 型シグネチャ（`codes[0]` は戻り値の型コード）。`pps_sig` と同じ計算
pub const fn sig(codes: &[u8]) -> u16 {
    let h = fnv1a(codes);
    let s = ((h >> 16) ^ (h & 0xFFFF)) as u16;
    if s == 0 {
        1
    } else {
        s
    }
}

/// str の引数。ROM の文字列（NUL 終端つき）を指す
#[derive(Clone, Copy)]
pub struct PpsStr<'a> {
    ptr: *const u8,
    len: u16,
    _l: PhantomData<&'a [u8]>,
}

impl<'a> PpsStr<'a> {
    /// 本体（NUL を含まない）
    pub fn as_bytes(&self) -> &'a [u8] {
        // SAFETY: pps_rom_str が返した、len バイトが読める ROM 上の領域
        unsafe { core::slice::from_raw_parts(self.ptr, self.len as usize) }
    }
    /// NUL 終端つきの先頭（C の関数に渡すとき）
    pub fn as_ptr(&self) -> *const c_char {
        self.ptr.cast()
    }
    /// UTF-8 として読めれば &str
    pub fn to_str(&self) -> Option<&'a str> {
        core::str::from_utf8(self.as_bytes()).ok()
    }
}

/// 引数の型（セル → Rust の値）。`None` ならサンクは `Status::Mem` を返す
pub trait Arg: Sized {
    const CODE: u8;
    /// 使うセルの数（スライスは ref と要素数の 2）
    const CELLS: u8 = 1;
    /// # Safety
    /// `vm` はネイティブ関数に渡された VM で、`a` から `CELLS` 個のセルが読めること
    unsafe fn from_cells(vm: *mut Vm, a: *const u32) -> Option<Self>;
}

/// スライスの要素にできる型（`bool`・整数・`f32`）
///
/// # Safety
/// `SIZE` は型の大きさで、どのバイト列も（`bool` は `check` を通ったものが）正しい値であること
pub unsafe trait Elem: Sized {
    const CODE: u8;
    /// VM の中の要素のバイト数
    const SIZE: u32;
    /// 中身がこの型として正しいか（`bool` は 0 か 1）
    fn check(_bytes: &[u8]) -> bool {
        true
    }
}

macro_rules! elem {
    ($($t:ty => $code:ident),*) => {
        $(unsafe impl Elem for $t {
            const CODE: u8 = tcode::$code;
            const SIZE: u32 = core::mem::size_of::<$t>() as u32;
        })*
    };
}
elem!(u8 => U8, i8 => I8);
// 2・4 バイトの要素は、VM の中のリトルエンディアンをそのまま Rust の値として読むので、リトルエンディアンの
// ターゲットだけで使える。整列していなければ（RAM・モジュールの置き場所が整列していないとき）サンクは Status::Mem
#[cfg(target_endian = "little")]
elem!(i16 => I16, u16 => U16, i32 => I32, u32 => U32, f32 => F32);
unsafe impl Elem for bool {
    const CODE: u8 = tcode::BOOL;
    const SIZE: u32 = 1;
    fn check(bytes: &[u8]) -> bool {
        bytes.iter().all(|&b| b <= 1)
    }
}

/// 要素数 n のスライスのバイト数（あふれたら None）
fn slice_bytes<T: Elem>(n: u32) -> Option<u32> {
    n.checked_mul(T::SIZE)
}

impl<T: Elem> Arg for &[T] {
    const CODE: u8 = tcode::SLICE + T::CODE;
    const CELLS: u8 = 2;
    #[inline(always)]
    unsafe fn from_cells(vm: *mut Vm, a: *const u32) -> Option<Self> {
        let (r, n) = (*a, *a.add(1));
        let p = pps_mem_ro(vm, r, slice_bytes::<T>(n)?);
        if p.is_null() || (p as usize) % core::mem::align_of::<T>() != 0 {
            return None;
        }
        // SAFETY: n * SIZE バイトが読める範囲（VM が検査済み）で、整列している
        let bytes = core::slice::from_raw_parts(p, (n * T::SIZE) as usize);
        if !T::check(bytes) {
            return None;
        }
        Some(core::slice::from_raw_parts(p.cast::<T>(), n as usize))
    }
}

impl<T: Elem> Arg for &mut [T] {
    const CODE: u8 = tcode::SLICE_MUT + T::CODE;
    const CELLS: u8 = 2;
    #[inline(always)]
    unsafe fn from_cells(vm: *mut Vm, a: *const u32) -> Option<Self> {
        let (r, n) = (*a, *a.add(1));
        let p = pps_mem_rw(vm, r, slice_bytes::<T>(n)?);
        if p.is_null() || (p as usize) % core::mem::align_of::<T>() != 0 {
            return None;
        }
        let bytes = core::slice::from_raw_parts(p, (n * T::SIZE) as usize);
        if !T::check(bytes) {
            return None;
        }
        // SAFETY: n * SIZE バイトが書ける RAM の範囲で、整列している。ネイティブ関数の実行中は VM が触らない
        Some(core::slice::from_raw_parts_mut(p.cast::<T>(), n as usize))
    }
}

/// 戻り値の型（Rust の値 → セル）
pub trait Ret {
    const CODE: u8;
    const N_RET: u8;
    /// # Safety
    /// `N_RET` が 1 なら `ret` は書き込めること
    unsafe fn write(self, ret: *mut u32) -> Status;
}

macro_rules! scalar {
    ($t:ty, $code:ident, |$v:ident| $from:expr, |$x:ident| $to:expr) => {
        impl Arg for $t {
            const CODE: u8 = tcode::$code;
            #[inline(always)]
            unsafe fn from_cells(_vm: *mut Vm, a: *const u32) -> Option<Self> {
                let $v = *a;
                Some($from)
            }
        }
        impl Ret for $t {
            const CODE: u8 = tcode::$code;
            const N_RET: u8 = 1;
            #[inline(always)]
            unsafe fn write(self, ret: *mut u32) -> Status {
                let $x = self;
                *ret = $to;
                Status::Ok
            }
        }
    };
}

// 狭い整数型は VM が拡張済みの値を渡す（spec/bytecode.md §1）ので、切り詰めるだけでよい
scalar!(bool, BOOL, |v| v != 0, |x| x as u32);
scalar!(i8, I8, |v| v as i8, |x| x as i32 as u32);
scalar!(u8, U8, |v| v as u8, |x| x as u32);
scalar!(i16, I16, |v| v as i16, |x| x as i32 as u32);
scalar!(u16, U16, |v| v as u16, |x| x as u32);
scalar!(i32, I32, |v| v as i32, |x| x as u32);
scalar!(u32, U32, |v| v, |x| x);
scalar!(f32, F32, |v| f32::from_bits(v), |x| x.to_bits());

impl Arg for PpsStr<'_> {
    const CODE: u8 = tcode::STR;
    #[inline(always)]
    unsafe fn from_cells(vm: *mut Vm, a: *const u32) -> Option<Self> {
        let mut len = 0u16;
        let p = pps_rom_str(vm, *a, &mut len);
        if p.is_null() {
            None
        } else {
            Some(PpsStr { ptr: p, len, _l: PhantomData })
        }
    }
}

impl Ret for () {
    const CODE: u8 = tcode::VOID;
    const N_RET: u8 = 0;
    #[inline(always)]
    unsafe fn write(self, _ret: *mut u32) -> Status {
        Status::Ok
    }
}

impl<T: Ret> Ret for Result<T, Status> {
    const CODE: u8 = T::CODE;
    const N_RET: u8 = T::N_RET;
    #[inline(always)]
    unsafe fn write(self, ret: *mut u32) -> Status {
        match self {
            Ok(v) => v.write(ret),
            Err(s) => s,
        }
    }
}

impl NativeDef {
    /// 登録表の1エントリ（`codes[0]` は戻り値の型コード）
    /// `cells` は引数のセルの数（スライスは 2 と数える）
    pub const fn new(name: &str, codes: &[u8], cells: &[u8], n_ret: u8, f: NativeFn) -> NativeDef {
        let mut n = 0u32;
        let mut i = 0;
        while i < cells.len() {
            n += cells[i] as u32;
            i += 1;
        }
        assert!(n <= 8, "a native function takes at most 8 argument cells (a slice is 2)");
        NativeDef {
            name: core::ptr::null(),
            name_hash: fnv1a(name.as_bytes()),
            n_args: n as u8,
            n_ret,
            sig: sig(codes),
            fn_: f,
        }
    }
}

/// name_hash の昇順に並べる。ハッシュが重なると（const の文脈では）コンパイルエラー
pub const fn sorted<const N: usize>(mut a: [NativeDef; N]) -> [NativeDef; N] {
    assert!(N <= 0xFFFF, "too many native functions");
    let mut i = 1;
    while i < N {
        let d = a[i];
        let mut j = i;
        while j > 0 && a[j - 1].name_hash > d.name_hash {
            a[j] = a[j - 1];
            j -= 1;
        }
        assert!(j == 0 || a[j - 1].name_hash != d.name_hash, "two native functions have the same name hash");
        a[j] = d;
        i += 1;
    }
    a
}

#[doc(hidden)]
#[macro_export]
macro_rules! __ret_ty {
    () => { () };
    ($r:ty) => { $r };
}

/// 登録表とサンクを作る（クレートの説明を参照）
#[macro_export]
macro_rules! natives {
    ($(#[$m:meta])* $vis:vis static $table:ident = [
        $( $name:ident ( $($arg:ident : $t:ty),* $(,)? ) $(-> $r:ty)? => $f:path ),* $(,)?
    ];) => {
        $(#[$m])*
        $vis static $table: [$crate::NativeDef; [$(stringify!($name)),*].len()] = $crate::sorted([
            $({
                #[allow(unused_variables, unused_mut, unused_assignments, unused_unsafe)]
                unsafe extern "C" fn thunk(vm: *mut $crate::Vm, args: *const u32, ret: *mut u32) -> $crate::Status {
                    let mut i = 0usize;
                    $(
                        let $arg: $t = match unsafe { <$t as $crate::Arg>::from_cells(vm, args.add(i)) } {
                            Some(v) => v,
                            None => return $crate::Status::Mem,
                        };
                        i += <$t as $crate::Arg>::CELLS as usize;
                    )*
                    let r: $crate::__ret_ty!($($r)?) = $f($($arg),*);
                    unsafe { $crate::Ret::write(r, ret) }
                }
                $crate::NativeDef::new(
                    stringify!($name),
                    &[<$crate::__ret_ty!($($r)?) as $crate::Ret>::CODE, $(<$t as $crate::Arg>::CODE),*],
                    &[$(<$t as $crate::Arg>::CELLS),*],
                    <$crate::__ret_ty!($($r)?) as $crate::Ret>::N_RET,
                    thunk,
                )
            }),*
        ]);
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_sigs() {
        // tools/src/module.rs・tests/unit/test_api.c と同じ値
        assert_eq!(sig(&[tcode::VOID, tcode::I32]), 0x852d);
        assert_eq!(sig(&[tcode::I32, tcode::I32, tcode::I32]), 0xc283);
        assert_eq!(fnv1a(b"foobar"), 0xBF9CF968);
    }

    fn add(a: i32, b: i32) -> i32 {
        a.wrapping_add(b)
    }
    fn neg(a: i8) -> i8 {
        a.wrapping_neg()
    }
    fn check(c: bool) -> Result<(), Status> {
        if c {
            Ok(())
        } else {
            Err(Status::Trap)
        }
    }

    natives! {
        static T = [
            test_add(a: i32, b: i32) -> i32 => add,
            neg(a: i8) -> i8 => neg,
            assert(c: bool) -> Result<(), Status> => check,
        ];
    }

    #[test]
    fn table() {
        assert_eq!(T.len(), 3);
        assert!(T.windows(2).all(|w| w[0].name_hash < w[1].name_hash));
        let d = T.iter().find(|d| d.name_hash == fnv1a(b"test_add")).unwrap();
        assert_eq!((d.n_args, d.n_ret, d.sig), (2, 1, 0xc283));
        let mut r = 0u32;
        let st = unsafe { (d.fn_)(core::ptr::null_mut(), [40u32, 2].as_ptr(), &mut r) };
        assert_eq!((st, r), (Status::Ok, 42));
        let d = T.iter().find(|d| d.name_hash == fnv1a(b"neg")).unwrap();
        let st = unsafe { (d.fn_)(core::ptr::null_mut(), [0xFFFF_FF80u32].as_ptr(), &mut r) };
        assert_eq!((st, r), (Status::Ok, 0xFFFF_FF80)); // -(-128) は wrapping で -128
        let d = T.iter().find(|d| d.name_hash == fnv1a(b"assert")).unwrap();
        assert_eq!((d.n_args, d.n_ret, d.sig), (1, 0, 0x864c));
        assert_eq!(unsafe { (d.fn_)(core::ptr::null_mut(), [0u32].as_ptr(), &mut r) }, Status::Trap);
        assert_eq!(unsafe { (d.fn_)(core::ptr::null_mut(), [1u32].as_ptr(), &mut r) }, Status::Ok);
    }
}
