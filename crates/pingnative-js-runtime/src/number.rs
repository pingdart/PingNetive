//! JavaScript Number semantics on `f64`: `Number::toString`, `StringToNumber`, integer
//! conversions and the arithmetic operators whose behaviour differs from Rust's.
//!
//! JavaScript has a single IEEE-754 double `Number` type. There is no separate integer type, so
//! `1` and `1.0` are the same value, `NaN !== NaN`, and `-0` is distinct from `+0` under
//! `Object.is` but equal under `===`.

use crate::string::JsString;

/// `Number::toString(x)` with radix 10 (ECMA-262 `Number::toString`).
pub fn number_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x == 0.0 {
        return "0".to_string();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-Infinity" } else { "Infinity" }.to_string();
    }
    let mut out = String::new();
    if x < 0.0 {
        out.push('-');
    }
    // Rust's `{:e}` prints the shortest digit string that round-trips, which is the `k` digits
    // of the specification; only the layout differs.
    let sci = format!("{:e}", x.abs());
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let exp10: i32 = exp.parse().unwrap_or(0);
    let k = digits.len() as i32;
    let n = exp10 + 1;

    if k <= n && n <= 21 {
        out.push_str(&digits);
        out.extend(std::iter::repeat_n('0', (n - k) as usize));
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-n) as usize));
        out.push_str(&digits);
    } else {
        let e = n - 1;
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if e < 0 { '-' } else { '+' });
        out.push_str(&e.abs().to_string());
    }
    out
}

/// `StringToNumber`: trims ECMAScript whitespace; the empty string is `0`; accepts decimal
/// literals, `Infinity`, and `0x`/`0o`/`0b` integers (unsigned only); anything else is `NaN`.
pub fn string_to_number(s: &JsString) -> f64 {
    let trimmed = s.trim();
    // Every numeric literal is ASCII, so a non-ASCII remainder can only be NaN.
    match trimmed.as_ascii_str() {
        Some(text) => parse_numeric_literal(text),
        None => f64::NAN,
    }
}

fn parse_numeric_literal(s: &str) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    match s {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0] == b'0' {
        let radix = match bytes[1] {
            b'x' | b'X' => Some(16),
            b'o' | b'O' => Some(8),
            b'b' | b'B' => Some(2),
            _ => None,
        };
        if let Some(radix) = radix {
            return parse_radix_integer(&s[2..], radix);
        }
    }
    parse_decimal_literal(s)
}

fn parse_radix_integer(digits: &str, radix: u32) -> f64 {
    if digits.is_empty() {
        return f64::NAN;
    }
    let mut exact: u128 = 0;
    let mut overflowed = false;
    let mut approx = 0.0f64;
    for c in digits.chars() {
        let Some(d) = c.to_digit(radix) else {
            return f64::NAN;
        };
        approx = approx * f64::from(radix) + f64::from(d);
        match exact
            .checked_mul(u128::from(radix))
            .and_then(|v| v.checked_add(u128::from(d)))
        {
            Some(v) => exact = v,
            None => overflowed = true,
        }
    }
    if overflowed {
        approx
    } else {
        exact as f64
    }
}

/// Validates `StrDecimalLiteral` strictly and normalizes it for Rust's parser.
fn parse_decimal_literal(s: &str) -> f64 {
    let b = s.as_bytes();
    let mut i = 0;
    let mut negative = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        negative = b[i] == b'-';
        i += 1;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int_part = &s[int_start..i];
    let mut frac_part = "";
    let mut has_dot = false;
    if i < b.len() && b[i] == b'.' {
        has_dot = true;
        i += 1;
        let frac_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        frac_part = &s[frac_start..i];
    }
    if int_part.is_empty() && frac_part.is_empty() {
        return f64::NAN;
    }
    let mut exponent = "0";
    let mut exp_negative = false;
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            exp_negative = b[i] == b'-';
            i += 1;
        }
        let exp_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if exp_start == i {
            return f64::NAN;
        }
        exponent = &s[exp_start..i];
    }
    if i != b.len() {
        return f64::NAN;
    }
    // The text is already validated. When it has digits on both sides of any '.', Rust's parser
    // accepts it as written, so skip the normalizing allocation.
    if !int_part.is_empty() && (!has_dot || !frac_part.is_empty()) {
        return s.parse::<f64>().unwrap_or(f64::NAN);
    }
    let normalized = format!(
        "{}{}.{}e{}{}",
        if negative { "-" } else { "" },
        if int_part.is_empty() { "0" } else { int_part },
        if frac_part.is_empty() { "0" } else { frac_part },
        if exp_negative { "-" } else { "" },
        exponent
    );
    normalized.parse::<f64>().unwrap_or(f64::NAN)
}

/// `ToIntegerOrInfinity`: `NaN` becomes `0`, infinities are kept, other values are truncated
/// toward zero (and `-0` becomes `+0`).
pub fn to_integer_or_infinity(x: f64) -> f64 {
    if x.is_nan() {
        return 0.0;
    }
    if x.is_infinite() {
        return x;
    }
    let t = x.trunc();
    if t == 0.0 {
        0.0
    } else {
        t
    }
}

/// `ToInt32` (the `|0` operator).
pub fn to_int32(x: f64) -> i32 {
    to_uint32(x) as i32
}

/// `ToUint32` (the `>>> 0` operator).
pub fn to_uint32(x: f64) -> u32 {
    if !x.is_finite() {
        return 0;
    }
    x.trunc().rem_euclid(4_294_967_296.0) as u64 as u32
}

/// The `%` operator. Rust's `f64` remainder already matches `fmod`: the result takes the sign
/// of the dividend, `x % 0` and `±Infinity % y` are `NaN`, and `x % ±Infinity` is `x`.
pub fn remainder(a: f64, b: f64) -> f64 {
    a % b
}

/// The `**` operator. Differs from Rust's `powf` when the base is `±1` and the exponent is
/// infinite or `NaN`: JavaScript yields `NaN`, `powf(1, ±inf)` yields `1`.
pub fn exponentiate(base: f64, exponent: f64) -> f64 {
    if exponent.is_nan() {
        return f64::NAN;
    }
    if exponent == 0.0 {
        return 1.0;
    }
    if exponent.is_infinite() && base.abs() == 1.0 {
        return f64::NAN;
    }
    base.powf(exponent)
}

/// Canonical bit pattern for use as a hash key: all NaNs collapse to one value and `-0`
/// collapses to `+0` (SameValueZero key normalization for `Map`/`Set`).
pub fn canonical_key_bits(x: f64) -> u64 {
    if x.is_nan() {
        0x7ff8_0000_0000_0000
    } else if x == 0.0 {
        0
    } else {
        x.to_bits()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s2n(text: &str) -> f64 {
        string_to_number(&JsString::new(text))
    }

    #[test]
    fn number_to_string_layouts_match_the_specification() {
        let cases: &[(f64, &str)] = &[
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (-1.5, "-1.5"),
            (123.456, "123.456"),
            (1.0 / 3.0, "0.3333333333333333"),
            (0.1 + 0.2, "0.30000000000000004"),
            (100.0, "100"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (123456789012345680000.0, "123456789012345680000"),
            (1.5e300, "1.5e+300"),
            (0.000001, "0.000001"),
            (1e-7, "1e-7"),
            (1.5e-7, "1.5e-7"),
            (5e-324, "5e-324"),
            (f64::MAX, "1.7976931348623157e+308"),
            (9007199254740992.0, "9007199254740992"),
            (f64::NAN, "NaN"),
            (f64::INFINITY, "Infinity"),
            (f64::NEG_INFINITY, "-Infinity"),
        ];
        for (x, expected) in cases {
            assert_eq!(number_to_string(*x), *expected, "number_to_string({x:e})");
        }
    }

    #[test]
    fn string_to_number_accepts_exactly_the_ecmascript_grammar() {
        assert_eq!(s2n(""), 0.0);
        assert_eq!(s2n("   "), 0.0);
        assert_eq!(s2n("  12  "), 12.0);
        assert_eq!(s2n("\t\n12\r\n"), 12.0);
        assert_eq!(s2n("\u{A0}12\u{A0}"), 12.0);
        assert_eq!(s2n("-12"), -12.0);
        assert_eq!(s2n("+12"), 12.0);
        assert_eq!(s2n(".5"), 0.5);
        assert_eq!(s2n("5."), 5.0);
        assert_eq!(s2n("1e3"), 1000.0);
        assert_eq!(s2n("1E+3"), 1000.0);
        assert_eq!(s2n("1e-3"), 0.001);
        assert_eq!(s2n("0x10"), 16.0);
        assert_eq!(s2n("0XfF"), 255.0);
        assert_eq!(s2n("0o17"), 15.0);
        assert_eq!(s2n("0b101"), 5.0);
        assert_eq!(s2n("Infinity"), f64::INFINITY);
        assert_eq!(s2n("-Infinity"), f64::NEG_INFINITY);
        assert_eq!(s2n("1e400"), f64::INFINITY);
        assert!(s2n("-0").is_sign_negative() && s2n("-0") == 0.0);

        for bad in [
            "e3", "1e", ".", "+", "-", "--1", "1..2", "1 2", "12px", "1_000", "0x", "0b2", "-0x10",
            "+0x10", "infinity", "inf", "nan", "NaN", ".e1", "\u{663}",
        ] {
            assert!(s2n(bad).is_nan(), "{bad:?} must be NaN");
        }
    }

    #[test]
    fn integer_conversions_wrap_modulo_two_to_the_thirty_two() {
        assert_eq!(to_int32(4294967296.0), 0);
        assert_eq!(to_int32(2147483648.0), -2147483648);
        assert_eq!(to_int32(-2147483649.0), 2147483647);
        assert_eq!(to_int32(1.9), 1);
        assert_eq!(to_int32(-1.9), -1);
        assert_eq!(to_int32(f64::NAN), 0);
        assert_eq!(to_int32(f64::INFINITY), 0);
        assert_eq!(to_uint32(-1.0), 4294967295);
        assert_eq!(to_uint32(4294967297.0), 1);
        assert_eq!(to_integer_or_infinity(f64::NAN), 0.0);
        assert_eq!(
            to_integer_or_infinity(-0.5).to_bits(),
            0.0f64.to_bits(),
            "-0 normalizes to +0"
        );
        assert_eq!(to_integer_or_infinity(f64::NEG_INFINITY), f64::NEG_INFINITY);
    }

    #[test]
    fn exponentiation_differs_from_powf_at_the_documented_edges() {
        assert!(exponentiate(1.0, f64::INFINITY).is_nan());
        assert!(exponentiate(-1.0, f64::NEG_INFINITY).is_nan());
        assert!(exponentiate(2.0, f64::NAN).is_nan());
        assert_eq!(exponentiate(f64::NAN, 0.0), 1.0);
        assert_eq!(exponentiate(2.0, 10.0), 1024.0);
        assert_eq!(
            1.0f64.powf(f64::INFINITY),
            1.0,
            "Rust semantics, for contrast"
        );
    }

    #[test]
    fn remainder_follows_the_dividend_sign() {
        assert_eq!(remainder(5.5, 2.0), 1.5);
        assert_eq!(remainder(-5.0, 3.0), -2.0);
        assert!(remainder(1.0, 0.0).is_nan());
        assert!(remainder(f64::INFINITY, 2.0).is_nan());
        assert_eq!(remainder(3.0, f64::INFINITY), 3.0);
        assert!(remainder(-0.0, 5.0).is_sign_negative());
    }

    #[test]
    fn canonical_key_bits_collapse_nan_and_negative_zero_only() {
        assert_eq!(canonical_key_bits(f64::NAN), canonical_key_bits(-f64::NAN));
        assert_eq!(canonical_key_bits(0.0), canonical_key_bits(-0.0));
        assert_ne!(canonical_key_bits(1.0), canonical_key_bits(2.0));
    }
}
