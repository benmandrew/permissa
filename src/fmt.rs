//! Number and field formatting for the output formats. Plain Rust, so the fuzz
//! targets can include it.

/// Format like C's "%.4g", for the human-readable table, except that -0
/// prints as 0.
pub fn fmt_g(x: f64) -> String {
    if !x.is_finite() {
        return fmt_full(x);
    }
    if x == 0.0 {
        return "0".into();
    }
    // 4 significant digits
    let s = format!("{x:.3e}");
    let (mant, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let strip = |m: &str| -> String {
        if m.contains('.') {
            m.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            m.to_string()
        }
    };
    if (-4..4).contains(&exp) {
        strip(&format!("{:.*}", (3 - exp).unsigned_abs() as usize, x))
    } else {
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{}e{}{:02}", strip(mant), sign, exp.abs())
    }
}

/// Shortest representation that reads back to the same f64.
pub fn fmt_full(x: f64) -> String {
    if x.is_nan() {
        "nan".into()
    } else if x.is_infinite() {
        if x < 0.0 { "-inf" } else { "inf" }.into()
    } else if x == 0.0 || (1e-5..1e16).contains(&x.abs()) {
        format!("{x}")
    } else {
        format!("{x:e}")
    }
}

/// Tabs and newlines would break a TSV row.
pub fn tsv_field(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}
