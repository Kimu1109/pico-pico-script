//! std.pico の後に、入力を NUL で区切った複数のファイル（4 つまで）を続けてコンパイルする（`// with:` と同じ並び）
#![no_main]

use libfuzzer_sys::fuzz_target;

const STD: &str = include_str!("../../../std/std.pico");

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data).into_owned();
    ppsc_fuzz::on_big_stack(move || {
        let mut srcs: Vec<&str> = text.splitn(4, '\0').collect();
        srcs.push(STD);
        if let Ok(out) = ppsc::compile_sources_all_on_this_thread(&srcs, 20) {
            ppsc_fuzz::check_output(&out, srcs.len());
        }
    });
});
