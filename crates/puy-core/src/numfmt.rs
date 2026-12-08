//! Text forms and conversions of reals and `Currency` (`docs/spec/types.md` 8.4,
//! `docs/spec/semantics.md` 6.1, 5.3). Shared by constant folding, the dumps and the VM, so that
//! a folded constant and the value computed at run time give the same text.

/// `Currency` values are the value times this.
pub const CURR_SCALE: i64 = 10000;

use std::fmt;

/// The default text of a `Double` (`docs/spec/semantics.md` 6.1): the shortest digits that read
/// back to the same value, in fixed notation when the decimal exponent is in −5..14, otherwise as
/// `digitsEexp`.
pub fn f64_to_str(v: f64) -> String {
    f64_text(v).as_str().to_owned()
}

/// The default text of a `Single`: the shortest digits that read back as binary32.
pub fn f32_to_str(v: f32) -> String {
    f32_text(v).as_str().to_owned()
}

/// [`f64_to_str`] built on the stack, without allocating (`FloatToStr` makes one string of it).
pub fn f64_text(v: f64) -> RealText {
    default_text(&v, v.is_nan(), v.is_infinite(), v < 0.0)
}

/// [`f32_to_str`] built on the stack, without allocating.
pub fn f32_text(v: f32) -> RealText {
    default_text(&v, v.is_nan(), v.is_infinite(), v < 0.0)
}

/// The default text of a real of either size, from Rust's shortest `{:e}` digits for its size.
fn default_text(v: &impl fmt::LowerExp, nan: bool, infinite: bool, negative: bool) -> RealText {
    let mut out = RealText::new();
    if nan {
        out.push(b"NAN");
        return out;
    }
    if infinite {
        out.push(if negative { b"-INF" } else { b"INF" });
        return out;
    }
    // The shortest `{:e}` form of a `Double` has at most 24 characters (`-1.2345678901234567e-308`)
    let mut sci = RealText::new();
    fmt::Write::write_fmt(&mut sci, format_args!("{v:e}")).expect("`{:e}` of a real fits");
    layout_sci_into(&mut out, sci.as_bytes());
    out
}

/// The capacity of [`RealText`]: the default text of a `Double` has at most 24 characters (17
/// digits with a sign, a point and `E-324`, or with a sign and `0.0000`).
const REAL_TEXT_LEN: usize = 32;

/// A short ASCII text kept on the stack: the default text of a real ([`f64_text`]).
pub struct RealText {
    len: usize,
    buf: [u8; REAL_TEXT_LEN],
}

impl RealText {
    fn new() -> RealText {
        RealText {
            len: 0,
            buf: [0; REAL_TEXT_LEN],
        }
    }

    /// Appends ASCII bytes that fit (the callers write at most [`REAL_TEXT_LEN`]). Byte by
    /// byte: the pieces are a few bytes long, shorter than a call to copy them.
    fn push(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.buf[self.len] = *b;
            self.len += 1;
        }
    }

    /// The bytes of the text, all below U+0080.
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(self.as_bytes()).expect("the text of a real is ASCII")
    }
}

impl fmt::Write for RealText {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if s.len() > REAL_TEXT_LEN - self.len {
            return Err(fmt::Error);
        }
        self.push(s.as_bytes());
        Ok(())
    }
}

/// Lays out the digits of a Rust `{:e}` form (`-1.5e-7`) by the rules of 6.1 (the digits as
/// given: `Format`'s `g` passes digits rounded to a precision).
pub(crate) fn layout_sci(sci: &str) -> String {
    let mut out = Vec::new();
    layout_sci_into(&mut out, sci.as_bytes());
    String::from_utf8(out).expect("the layout of `{:e}` is ASCII")
}

/// Where [`layout_sci_into`] writes ASCII bytes.
trait AsciiSink {
    fn put(&mut self, bytes: &[u8]);

    fn put_zeros(&mut self, n: usize) {
        for _ in 0..n {
            self.put(b"0");
        }
    }
}

impl AsciiSink for Vec<u8> {
    fn put(&mut self, bytes: &[u8]) {
        self.extend_from_slice(bytes);
    }
}

impl AsciiSink for RealText {
    fn put(&mut self, bytes: &[u8]) {
        self.push(bytes);
    }
}

/// [`layout_sci`] written to `out`.
fn layout_sci_into(out: &mut impl AsciiSink, sci: &[u8]) {
    let e = sci
        .iter()
        .position(|b| *b == b'e')
        .expect("`{:e}` has an exponent");
    let (mantissa, exp) = (&sci[..e], parse_exp(&sci[e + 1..]));
    let (neg, mantissa) = match mantissa.split_first() {
        Some((b'-', m)) => (true, m),
        _ => (false, mantissa),
    };
    // `d` or `d.ddd`: the first digit, then the rest after the point
    let (first, rest) = match mantissa.split_first() {
        Some((_, [b'.', rest @ ..])) => (&mantissa[..1], rest),
        _ => (mantissa, &[][..]),
    };
    let n_digits = first.len() + rest.len();
    // The digits `from..to` of `first` followed by `rest`
    let digits = |out: &mut _, from: usize, to: usize| {
        let f = first.len();
        if from < f {
            AsciiSink::put(out, &first[from..to.min(f)]);
        }
        if to > f {
            AsciiSink::put(out, &rest[from.max(f) - f..to - f]);
        }
    };
    if neg {
        out.put(b"-");
    }
    if (-5..15).contains(&exp) {
        if exp < 0 {
            out.put(b"0.");
            out.put_zeros((-exp - 1) as usize);
            digits(out, 0, n_digits);
        } else {
            let int_len = exp as usize + 1;
            if n_digits <= int_len {
                digits(out, 0, n_digits);
                out.put_zeros(int_len - n_digits);
            } else {
                digits(out, 0, int_len);
                out.put(b".");
                digits(out, int_len, n_digits);
            }
        }
    } else {
        digits(out, 0, 1);
        if n_digits > 1 {
            out.put(b".");
            digits(out, 1, n_digits);
        }
        out.put(if exp < 0 { b"E-" } else { b"E" });
        // At most 3 digits (`E-324`; `g` with a precision rounds up to at most `E308`)
        let e = exp.unsigned_abs();
        debug_assert!(e < 1000);
        let text = [
            b'0' + (e / 100 % 10) as u8,
            b'0' + (e / 10 % 10) as u8,
            b'0' + (e % 10) as u8,
        ];
        let skip = match e {
            100.. => 0,
            10.. => 1,
            _ => 2,
        };
        out.put(&text[skip..]);
    }
}

/// The decimal exponent of a Rust `{:e}` form (the text after `e`: an optional `-` and digits).
fn parse_exp(exp: &[u8]) -> i32 {
    let (neg, digits) = match exp.split_first() {
        Some((b'-', d)) => (true, d),
        _ => (false, exp),
    };
    debug_assert!(!digits.is_empty() && digits.iter().all(u8::is_ascii_digit));
    let mut v: i32 = 0;
    for b in digits {
        v = v * 10 + i32::from(b - b'0');
    }
    if neg { -v } else { v }
}

/// `X:W:D` of a real (`docs/spec/semantics.md` 6.1): the exact decimal value of the binary value
/// rounded to `d` decimals, ties to even (`d <= 0`: no decimal point), written to `w`. INF and
/// NaN use the default text. `Err` if the text would exceed the string length limit, or if `w`
/// refuses it (`core::fmt` writes the zeros of a long fraction in pieces without allocating, so
/// a sink that allocates fallibly sees every byte).
pub fn f64_fixed(w: &mut impl fmt::Write, v: f64, d: i64) -> fmt::Result {
    if !v.is_finite() {
        return w.write_str(&f64_to_str(v));
    }
    let d = d.max(0);
    // The integer part has at most 309 digits
    if d > crate::sema::types::MAX_STRING_LEN as i64 - 400 {
        return Err(fmt::Error);
    }
    // Rust's fixed-precision formatting rounds the exact binary value to nearest, ties to even
    // (`fixed_text_rounds_the_exact_value` checks the ties). It takes at most 65535 digits, and
    // the exact value has at most 1074 after the point, so the rest are zeros
    let exact = d.min(EXACT_DIGITS) as usize;
    write!(w, "{v:.*}", exact)?;
    write_zeros(w, d as usize - exact)
}

/// More decimals (and significant digits) than the exact decimal value of any `Double` has (at
/// most 1074 after the point, 767 significant): digits past these are zeros.
pub const EXACT_DIGITS: i64 = 1100;

/// Units a fixed or exponential text can have besides the digits its precision asks for: the
/// integer part of a `Double` (at most 309 digits), the sign, the point and `E+ddd`.
pub const DIGITS_EXTRA: usize = 400;

/// Writes `n` zeros to `w` in pieces (without building them first).
pub fn write_zeros(w: &mut impl fmt::Write, mut n: usize) -> fmt::Result {
    const ZEROS: &str = "0000000000000000000000000000000000000000000000000000000000000000";
    while n > 0 {
        let k = n.min(ZEROS.len());
        w.write_str(&ZEROS[..k])?;
        n -= k;
    }
    Ok(())
}

/// The default text of a `Currency`: fixed notation without trailing zeros of the fraction, and
/// without `.` when there is no fraction (`1.5`, `100`, `0.0002`).
pub fn curr_to_str(c: i64) -> String {
    curr_text_wide(c as i128)
}

/// The decimal text of a scaled `Currency` value that may be out of range (for E0714):
/// `curr_to_str` of the wide value.
pub fn curr_text_wide(v: i128) -> String {
    let neg = v < 0;
    let a = v.unsigned_abs();
    let int = a / CURR_SCALE as u128;
    let frac = a % CURR_SCALE as u128;
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(&int.to_string());
    if frac != 0 {
        let f = format!("{frac:04}");
        out.push('.');
        out.push_str(f.trim_end_matches('0'));
    }
    out
}

/// `X:W:D` of a `Currency`: the value rounded to `d` decimals, ties to even, written to `w`
/// (`Err` as for [`f64_fixed`]).
pub fn curr_fixed(w: &mut impl fmt::Write, c: i64, d: i64) -> fmt::Result {
    let d = d.max(0);
    if d > crate::sema::types::MAX_STRING_LEN as i64 - 40 {
        return Err(fmt::Error);
    }
    let neg = c < 0;
    let a = c.unsigned_abs() as u128;
    if neg {
        w.write_char('-')?;
    }
    if d >= 4 {
        // Exact: pad the four decimals with zeros
        let s = CURR_SCALE as u128;
        write!(w, "{}.{:04}", a / s, a % s)?;
        return write_zeros(w, d as usize - 4);
    }
    // Round to `d` decimals: the value in units of 10^-d
    let unit = 10u128.pow(4 - d as u32);
    let q = div_round_even(a, unit);
    let p = 10u128.pow(d as u32);
    if d == 0 {
        write!(w, "{}", q / p)
    } else {
        write!(w, "{}.{:0width$}", q / p, q % p, width = d as usize)
    }
}

/// `a / b` rounded to the nearest integer, ties to even (`b > 0`).
fn div_round_even(a: u128, b: u128) -> u128 {
    let q = a / b;
    let r = a % b;
    if r * 2 > b || (r * 2 == b && q % 2 == 1) {
        q + 1
    } else {
        q
    }
}

/// `a / b` rounded to the nearest integer, ties to even (`b != 0`).
fn idiv_round_even(a: i128, b: i128) -> i128 {
    let neg = (a < 0) != (b < 0);
    let q = div_round_even(a.unsigned_abs(), b.unsigned_abs()) as i128;
    if neg { -q } else { q }
}

/// Whether the scaled value is in the range of `Currency` (that of `Int64`).
fn curr_in_range(v: i128) -> Option<i64> {
    i64::try_from(v).ok()
}

/// An integer as a `Currency` (`None`: out of range; `EOverflow`).
pub fn int_to_curr(v: i128) -> Option<i64> {
    curr_in_range(v.checked_mul(CURR_SCALE as i128)?)
}

pub fn curr_add(a: i64, b: i64) -> Option<i64> {
    a.checked_add(b)
}

pub fn curr_sub(a: i64, b: i64) -> Option<i64> {
    a.checked_sub(b)
}

/// The product, rounded to four decimals (ties to even).
pub fn curr_mul(a: i64, b: i64) -> Option<i64> {
    curr_in_range(idiv_round_even(a as i128 * b as i128, CURR_SCALE as i128))
}

/// The quotient, rounded to four decimals (ties to even). `Err(())` for a zero divisor
/// (`EZeroDivide`), `Ok(None)` when out of range (`EOverflow`).
#[allow(clippy::result_unit_err)]
pub fn curr_div(a: i64, b: i64) -> Result<Option<i64>, ()> {
    if b == 0 {
        return Err(());
    }
    Ok(curr_in_range(idiv_round_even(
        a as i128 * CURR_SCALE as i128,
        b as i128,
    )))
}

/// A real as a `Currency`: the exact binary value times 10000, rounded to an integer (ties to
/// even). `None` for NaN, an infinity or a value out of range (`EOverflow`).
pub fn f64_to_curr(v: f64) -> Option<i64> {
    if !v.is_finite() {
        return None;
    }
    if v == 0.0 {
        return Some(0);
    }
    let bits = v.to_bits();
    let neg = bits >> 63 != 0;
    let exp_bits = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    // v = m * 2^e
    let (m, e) = if exp_bits == 0 {
        (frac, -1074)
    } else {
        (frac | (1u64 << 52), exp_bits - 1075)
    };
    let scaled = m as u128 * CURR_SCALE as u128; // < 2^67
    let mag: u128 = if e >= 0 {
        if e > 63 {
            return None;
        }
        scaled.checked_shl(e as u32).filter(|x| x >> e == scaled)?
    } else if -e >= 100 {
        0
    } else {
        div_round_even(scaled, 1u128 << (-e) as u32)
    };
    let mag = i128::try_from(mag).ok()?;
    curr_in_range(if neg { -mag } else { mag })
}

/// The decimal text of a scaled `Currency` (`-12.3456`), exact.
fn curr_decimal(c: i64) -> String {
    let neg = c < 0;
    let a = c.unsigned_abs();
    format!(
        "{}{}.{:04}",
        if neg { "-" } else { "" },
        a / CURR_SCALE as u64,
        a % CURR_SCALE as u64
    )
}

/// A `Currency` as the nearest `Double`.
pub fn curr_to_f64(c: i64) -> f64 {
    if c.unsigned_abs() < 1 << 53 {
        // Both exact, so the one division rounds correctly
        c as f64 / CURR_SCALE as f64
    } else {
        curr_decimal(c)
            .parse()
            .expect("the decimal text of a Currency parses")
    }
}

/// A `Currency` as the nearest `Single` (one rounding).
pub fn curr_to_f32(c: i64) -> f32 {
    curr_decimal(c)
        .parse()
        .expect("the decimal text of a Currency parses")
}

/// An integer as the nearest `Double`.
pub fn int_to_f64(v: i128) -> f64 {
    v as f64
}

/// `Trunc` and `Round` (`docs/spec/semantics.md` 5.3): `None` for NaN, an infinity or a result
/// outside `Int64` (`EInvalidOp`).
pub fn f64_to_int(v: f64, round: bool) -> Option<i64> {
    let r = if round {
        v.round_ties_even()
    } else {
        v.trunc()
    };
    // -2^63 is exact; 2^63 is the first value out of range
    if r.is_nan() || !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&r) {
        return None;
    }
    Some(r as i64)
}

/// `Trunc` / `Round` of a `Currency` (always in range).
pub fn curr_to_int(c: i64, round: bool) -> i64 {
    if round {
        idiv_round_even(c as i128, CURR_SCALE as i128) as i64
    } else {
        c / CURR_SCALE
    }
}

/// `StrToFloat` (`docs/spec/semantics.md` 5.3): leading blanks, a sign, decimal digits, `.` and a
/// fraction, `e` / `E` and an exponent; or `INF`, `-INF`, `NAN` (any case). Nothing may follow.
pub fn parse_f64(units: &[u16]) -> Option<f64> {
    let start = units.iter().position(|u| !matches!(u, 32 | 9));
    let rest = &units[start.unwrap_or(units.len())..];
    // Every form taken is ASCII, so a unit at or above U+0080 rejects the text. The text of a
    // number is short: copied to the stack, otherwise to the heap
    let ascii = |u: &u16| u8::try_from(*u).ok().filter(u8::is_ascii);
    const SHORT: usize = 64;
    if rest.len() <= SHORT {
        let mut short = [0u8; SHORT];
        for (b, u) in short.iter_mut().zip(rest) {
            *b = ascii(u)?;
        }
        parse_f64_ascii(&short[..rest.len()])
    } else {
        let long: Vec<u8> = rest.iter().map(ascii).collect::<Option<_>>()?;
        parse_f64_ascii(&long)
    }
}

/// [`parse_f64`] of a one-byte string (every byte below U+0080), read in place.
pub fn parse_f64_bytes(bytes: &[u8]) -> Option<f64> {
    let start = bytes.iter().position(|b| !matches!(b, b' ' | b'\t'));
    parse_f64_ascii(&bytes[start.unwrap_or(bytes.len())..])
}

/// [`parse_f64`] of ASCII text whose leading blanks are skipped.
fn parse_f64_ascii(s: &[u8]) -> Option<f64> {
    let (neg, b) = match s.first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    if b.eq_ignore_ascii_case(b"inf") {
        return Some(if neg {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        });
    }
    if b.eq_ignore_ascii_case(b"nan") {
        return Some(f64::NAN);
    }
    let mut j = 0;
    let digits = |j: &mut usize| {
        let start = *j;
        while *j < b.len() && b[*j].is_ascii_digit() {
            *j += 1;
        }
        *j - start
    };
    let int_digits = digits(&mut j);
    let mut frac_digits = 0;
    if j < b.len() && b[j] == b'.' {
        j += 1;
        frac_digits = digits(&mut j);
    }
    if int_digits + frac_digits == 0 {
        return None;
    }
    if j < b.len() && (b[j] == b'e' || b[j] == b'E') {
        j += 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        if digits(&mut j) == 0 {
            return None;
        }
    }
    if j != b.len() {
        return None;
    }
    let v: f64 = std::str::from_utf8(b).ok()?.parse().ok()?;
    Some(if neg { -v } else { v })
}

#[cfg(test)]
mod tests {
    use super::*;

    // The default text follows the examples of semantics.md 6.1.
    #[test]
    fn default_text_of_doubles() {
        for (v, s) in [
            (1.5, "1.5"),
            (100.0, "100"),
            (0.0001, "0.0001"),
            (0.00001, "0.00001"),
            (0.1 + 0.2, "0.30000000000000004"),
            (1e20, "1E20"),
            (1.5e-7, "1.5E-7"),
            (1e15, "1E15"),
            (123456789012345.0, "123456789012345"),
            (-0.0, "-0"),
            (-2.5, "-2.5"),
            (f64::INFINITY, "INF"),
            (f64::NEG_INFINITY, "-INF"),
            (f64::NAN, "NAN"),
            // The longest texts (built on the stack)
            (-1.2345678901234568e-5, "-0.000012345678901234568"),
            (-2.2250738585072014e-308, "-2.2250738585072014E-308"),
            (123456789012345.67, "123456789012345.67"),
            (f64::MAX, "1.7976931348623157E308"),
            (5e-324, "5E-324"),
        ] {
            assert_eq!(f64_to_str(v), s, "{v}");
        }
    }

    // A Single is shown with the digits that read back as binary32.
    #[test]
    fn default_text_of_singles() {
        assert_eq!(f32_to_str(0.1), "0.1");
        assert_eq!(f32_to_str(16777217.0), "16777216");
    }

    // `X:W:D` rounds the exact binary value, ties to even.
    #[test]
    fn fixed_text_rounds_the_exact_value() {
        for (v, d, s) in [
            (0.125, 2, "0.12"),
            (0.375, 2, "0.38"),
            (2.5, 0, "2"),
            (2.675, 2, "2.67"),
            (1.0, -1, "1"),
            (f64::NAN, 2, "NAN"),
        ] {
            let mut t = String::new();
            f64_fixed(&mut t, v, d).unwrap();
            assert_eq!(t, s, "{v}:{d}");
        }
    }

    // More decimals than Rust's formatting takes (65535) are zeros after the exact digits of
    // the value, not a panic.
    #[test]
    fn fixed_text_past_the_format_precision_limit() {
        let mut t = String::new();
        f64_fixed(&mut t, 0.1, 70000).unwrap();
        assert_eq!(t.len(), 70002);
        assert!(t.starts_with("0.1000000000000000055511151231257827021181583404541015625000"));
        assert!(t[60..].bytes().all(|b| b == b'0'));
    }

    // Currency text: trailing zeros dropped, and the fixed form rounded ties to even.
    #[test]
    fn currency_text() {
        assert_eq!(curr_to_str(15000), "1.5");
        assert_eq!(curr_to_str(1_000_000), "100");
        assert_eq!(curr_to_str(2), "0.0002");
        assert_eq!(curr_to_str(-15000), "-1.5");
        for (c, d, s) in [
            (12500, 1, "1.2"),
            (13500, 0, "1"),
            (15000, 0, "2"),
            (-15, 2, "-0.00"),
            (12345, 6, "1.234500"),
        ] {
            let mut t = String::new();
            curr_fixed(&mut t, c, d).unwrap();
            assert_eq!(t, s, "{c}:{d}");
        }
        // More decimals than the four kept are zeros written in pieces of 64
        let mut t = String::new();
        curr_fixed(&mut t, -12345, 70).unwrap();
        assert_eq!(t, format!("-1.2345{}", "0".repeat(66)));
    }

    // Currency arithmetic rounds ties to even and reports overflow and a zero divisor.
    #[test]
    fn currency_arithmetic() {
        assert_eq!(curr_mul(15000, 15000), Some(22500));
        // 0.0001 * 0.5 = 0.00005 -> 0 (tie to even)
        assert_eq!(curr_mul(1, 5000), Some(0));
        assert_eq!(curr_mul(3, 5000), Some(2));
        assert_eq!(curr_div(10000, 30000), Ok(Some(3333)));
        assert_eq!(curr_div(1, 0), Err(()));
        assert_eq!(curr_mul(i64::MAX, 20000), None);
        assert_eq!(
            int_to_curr(922_337_203_685_477),
            Some(9_223_372_036_854_770_000)
        );
        assert_eq!(int_to_curr(922_337_203_685_478), None);
    }

    // A real converted to Currency uses the exact binary value.
    #[test]
    fn real_to_currency() {
        assert_eq!(f64_to_curr(0.1), Some(1000));
        // 0.00005 is a little above the tie in binary
        assert_eq!(f64_to_curr(0.00005), Some(1));
        // 1/32 and 3/32 are exact ties: 312.5 and 937.5 go to even
        assert_eq!(f64_to_curr(0.03125), Some(312));
        assert_eq!(f64_to_curr(0.09375), Some(938));
        assert_eq!(f64_to_curr(-1.5), Some(-15000));
        assert_eq!(f64_to_curr(f64::NAN), None);
        assert_eq!(f64_to_curr(1e30), None);
        assert_eq!(curr_to_f64(1000), 0.1);
    }

    // Trunc / Round fail outside Int64.
    #[test]
    fn real_to_integer() {
        assert_eq!(f64_to_int(2.5, true), Some(2));
        assert_eq!(f64_to_int(-2.7, false), Some(-2));
        assert_eq!(f64_to_int(9.3e18, false), None);
        assert_eq!(
            f64_to_int(-9_223_372_036_854_775_808.0, false),
            Some(i64::MIN)
        );
        assert_eq!(f64_to_int(f64::NAN, true), None);
    }

    // StrToFloat accepts the forms of 5.3 and nothing after them.
    #[test]
    fn parse_reals() {
        // The code units of a UTF-16 string and the bytes of a one-byte string read the same
        let p = |s: &str| {
            let v = parse_f64(&s.encode_utf16().collect::<Vec<_>>());
            assert_eq!(
                parse_f64_bytes(s.as_bytes()).map(f64::to_bits),
                v.map(f64::to_bits),
                "{s}"
            );
            v
        };
        assert_eq!(p("  1.5"), Some(1.5));
        assert_eq!(p("-2e3"), Some(-2000.0));
        assert_eq!(p(".5"), Some(0.5));
        assert_eq!(p("-inf"), Some(f64::NEG_INFINITY));
        assert!(p("NaN").unwrap().is_nan());
        assert_eq!(p("1.5 "), None);
        assert_eq!(p("1e"), None);
        assert_eq!(p("."), None);
        assert_eq!(p("1,5"), None);
        assert_eq!(p(""), None);
        assert_eq!(p(" \t"), None);
        // Longer than the part kept on the stack
        assert_eq!(p(&format!("0.{}1", "0".repeat(100))), Some(1e-101));
        assert_eq!(p(&format!("  1{}x", "0".repeat(100))), None);
        // Text that is not ASCII is no number
        assert_eq!(parse_f64(&[0x31, 0x00E9]), None);
        assert_eq!(parse_f64(&[0xD800, 0x31]), None);
    }
}
