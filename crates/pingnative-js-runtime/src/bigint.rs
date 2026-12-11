//! Pure-Rust arbitrary-precision signed integer (`BigInt`) with a zero-allocation `i64` fast path.
//!
//! `size_of::<JsBigInt>() == 16` (8-byte aligned), preserving `size_of::<JsValue>() == 24`.
//! Representation is canonical: values in `i64::MIN..=i64::MAX` always use `Small(i64)`, and
//! `Big` always has non-empty limbs with a non-zero most-significant limb outside `i64` range.

use std::cmp::Ordering;
use std::fmt;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BigIntRepr {
    pub(crate) neg: bool,
    /// Little-endian base-`2^32` limbs. Most-significant limb is non-zero.
    pub(crate) limbs: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum JsBigInt {
    Small(i64),
    Big(Arc<BigIntRepr>),
}

impl JsBigInt {
    pub const fn zero() -> Self {
        Self::Small(0)
    }

    pub const fn from_i64(v: i64) -> Self {
        Self::Small(v)
    }

    pub fn from_i128(v: i128) -> Self {
        if let Ok(s) = i64::try_from(v) {
            return Self::Small(s);
        }
        let neg = v < 0;
        let mag = v.unsigned_abs();
        let limbs = u128_to_limbs(mag);
        Self::from_parts(neg, limbs)
    }

    pub fn is_zero(&self) -> bool {
        matches!(self, Self::Small(0))
    }

    pub fn is_negative(&self) -> bool {
        match self {
            Self::Small(v) => *v < 0,
            Self::Big(r) => r.neg,
        }
    }

    pub fn to_i128_checked(&self) -> Option<i128> {
        match self {
            Self::Small(v) => Some(i128::from(*v)),
            Self::Big(r) => {
                if r.limbs.len() > 4 {
                    return None;
                }
                let mut mag = 0u128;
                for &l in r.limbs.iter().rev() {
                    mag = (mag << 32) | u128::from(l);
                }
                if r.neg {
                    if mag == (i128::MAX as u128) + 1 {
                        Some(i128::MIN)
                    } else if mag <= i128::MAX as u128 {
                        Some(-(mag as i128))
                    } else {
                        None
                    }
                } else if mag <= i128::MAX as u128 {
                    Some(mag as i128)
                } else {
                    None
                }
            }
        }
    }

    pub fn to_u32_exp(&self) -> Option<u32> {
        match self {
            Self::Small(v) if *v >= 0 => u32::try_from(*v).ok(),
            _ => None,
        }
    }

    /// Parses decimal, `0x`/`0X`, `0b`/`0B`, `0o`/`0O` integer strings (matching JS `BigInt(str)`).
    pub fn from_js_str(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if s.is_empty() {
            return Some(Self::Small(0));
        }
        if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            return Self::from_radix_str(hex, 16, false);
        }
        if let Some(bin) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
            return Self::from_radix_str(bin, 2, false);
        }
        if let Some(oct) = s.strip_prefix("0o").or_else(|| s.strip_prefix("0O")) {
            return Self::from_radix_str(oct, 8, false);
        }
        let (neg, rest) = if let Some(r) = s.strip_prefix('-') {
            (true, r)
        } else if let Some(r) = s.strip_prefix('+') {
            (false, r)
        } else {
            (false, s)
        };
        Self::from_radix_str(rest, 10, neg)
    }

    pub fn from_radix_str(digits: &str, radix: u32, neg: bool) -> Option<Self> {
        if digits.is_empty() {
            return None;
        }
        let mut limbs: Vec<u32> = Vec::new();
        for b in digits.bytes() {
            if b == b'_' {
                continue;
            }
            let d = match b {
                b'0'..=b'9' => u32::from(b - b'0'),
                b'a'..=b'f' => u32::from(b - b'a') + 10,
                b'A'..=b'F' => u32::from(b - b'A') + 10,
                _ => return None,
            };
            if d >= radix {
                return None;
            }
            mul_add_small(&mut limbs, radix, d);
        }
        Some(Self::from_parts(neg, limbs))
    }

    pub fn neg(&self) -> Self {
        match self {
            Self::Small(v) => {
                if let Some(nv) = v.checked_neg() {
                    Self::Small(nv)
                } else {
                    Self::from_i128(-i128::from(*v))
                }
            }
            Self::Big(r) => Self::from_parts(!r.neg, r.limbs.clone()),
        }
    }

    pub fn add(&self, other: &Self) -> Self {
        if let (Self::Small(a), Self::Small(b)) = (self, other) {
            if let Some(sum) = a.checked_add(*b) {
                return Self::Small(sum);
            }
        }
        let (aneg, alimbs) = self.parts();
        let (bneg, blimbs) = other.parts();
        if aneg == bneg {
            Self::from_parts(aneg, add_mag(&alimbs, &blimbs))
        } else {
            match cmp_mag(&alimbs, &blimbs) {
                Ordering::Equal => Self::Small(0),
                Ordering::Greater => Self::from_parts(aneg, sub_mag(&alimbs, &blimbs)),
                Ordering::Less => Self::from_parts(bneg, sub_mag(&blimbs, &alimbs)),
            }
        }
    }

    pub fn sub(&self, other: &Self) -> Self {
        if let (Self::Small(a), Self::Small(b)) = (self, other) {
            if let Some(diff) = a.checked_sub(*b) {
                return Self::Small(diff);
            }
        }
        self.add(&other.neg())
    }

    pub fn mul(&self, other: &Self) -> Self {
        if let (Self::Small(a), Self::Small(b)) = (self, other) {
            if let Some(prod) = a.checked_mul(*b) {
                return Self::Small(prod);
            }
        }
        if self.is_zero() || other.is_zero() {
            return Self::Small(0);
        }
        let (aneg, alimbs) = self.parts();
        let (bneg, blimbs) = other.parts();
        Self::from_parts(aneg ^ bneg, mul_mag(&alimbs, &blimbs))
    }

    pub fn div_rem(&self, other: &Self) -> Option<(Self, Self)> {
        if other.is_zero() {
            return None;
        }
        if let (Self::Small(a), Self::Small(b)) = (self, other) {
            if let (Some(q), Some(r)) = (a.checked_div(*b), a.checked_rem(*b)) {
                return Some((Self::Small(q), Self::Small(r)));
            }
        }
        let (aneg, alimbs) = self.parts();
        let (bneg, blimbs) = other.parts();
        let (q_mag, r_mag) = div_rem_mag(&alimbs, &blimbs);
        Some((
            Self::from_parts(aneg ^ bneg, q_mag),
            Self::from_parts(aneg, r_mag),
        ))
    }

    pub fn div(&self, other: &Self) -> Option<Self> {
        self.div_rem(other).map(|(q, _)| q)
    }

    pub fn rem(&self, other: &Self) -> Option<Self> {
        self.div_rem(other).map(|(_, r)| r)
    }

    pub fn pow(&self, mut exp: u32) -> Self {
        if exp == 0 {
            return Self::Small(1);
        }
        if self.is_zero() {
            return Self::Small(0);
        }
        let mut base = self.clone();
        let mut acc = Self::Small(1);
        while exp > 0 {
            if (exp & 1) == 1 {
                acc = acc.mul(&base);
            }
            exp >>= 1;
            if exp > 0 {
                base = base.mul(&base);
            }
        }
        acc
    }

    pub fn shl(&self, shift: u32) -> Self {
        if self.is_zero() || shift == 0 {
            return self.clone();
        }
        let (neg, limbs) = self.parts();
        let word_shift = (shift / 32) as usize;
        let bit_shift = shift % 32;
        let mut out = vec![0u32; word_shift];
        let mut carry = 0u32;
        for &l in &limbs {
            if bit_shift == 0 {
                out.push(l);
            } else {
                out.push((l << bit_shift) | carry);
                carry = l >> (32 - bit_shift);
            }
        }
        if carry != 0 {
            out.push(carry);
        }
        Self::from_parts(neg, out)
    }

    pub fn shr(&self, shift: u32) -> Self {
        if self.is_zero() || shift == 0 {
            return self.clone();
        }
        let (neg, limbs) = self.parts();
        let word_shift = (shift / 32) as usize;
        let bit_shift = shift % 32;
        if word_shift >= limbs.len() {
            return if neg { Self::Small(-1) } else { Self::Small(0) };
        }
        let mut out = Vec::with_capacity(limbs.len() - word_shift);
        for i in word_shift..limbs.len() {
            let cur = limbs[i] >> bit_shift;
            let next = if bit_shift > 0 && i + 1 < limbs.len() {
                limbs[i + 1] << (32 - bit_shift)
            } else {
                0
            };
            out.push(cur | next);
        }
        let q = Self::from_parts(neg, out);
        if neg {
            // Arithmetic right shift floors toward -infinity if any shifted-out bit was 1.
            let has_lost_bits = (0..word_shift).any(|i| limbs[i] != 0)
                || (bit_shift > 0 && (limbs[word_shift] & ((1u32 << bit_shift) - 1)) != 0);
            if has_lost_bits {
                return q.sub(&Self::Small(1));
            }
        }
        q
    }

    pub fn bitnot(&self) -> Self {
        self.neg().sub(&Self::Small(1))
    }

    pub fn bitand(&self, other: &Self) -> Self {
        if let (Self::Small(a), Self::Small(b)) = (self, other) {
            return Self::Small(a & b);
        }
        let (a_neg, a_tc, b_neg, b_tc) = to_twos_complement_pair(self, other);
        let out_neg = a_neg & b_neg;
        let out_tc: Vec<u32> = a_tc.iter().zip(b_tc.iter()).map(|(x, y)| x & y).collect();
        from_twos_complement(out_neg, out_tc)
    }

    pub fn bitor(&self, other: &Self) -> Self {
        if let (Self::Small(a), Self::Small(b)) = (self, other) {
            return Self::Small(a | b);
        }
        let (a_neg, a_tc, b_neg, b_tc) = to_twos_complement_pair(self, other);
        let out_neg = a_neg | b_neg;
        let out_tc: Vec<u32> = a_tc.iter().zip(b_tc.iter()).map(|(x, y)| x | y).collect();
        from_twos_complement(out_neg, out_tc)
    }

    pub fn bitxor(&self, other: &Self) -> Self {
        if let (Self::Small(a), Self::Small(b)) = (self, other) {
            return Self::Small(a ^ b);
        }
        let (a_neg, a_tc, b_neg, b_tc) = to_twos_complement_pair(self, other);
        let out_neg = a_neg ^ b_neg;
        let out_tc: Vec<u32> = a_tc.iter().zip(b_tc.iter()).map(|(x, y)| x ^ y).collect();
        from_twos_complement(out_neg, out_tc)
    }

    /// Exact comparison `(lt, eq, nan)` between an arbitrary-precision `JsBigInt` and `f64`.
    pub fn cmp_f64(&self, b: f64) -> (bool, bool, bool) {
        if b.is_nan() {
            return (false, false, true);
        }
        if b == f64::INFINITY {
            return (true, false, false);
        }
        if b == f64::NEG_INFINITY {
            return (false, false, false);
        }
        let b_trunc = b.trunc();
        let b_frac = b - b_trunc;
        // Convert exact finite integer part of `b_trunc` from IEEE-754 bits.
        let b_int = f64_trunc_to_bigint(b_trunc);
        match self.cmp(&b_int) {
            Ordering::Less => (true, false, false),
            Ordering::Greater => (false, false, false),
            Ordering::Equal => {
                if b_frac > 0.0 {
                    (true, false, false)
                } else if b_frac < 0.0 {
                    (false, false, false)
                } else {
                    (false, true, false)
                }
            }
        }
    }

    pub fn eq_f64(&self, b: f64) -> bool {
        let (_, eq, nan) = self.cmp_f64(b);
        !nan && eq
    }

    fn parts(&self) -> (bool, Vec<u32>) {
        match self {
            Self::Small(v) => {
                if *v == 0 {
                    (false, Vec::new())
                } else {
                    let neg = *v < 0;
                    let mag = v.unsigned_abs();
                    (neg, u64_to_limbs(mag))
                }
            }
            Self::Big(r) => (r.neg, r.limbs.clone()),
        }
    }

    fn from_parts(neg: bool, mut limbs: Vec<u32>) -> Self {
        trim_limbs(&mut limbs);
        if limbs.is_empty() {
            return Self::Small(0);
        }
        if limbs.len() <= 2 {
            let mag = match limbs.len() {
                1 => u64::from(limbs[0]),
                2 => u64::from(limbs[0]) | (u64::from(limbs[1]) << 32),
                _ => unreachable!(),
            };
            if neg {
                if mag <= i64::MAX as u64 {
                    return Self::Small(-(mag as i64));
                }
                if mag == (i64::MAX as u64) + 1 {
                    return Self::Small(i64::MIN);
                }
            } else if mag <= i64::MAX as u64 {
                return Self::Small(mag as i64);
            }
        }
        Self::Big(Arc::new(BigIntRepr { neg, limbs }))
    }
}

impl Ord for JsBigInt {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Small(a), Self::Small(b)) => a.cmp(b),
            _ => {
                let (aneg, alimbs) = self.parts();
                let (bneg, blimbs) = other.parts();
                match (aneg, bneg) {
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                    (false, false) => cmp_mag(&alimbs, &blimbs),
                    (true, true) => cmp_mag(&blimbs, &alimbs),
                }
            }
        }
    }
}

impl PartialOrd for JsBigInt {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for JsBigInt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Small(v) => write!(f, "{v}"),
            Self::Big(r) => {
                if r.neg {
                    f.write_str("-")?;
                }
                let mut cur = r.limbs.clone();
                let mut chunks: Vec<u32> = Vec::new();
                while !cur.is_empty() {
                    let rem = div_rem_small(&mut cur, 1_000_000_000);
                    chunks.push(rem);
                }
                if let Some((last, rest)) = chunks.split_last() {
                    write!(f, "{last}")?;
                    for c in rest.iter().rev() {
                        write!(f, "{c:09}")?;
                    }
                } else {
                    f.write_str("0")?;
                }
                Ok(())
            }
        }
    }
}

fn trim_limbs(limbs: &mut Vec<u32>) {
    while limbs.last() == Some(&0) {
        limbs.pop();
    }
}

fn u64_to_limbs(v: u64) -> Vec<u32> {
    if v == 0 {
        Vec::new()
    } else if v <= u64::from(u32::MAX) {
        vec![v as u32]
    } else {
        vec![v as u32, (v >> 32) as u32]
    }
}

fn u128_to_limbs(mut v: u128) -> Vec<u32> {
    let mut out = Vec::new();
    while v > 0 {
        out.push(v as u32);
        v >>= 32;
    }
    out
}

fn cmp_mag(a: &[u32], b: &[u32]) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| {
        for (x, y) in a.iter().rev().zip(b.iter().rev()) {
            match x.cmp(y) {
                Ordering::Equal => continue,
                ord => return ord,
            }
        }
        Ordering::Equal
    })
}

fn add_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let n = a.len().max(b.len());
    let mut out = Vec::with_capacity(n + 1);
    let mut carry = 0u64;
    for i in 0..n {
        let av = u64::from(*a.get(i).unwrap_or(&0));
        let bv = u64::from(*b.get(i).unwrap_or(&0));
        let sum = av + bv + carry;
        out.push(sum as u32);
        carry = sum >> 32;
    }
    if carry > 0 {
        out.push(carry as u32);
    }
    out
}

fn sub_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    // Assumes a >= b.
    let mut out = Vec::with_capacity(a.len());
    let mut borrow = 0i64;
    for (i, &av_u) in a.iter().enumerate() {
        let av = i64::from(av_u);
        let bv = i64::from(*b.get(i).unwrap_or(&0));
        let mut diff = av - bv - borrow;
        if diff < 0 {
            diff += 1i64 << 32;
            borrow = 1;
        } else {
            borrow = 0;
        }
        out.push(diff as u32);
    }
    trim_limbs(&mut out);
    out
}

fn mul_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = vec![0u32; a.len() + b.len()];
    for (i, &av) in a.iter().enumerate() {
        let mut carry = 0u64;
        for (j, &bv) in b.iter().enumerate() {
            let prod = u64::from(av) * u64::from(bv) + u64::from(out[i + j]) + carry;
            out[i + j] = prod as u32;
            carry = prod >> 32;
        }
        if carry > 0 {
            out[i + b.len()] = out[i + b.len()].wrapping_add(carry as u32);
        }
    }
    trim_limbs(&mut out);
    out
}

fn mul_add_small(limbs: &mut Vec<u32>, mul: u32, add: u32) {
    let mut carry = u64::from(add);
    for l in limbs.iter_mut() {
        let val = u64::from(*l) * u64::from(mul) + carry;
        *l = val as u32;
        carry = val >> 32;
    }
    if carry > 0 {
        limbs.push(carry as u32);
    }
}

fn div_rem_small(limbs: &mut Vec<u32>, div: u32) -> u32 {
    let mut rem = 0u64;
    let d = u64::from(div);
    for l in limbs.iter_mut().rev() {
        let cur = (rem << 32) | u64::from(*l);
        *l = (cur / d) as u32;
        rem = cur % d;
    }
    trim_limbs(limbs);
    rem as u32
}

fn div_rem_mag(a: &[u32], b: &[u32]) -> (Vec<u32>, Vec<u32>) {
    match cmp_mag(a, b) {
        Ordering::Less => return (Vec::new(), a.to_vec()),
        Ordering::Equal => return (vec![1], Vec::new()),
        Ordering::Greater => {}
    }
    if b.len() == 1 {
        let mut q = a.to_vec();
        let r = div_rem_small(&mut q, b[0]);
        let rem = if r == 0 { Vec::new() } else { vec![r] };
        return (q, rem);
    }
    // Bitwise long division (clean, bug-free, handles arbitrary limb counts).
    let total_bits = (a.len() - 1) * 32 + (32 - a.last().unwrap().leading_zeros() as usize);
    let mut q = vec![0u32; a.len()];
    let mut r: Vec<u32> = Vec::new();
    for bit_idx in (0..total_bits).rev() {
        let word = bit_idx / 32;
        let bit = (a[word] >> (bit_idx % 32)) & 1;
        // r = (r << 1) | bit
        let mut carry = bit;
        for rl in r.iter_mut() {
            let next_carry = *rl >> 31;
            *rl = (*rl << 1) | carry;
            carry = next_carry;
        }
        if carry != 0 {
            r.push(carry);
        }
        if cmp_mag(&r, b) != Ordering::Less {
            r = sub_mag(&r, b);
            q[word] |= 1u32 << (bit_idx % 32);
        }
    }
    trim_limbs(&mut q);
    trim_limbs(&mut r);
    (q, r)
}

fn f64_trunc_to_bigint(x: f64) -> JsBigInt {
    if x == 0.0 {
        return JsBigInt::Small(0);
    }
    let bits = x.to_bits();
    let neg = (bits >> 63) != 0;
    let exp = ((bits >> 52) & 0x7ff) as i32 - 1023;
    let mant = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
    if exp < 0 {
        return JsBigInt::Small(0);
    }
    let base = JsBigInt::from_i128(i128::from(mant));
    let mag = if exp >= 52 {
        base.shl((exp - 52) as u32)
    } else {
        base.shr((52 - exp) as u32)
    };
    if neg {
        mag.neg()
    } else {
        mag
    }
}

fn to_twos_complement(neg: bool, mag: &[u32], len: usize) -> Vec<u32> {
    let mut out = vec![0u32; len];
    for (i, &m) in mag.iter().enumerate() {
        out[i] = m;
    }
    if neg {
        let mut carry = 1u64;
        for x in out.iter_mut() {
            let v = u64::from(!*x) + carry;
            *x = v as u32;
            carry = v >> 32;
        }
    }
    out
}

fn to_twos_complement_pair(a: &JsBigInt, b: &JsBigInt) -> (bool, Vec<u32>, bool, Vec<u32>) {
    let (aneg, amag) = a.parts();
    let (bneg, bmag) = b.parts();
    let len = amag.len().max(bmag.len()) + 1;
    (
        aneg,
        to_twos_complement(aneg, &amag, len),
        bneg,
        to_twos_complement(bneg, &bmag, len),
    )
}

fn from_twos_complement(neg: bool, mut tc: Vec<u32>) -> JsBigInt {
    if neg {
        let mut carry = 1u64;
        for x in tc.iter_mut() {
            let v = u64::from(!*x) + carry;
            *x = v as u32;
            carry = v >> 32;
        }
    }
    JsBigInt::from_parts(neg, tc)
}
