//! 1 つのソースをコンパイルする。パニックしないことと、コンパイルできたら check_output の性質を確かめる。
//! エラーを集める（上限 20）コンパイルでも、最初のエラーは上限 1 のときと同じ（DESIGN.md §5）
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let src = String::from_utf8_lossy(data).into_owned();
    ppsc_fuzz::on_big_stack(move || {
        // pps fmt：字句が読めるソースは、内部エラーを出さず、2 回目は変わらない
        if let Ok(once) = ppsc::fmt::format(&src) {
            assert_eq!(ppsc::fmt::format(&once).expect("formatted source must format"), once, "fmt is not idempotent");
        }
        let one = ppsc::compile_sources_all_on_this_thread(&[&src], 1);
        let many = ppsc::compile_sources_all_on_this_thread(&[&src], 20);
        match (&one, &many) {
            (Ok(a), Ok(b)) => {
                assert_eq!(a.module, b.module, "max_errors changed the output");
                ppsc_fuzz::check_output(a, 1);
            }
            (Err(a), Err(b)) => {
                assert!(a.len() == 1 && (1..=20).contains(&b.len()));
                assert_eq!((a[0].pos, &a[0].msg), (b[0].pos, &b[0].msg), "first error differs");
            }
            _ => panic!("max_errors changed success: {:?} / {:?}", one.is_ok(), many.is_ok()),
        }
    });
});
