//! Output formatting: `fmt_full` must read back exactly, `fmt_g` must match
//! C's "%.4g" (except that -0 prints as 0), and `tsv_field` must leave no tab or line break.
#![no_main]

use std::ffi::CStr;

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use permissa_fuzz::fmt::{fmt_full, fmt_g, tsv_field};

#[derive(Arbitrary, Debug)]
struct Input {
    bits: u64,
    text: String,
}

fn c_g4(x: f64) -> String {
    let mut buf = [0u8; 64];
    // SAFETY: the buffer is large enough for any "%.4g" output and snprintf
    // writes a terminating NUL within its size.
    unsafe {
        libc::snprintf(buf.as_mut_ptr().cast(), buf.len(), c"%.4g".as_ptr(), x);
        CStr::from_ptr(buf.as_ptr().cast())
            .to_str()
            .unwrap()
            .to_owned()
    }
}

fuzz_target!(|x: Input| {
    let v = f64::from_bits(x.bits);

    let full = fmt_full(v);
    if v.is_nan() {
        assert_eq!(full, "nan");
    } else {
        let back: f64 = full.parse().unwrap_or_else(|e| panic!("{full:?}: {e}"));
        assert_eq!(back.to_bits(), v.to_bits(), "{v:e} printed as {full:?}");
    }

    let g = fmt_g(v);
    if v == 0.0 {
        assert_eq!(g, "0", "fmt_g({v:e})");
    } else if v.is_finite() {
        assert_eq!(g, c_g4(v), "fmt_g({v:e})");
    }

    let field = tsv_field(&x.text);
    assert!(!field.contains(['\t', '\n', '\r']), "{field:?}");
});
