//! Python-compatible float and integer arithmetic for byte-exact mark rendering (`car-brand/src/pyfmt.rs`).

use std::f64::consts::PI;

/// Python `a % b` for floats: result carries the sign of `b`.
pub(crate) fn rem(a: f64, b: f64) -> f64 {
    let mut m = a % b;
    if m != 0.0 {
        if (b < 0.0) != (m < 0.0) {
            m += b;
        }
    } else {
        m = 0.0f64.copysign(b);
    }
    m
}

/// Python `round(x)` (nearest integer, half to even).
pub(crate) fn round_int(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// Python `max(a, b)`: first unless second is greater.
pub(crate) fn max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

/// Python `math.atan2(y, x)` (CPython special cases, then libm).
pub(crate) fn atan2(y: f64, x: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if y.is_infinite() {
        if x.is_infinite() {
            return if 1.0f64.copysign(x) == 1.0 {
                (0.25 * PI).copysign(y)
            } else {
                (0.75 * PI).copysign(y)
            };
        }
        return (0.5 * PI).copysign(y);
    }
    if x.is_infinite() || y == 0.0 {
        return if 1.0f64.copysign(x) == 1.0 {
            0.0f64.copysign(y)
        } else {
            PI.copysign(y)
        };
    }
    y.atan2(x)
}

/// Python integer floor division `a // b` for positive `b`.
pub(crate) fn floor_div(a: i64, b: i64) -> i64 {
    a.div_euclid(b) - if b < 0 && a.rem_euclid(b) != 0 { 1 } else { 0 }
}

fn frexp_exponent(x: f64) -> i32 {
    let bits = x.abs().to_bits();
    let biased = (bits >> 52) as i32;
    if biased == 0 {
        let mantissa = bits & ((1u64 << 52) - 1);
        let top = 63 - mantissa.leading_zeros() as i32;
        top - 1074 + 1
    } else {
        biased - 1022
    }
}

fn power_of_two(e: i32) -> f64 {
    if e >= -1022 {
        f64::from_bits(((e + 1023) as u64) << 52)
    } else {
        f64::from_bits(1u64 << (e + 1074))
    }
}

fn dl_mul(x: f64, y: f64) -> (f64, f64) {
    let z = x * y;
    (z, x.mul_add(y, -z))
}

fn dl_fast_sum(a: f64, b: f64) -> (f64, f64) {
    let hi = a + b;
    (hi, (a - hi) + b)
}

/// CPython 3.10+ `math.hypot(x, y)` (`vector_norm`: lossless sum of squares + single correction).
pub(crate) fn hypot(x: f64, y: f64) -> f64 {
    let mut vec = [x.abs(), y.abs()];
    let max_val = if vec[1] > vec[0] { vec[1] } else { vec[0] };
    let found_nan = vec[0].is_nan() || vec[1].is_nan();
    vector_norm(&mut vec, max_val, found_nan)
}

fn vector_norm(vec: &mut [f64; 2], max_val: f64, found_nan: bool) -> f64 {
    if max_val.is_infinite() {
        return max_val;
    }
    if found_nan {
        return f64::NAN;
    }
    if max_val == 0.0 {
        return 0.0;
    }
    let max_e = frexp_exponent(max_val);
    if max_e < -1023 {
        for x in vec.iter_mut() {
            *x /= f64::MIN_POSITIVE;
        }
        return f64::MIN_POSITIVE * vector_norm(vec, max_val / f64::MIN_POSITIVE, found_nan);
    }
    let scale = power_of_two(-max_e);
    let (mut csum, mut frac1, mut frac2) = (1.0f64, 0.0f64, 0.0f64);
    for x in vec.iter() {
        let x = *x * scale;
        let (hi, lo) = dl_mul(x, x);
        let (sum, low) = dl_fast_sum(csum, hi);
        csum = sum;
        frac1 += lo;
        frac2 += low;
    }
    let mut h = (csum - 1.0 + (frac1 + frac2)).sqrt();
    let (hi, lo) = dl_mul(-h, h);
    let (sum, low) = dl_fast_sum(csum, hi);
    csum = sum;
    frac1 += lo;
    frac2 += low;
    let x = csum - 1.0 + (frac1 + frac2);
    h += x / (2.0 * h);
    h / scale
}
