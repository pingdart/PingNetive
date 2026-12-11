//! JsString: an immutable string with JavaScript (UTF-16 code unit) semantics.
//!
//! JavaScript strings are sequences of 16-bit code units that may contain unpaired surrogates.
//! `length`, indexing, slicing, searching and ordering all operate on code units, not on Unicode
//! scalar values or UTF-8 bytes. `JsString` preserves those semantics exactly.
//!
//! Internally ASCII-only strings are stored as bytes (code unit index == byte index) and every
//! other string as `u16` units. The representation is **canonical**: a string whose units are all
//! ASCII is always stored in the ASCII form. Equal content therefore implies an equal
//! representation, which makes equality and hashing representation-independent and cheap.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::number::to_integer_or_infinity;

enum Repr {
    /// Every code unit is `< 0x80`.
    Ascii(Box<str>),
    /// At least one code unit is `>= 0x80`.
    Wide(Box<[u16]>),
}

/// Immutable, cheaply clonable JavaScript string. `Send + Sync`.
#[derive(Clone)]
pub struct JsString(Arc<Repr>);

impl JsString {
    pub fn empty() -> Self {
        Self(Arc::new(Repr::Ascii(Box::from(""))))
    }

    /// Builds a string from Rust text. Rust text is always well-formed UTF-8.
    pub fn new(text: &str) -> Self {
        if text.is_ascii() {
            Self(Arc::new(Repr::Ascii(Box::from(text))))
        } else {
            Self(Arc::new(Repr::Wide(text.encode_utf16().collect())))
        }
    }

    /// Builds a string from raw UTF-16 code units, which may include unpaired surrogates.
    pub fn from_code_units(units: &[u16]) -> Self {
        Self::from_unit_vec(units.to_vec())
    }

    pub fn from_unit_vec(units: Vec<u16>) -> Self {
        if units.iter().all(|u| *u < 0x80) {
            let text: String = units.iter().map(|u| *u as u8 as char).collect();
            Self(Arc::new(Repr::Ascii(text.into_boxed_str())))
        } else {
            Self(Arc::new(Repr::Wide(units.into_boxed_slice())))
        }
    }

    /// `String.fromCodePoint` for a single code point. Surrogate code points are allowed (they
    /// become a single unpaired code unit); values above U+10FFFF return `None`.
    pub fn from_code_point(cp: u32) -> Option<Self> {
        if cp > 0x10FFFF {
            return None;
        }
        Some(match char::from_u32(cp) {
            Some(c) => {
                let mut buf = [0u16; 2];
                Self::from_code_units(c.encode_utf16(&mut buf))
            }
            None => Self::from_code_units(&[cp as u16]),
        })
    }

    /// Approximate heap bytes owned by this string's `Arc<Repr>` and backing buffer.
    pub(crate) fn alloc_bytes(&self) -> usize {
        let payload = match &*self.0 {
            Repr::Ascii(s) => s.len(),
            Repr::Wide(w) => w.len() * 2,
        };
        // 16 bytes ArcInner header (strong+weak), Repr wrapper, 16 bytes boxed slice alloc overhead.
        16 + std::mem::size_of::<Repr>() + 16 + payload
    }

    /// Shared-allocation accounting: divides the `Arc` payload by `Arc::strong_count` so
    /// uniquely owned strings charge 100% while N-way shared strings (e.g. repeated property keys)
    /// charge `alloc_bytes / N` without N-fold overcounting.
    pub(crate) fn shared_bytes_estimate(&self) -> usize {
        let count = Arc::strong_count(&self.0).max(1);
        self.alloc_bytes() / count
    }

    /// Length in UTF-16 code units (`String.prototype.length`).
    pub fn len(&self) -> usize {
        match &*self.0 {
            Repr::Ascii(s) => s.len(),
            Repr::Wide(w) => w.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_ascii(&self) -> bool {
        matches!(&*self.0, Repr::Ascii(_))
    }

    /// The contents as `&str` when every code unit is ASCII (no allocation), else `None`.
    pub fn as_ascii_str(&self) -> Option<&str> {
        match &*self.0 {
            Repr::Ascii(s) => Some(s),
            Repr::Wide(_) => None,
        }
    }

    pub fn code_unit_at(&self, index: usize) -> Option<u16> {
        match &*self.0 {
            Repr::Ascii(s) => s.as_bytes().get(index).map(|b| u16::from(*b)),
            Repr::Wide(w) => w.get(index).copied(),
        }
    }

    pub fn code_units(&self) -> CodeUnits<'_> {
        CodeUnits {
            inner: match &*self.0 {
                Repr::Ascii(s) => UnitsInner::Ascii(s.as_bytes().iter()),
                Repr::Wide(w) => UnitsInner::Wide(w.iter()),
            },
        }
    }

    /// Iterates Unicode code points; an unpaired surrogate is yielded as its own value.
    pub fn code_points(&self) -> CodePoints<'_> {
        CodePoints {
            string: self,
            index: 0,
        }
    }

    /// `charCodeAt`: code unit value, or `NaN` when the index is out of range.
    pub fn char_code_at(&self, index: f64) -> f64 {
        match self.checked_index(index) {
            Some(i) => f64::from(self.code_unit_at(i).unwrap_or(0)),
            None => f64::NAN,
        }
    }

    /// `codePointAt`: full code point (combining a valid surrogate pair), or `None` (undefined).
    pub fn code_point_at(&self, index: f64) -> Option<u32> {
        let i = self.checked_index(index)?;
        let first = u32::from(self.code_unit_at(i)?);
        if (0xD800..=0xDBFF).contains(&first) {
            if let Some(second) = self.code_unit_at(i + 1) {
                let second = u32::from(second);
                if (0xDC00..=0xDFFF).contains(&second) {
                    return Some(0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00));
                }
            }
        }
        Some(first)
    }

    /// `charAt`: the one-unit string at `index`, or the empty string when out of range.
    pub fn char_at(&self, index: f64) -> JsString {
        match self.checked_index(index) {
            Some(i) => self.sub(i, i + 1),
            None => JsString::empty(),
        }
    }

    /// `String.prototype.slice`.
    pub fn slice(&self, start: f64, end: Option<f64>) -> JsString {
        let len = self.len() as f64;
        let relative = |v: f64| {
            let i = to_integer_or_infinity(v);
            if i < 0.0 {
                (len + i).max(0.0)
            } else {
                i.min(len)
            }
        };
        let from = relative(start) as usize;
        let to = end.map(relative).unwrap_or(len) as usize;
        if from >= to {
            JsString::empty()
        } else {
            self.sub(from, to)
        }
    }

    /// `String.prototype.substring` (clamps, and swaps arguments when `start > end`).
    pub fn substring(&self, start: f64, end: Option<f64>) -> JsString {
        let len = self.len() as f64;
        let clamp = |v: f64| to_integer_or_infinity(v).clamp(0.0, len) as usize;
        let a = clamp(start);
        let b = end.map(clamp).unwrap_or(self.len());
        let (from, to) = if a <= b { (a, b) } else { (b, a) };
        self.sub(from, to)
    }

    pub fn concat(&self, other: &JsString) -> JsString {
        match (&*self.0, &*other.0) {
            (Repr::Ascii(a), Repr::Ascii(b)) => {
                let mut s = String::with_capacity(a.len() + b.len());
                s.push_str(a);
                s.push_str(b);
                Self(Arc::new(Repr::Ascii(s.into_boxed_str())))
            }
            _ => {
                let mut units = Vec::with_capacity(self.len() + other.len());
                units.extend(self.code_units());
                units.extend(other.code_units());
                Self::from_unit_vec(units)
            }
        }
    }

    /// `indexOf(search, fromIndex)`.
    pub fn index_of(&self, search: &JsString, from: f64) -> Option<usize> {
        let len = self.len();
        let start = to_integer_or_infinity(from).clamp(0.0, len as f64) as usize;
        let slen = search.len();
        if slen == 0 {
            return Some(start);
        }
        if slen > len {
            return None;
        }
        (start..=len - slen).find(|&i| self.matches_at(i, search))
    }

    /// `lastIndexOf(search, fromIndex)`; a `NaN` position means "search from the end".
    pub fn last_index_of(&self, search: &JsString, from: f64) -> Option<usize> {
        let len = self.len();
        let slen = search.len();
        if slen > len {
            return None;
        }
        let pos = if from.is_nan() {
            f64::INFINITY
        } else {
            to_integer_or_infinity(from)
        };
        let start = pos.clamp(0.0, len as f64) as usize;
        let last_start = start.min(len - slen);
        (0..=last_start).rev().find(|&i| self.matches_at(i, search))
    }

    pub fn includes(&self, search: &JsString, from: f64) -> bool {
        self.index_of(search, from).is_some()
    }

    pub fn starts_with(&self, search: &JsString, position: f64) -> bool {
        let start = to_integer_or_infinity(position).clamp(0.0, self.len() as f64) as usize;
        start + search.len() <= self.len() && self.matches_at(start, search)
    }

    pub fn ends_with(&self, search: &JsString, end_position: Option<f64>) -> bool {
        let len = self.len();
        let end = end_position
            .map(|p| to_integer_or_infinity(p).clamp(0.0, len as f64) as usize)
            .unwrap_or(len);
        match end.checked_sub(search.len()) {
            Some(start) => self.matches_at(start, search),
            None => false,
        }
    }

    /// `String.prototype.split(separator, limit)` for a string (non-regexp) separator.
    ///
    /// An empty separator splits into individual UTF-16 code units, matching the
    /// specification (surrogate pairs therefore produce two entries).
    pub fn split(&self, separator: &JsString, limit: f64) -> Vec<JsString> {
        let max = if limit.is_nan() {
            0
        } else {
            to_integer_or_infinity(limit).clamp(0.0, u32::MAX as f64) as usize
        };
        if max == 0 {
            return Vec::new();
        }
        if separator.is_empty() {
            let mut out = Vec::new();
            for i in 0..self.len() {
                if out.len() >= max {
                    break;
                }
                out.push(self.sub(i, i + 1));
            }
            return out;
        }
        let len = self.len();
        let slen = separator.len();
        let mut out = Vec::new();
        let mut pos = 0usize;
        let mut last = 0usize;
        while pos + slen <= len {
            if self.matches_at(pos, separator) {
                if out.len() + 1 >= max {
                    out.push(self.sub(last, pos));
                    return out;
                }
                out.push(self.sub(last, pos));
                pos += slen;
                last = pos;
            } else {
                pos += 1;
            }
        }
        if out.len() < max {
            out.push(self.sub(last, len));
        }
        out
    }

    /// `String.prototype.replace(search, replacement)` for a string search and
    /// string replacement (first occurrence only).
    pub fn replace_first(&self, search: &JsString, replacement: &JsString) -> JsString {
        match self.index_of(search, 0.0) {
            Some(pos) => {
                let mut units: Vec<u16> = self.code_units().take(pos).collect();
                units.extend(replacement.code_units());
                units.extend(self.code_units().skip(pos + search.len()));
                JsString::from_unit_vec(units)
            }
            None => self.clone(),
        }
    }

    pub fn trim(&self) -> JsString {
        self.trim_with(true, true)
    }

    pub fn trim_start(&self) -> JsString {
        self.trim_with(true, false)
    }

    pub fn trim_end(&self) -> JsString {
        self.trim_with(false, true)
    }

    /// True when the string contains no unpaired surrogate (`String.prototype.isWellFormed`).
    pub fn is_well_formed(&self) -> bool {
        match &*self.0 {
            Repr::Ascii(_) => true,
            Repr::Wide(w) => String::from_utf16(w).is_ok(),
        }
    }

    /// Converts to a Rust `String`, replacing each unpaired surrogate with U+FFFD.
    pub fn to_string_lossy(&self) -> String {
        match &*self.0 {
            Repr::Ascii(s) => s.to_string(),
            Repr::Wide(w) => String::from_utf16_lossy(w),
        }
    }

    /// Converts to a Rust `String`, or `None` if the string is not well-formed UTF-16.
    pub fn to_utf8_strict(&self) -> Option<String> {
        match &*self.0 {
            Repr::Ascii(s) => Some(s.to_string()),
            Repr::Wide(w) => String::from_utf16(w).ok(),
        }
    }

    fn checked_index(&self, index: f64) -> Option<usize> {
        let pos = to_integer_or_infinity(index);
        if pos < 0.0 || pos >= self.len() as f64 {
            None
        } else {
            Some(pos as usize)
        }
    }

    fn sub(&self, from: usize, to: usize) -> JsString {
        match &*self.0 {
            Repr::Ascii(s) => Self(Arc::new(Repr::Ascii(Box::from(&s[from..to])))),
            Repr::Wide(w) => Self::from_code_units(&w[from..to]),
        }
    }

    fn matches_at(&self, start: usize, search: &JsString) -> bool {
        let slen = search.len();
        if start + slen > self.len() {
            return false;
        }
        (0..slen).all(|k| self.code_unit_at(start + k) == search.code_unit_at(k))
    }

    fn trim_with(&self, start: bool, end: bool) -> JsString {
        let len = self.len();
        let mut from = 0;
        let mut to = len;
        if start {
            while from < to && is_js_whitespace(self.code_unit_at(from).unwrap_or(0)) {
                from += 1;
            }
        }
        if end {
            while to > from && is_js_whitespace(self.code_unit_at(to - 1).unwrap_or(0)) {
                to -= 1;
            }
        }
        if from == 0 && to == len {
            self.clone()
        } else {
            self.sub(from, to)
        }
    }
}

/// ECMAScript `WhiteSpace` and `LineTerminator` code units (used by `trim` and `StringToNumber`).
pub fn is_js_whitespace(unit: u16) -> bool {
    matches!(
        unit,
        0x0009..=0x000D
            | 0x0020
            | 0x00A0
            | 0x1680
            | 0x2000..=0x200A
            | 0x2028
            | 0x2029
            | 0x202F
            | 0x205F
            | 0x3000
            | 0xFEFF
    )
}

enum UnitsInner<'a> {
    Ascii(std::slice::Iter<'a, u8>),
    Wide(std::slice::Iter<'a, u16>),
}

/// Iterator over UTF-16 code units.
pub struct CodeUnits<'a> {
    inner: UnitsInner<'a>,
}

impl Iterator for CodeUnits<'_> {
    type Item = u16;

    fn next(&mut self) -> Option<u16> {
        match &mut self.inner {
            UnitsInner::Ascii(it) => it.next().map(|b| u16::from(*b)),
            UnitsInner::Wide(it) => it.next().copied(),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match &self.inner {
            UnitsInner::Ascii(it) => it.size_hint(),
            UnitsInner::Wide(it) => it.size_hint(),
        }
    }
}

impl DoubleEndedIterator for CodeUnits<'_> {
    fn next_back(&mut self) -> Option<u16> {
        match &mut self.inner {
            UnitsInner::Ascii(it) => it.next_back().map(|b| u16::from(*b)),
            UnitsInner::Wide(it) => it.next_back().copied(),
        }
    }
}

impl ExactSizeIterator for CodeUnits<'_> {}

/// Iterator over code points (unpaired surrogates are yielded as themselves).
pub struct CodePoints<'a> {
    string: &'a JsString,
    index: usize,
}

impl Iterator for CodePoints<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        let cp = self.string.code_point_at(self.index as f64)?;
        self.index += if cp > 0xFFFF { 2 } else { 1 };
        Some(cp)
    }
}

impl PartialEq for JsString {
    fn eq(&self, other: &Self) -> bool {
        if Arc::ptr_eq(&self.0, &other.0) {
            return true;
        }
        // Canonical representation: equal content implies equal representation.
        match (&*self.0, &*other.0) {
            (Repr::Ascii(a), Repr::Ascii(b)) => a == b,
            (Repr::Wide(a), Repr::Wide(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for JsString {}

impl Hash for JsString {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match &*self.0 {
            Repr::Ascii(s) => state.write(s.as_bytes()),
            Repr::Wide(w) => {
                for u in w.iter() {
                    state.write_u16(*u);
                }
            }
        }
    }
}

impl Ord for JsString {
    /// Lexicographic order by UTF-16 code unit, as the JavaScript `<` operator on strings.
    /// This differs from Rust's UTF-8 byte order for code points above U+FFFF.
    fn cmp(&self, other: &Self) -> Ordering {
        match (&*self.0, &*other.0) {
            (Repr::Ascii(a), Repr::Ascii(b)) => a.as_bytes().cmp(b.as_bytes()),
            (Repr::Wide(a), Repr::Wide(b)) => a.cmp(b),
            _ => self.code_units().cmp(other.code_units()),
        }
    }
}

impl PartialOrd for JsString {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl From<&str> for JsString {
    fn from(text: &str) -> Self {
        JsString::new(text)
    }
}

impl fmt::Display for JsString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_string_lossy())
    }
}

impl fmt::Debug for JsString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("\"")?;
        for cp in self.code_points() {
            match char::from_u32(cp) {
                Some(c) => write!(f, "{}", c.escape_debug())?,
                None => write!(f, "\\u{cp:04X}")?,
            }
        }
        f.write_str("\"")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(s: &JsString) -> Vec<u16> {
        s.code_units().collect()
    }

    #[test]
    fn length_counts_utf16_code_units() {
        assert_eq!(JsString::new("😀").len(), 2);
        assert_eq!(JsString::new("héllo").len(), 5);
        assert_eq!(JsString::new("తెలుగు").len(), 6);
        assert_eq!(JsString::new("abc").len(), 3);
    }

    #[test]
    fn representation_is_canonical_so_equal_content_is_equal() {
        let from_units = JsString::from_code_units(&[0x61, 0x62]);
        let from_text = JsString::new("ab");
        assert!(from_units.is_ascii());
        assert_eq!(from_units, from_text);

        let sliced = JsString::new("é-ab").slice(2.0, None);
        assert!(
            sliced.is_ascii(),
            "slice of wide text with ASCII content re-canonicalizes"
        );
        assert_eq!(sliced, from_text);

        use std::collections::hash_map::DefaultHasher;
        let hash = |s: &JsString| {
            let mut h = DefaultHasher::new();
            s.hash(&mut h);
            h.finish()
        };
        assert_eq!(hash(&sliced), hash(&from_text));
    }

    #[test]
    fn char_code_and_code_point_follow_surrogate_pairs() {
        let s = JsString::new("😀");
        assert_eq!(s.char_code_at(0.0), 55357.0);
        assert_eq!(s.char_code_at(1.0), 56832.0);
        assert!(s.char_code_at(2.0).is_nan());
        assert!(s.char_code_at(-1.0).is_nan());
        assert_eq!(s.code_point_at(0.0), Some(0x1F600));
        assert_eq!(
            s.code_point_at(1.0),
            Some(56832),
            "index inside the pair yields the trail unit"
        );
        assert_eq!(s.code_point_at(2.0), None);
    }

    #[test]
    fn unpaired_surrogates_are_preserved_not_replaced() {
        let lone = JsString::from_code_units(&[0xD83D]);
        assert_eq!(lone.len(), 1);
        assert!(!lone.is_well_formed());
        assert_eq!(units(&lone), vec![0xD83D]);
        assert_eq!(lone.to_utf8_strict(), None);
        assert_eq!(lone.to_string_lossy(), "\u{FFFD}");
        assert_eq!(lone.code_point_at(0.0), Some(0xD83D));
        // A high surrogate followed later by a low surrogate becomes a valid pair when joined.
        let joined = lone.concat(&JsString::from_code_units(&[0xDE00]));
        assert!(joined.is_well_formed());
        assert_eq!(joined.code_point_at(0.0), Some(0x1F600));
    }

    #[test]
    fn slicing_a_pair_in_half_keeps_the_lone_unit() {
        let s = JsString::new("a😀b");
        assert_eq!(s.slice(1.0, Some(2.0)).len(), 1);
        assert_eq!(units(&s.slice(1.0, Some(2.0))), vec![0xD83D]);
        assert_eq!(s.slice(1.0, Some(3.0)), JsString::new("😀"));
    }

    #[test]
    fn slice_and_substring_argument_semantics() {
        let s = JsString::new("abcdef");
        assert_eq!(s.slice(-3.0, None), JsString::new("def"));
        assert_eq!(s.slice(1.0, Some(-1.0)), JsString::new("bcde"));
        assert_eq!(s.slice(4.0, Some(2.0)), JsString::empty());
        assert_eq!(s.slice(f64::NAN, Some(2.0)), JsString::new("ab"));
        assert_eq!(s.slice(0.0, Some(f64::INFINITY)), s);
        assert_eq!(
            s.substring(4.0, Some(2.0)),
            JsString::new("cd"),
            "substring swaps"
        );
        assert_eq!(
            s.substring(-5.0, Some(2.0)),
            JsString::new("ab"),
            "substring clamps negatives to 0"
        );
        assert_eq!(s.substring(2.0, None), JsString::new("cdef"));
    }

    #[test]
    fn searching_uses_code_unit_indices() {
        let s = JsString::new("a😀b😀");
        let emoji = JsString::new("😀");
        assert_eq!(s.index_of(&JsString::new("b"), 0.0), Some(3));
        assert_eq!(s.index_of(&emoji, 0.0), Some(1));
        assert_eq!(s.index_of(&emoji, 2.0), Some(4));
        assert_eq!(s.last_index_of(&emoji, f64::NAN), Some(4));
        assert_eq!(s.last_index_of(&emoji, 3.0), Some(1));
        assert_eq!(
            s.index_of(&JsString::empty(), 100.0),
            Some(6),
            "empty search clamps to length"
        );
        assert_eq!(s.index_of(&JsString::new("zz"), 0.0), None);
        assert!(s.starts_with(&JsString::new("a"), 0.0));
        assert!(s.starts_with(&emoji, 1.0));
        assert!(s.ends_with(&emoji, None));
        assert!(s.ends_with(&JsString::new("b"), Some(4.0)));
        assert!(!s.ends_with(&JsString::new("b"), Some(2.0)));
        assert!(s.includes(&JsString::new("b😀"), 0.0));
    }

    #[test]
    fn ordering_is_by_code_unit_not_utf8_bytes() {
        // U+FFFF is a single unit 0xFFFF; U+1F600 is the pair D83D DE00. By code unit the pair
        // sorts first (0xD83D < 0xFFFF); by UTF-8 bytes it would sort last.
        let bmp = JsString::new("\u{FFFF}");
        let astral = JsString::new("😀");
        assert_eq!(astral.cmp(&bmp), Ordering::Less);
        assert!(
            "\u{FFFF}".as_bytes() < "😀".as_bytes(),
            "Rust byte order disagrees, by design"
        );
        assert_eq!(JsString::new("a").cmp(&JsString::new("ab")), Ordering::Less);
        assert_eq!(
            JsString::new("b").cmp(&JsString::new("ab")),
            Ordering::Greater
        );
        assert_eq!(
            JsString::new("é").cmp(&JsString::new("z")),
            Ordering::Greater
        );
    }

    #[test]
    fn trim_uses_the_ecmascript_whitespace_set() {
        let s = JsString::from_code_units(&[0x09, 0x0A, 0xA0, 0x78, 0x3000, 0x2028, 0xFEFF]);
        assert_eq!(s.trim(), JsString::new("x"));
        assert_eq!(s.trim_start().len(), 4);
        assert_eq!(s.trim_end().len(), 4);
        assert_eq!(
            JsString::new("\u{200B}x").trim().len(),
            2,
            "zero-width space is not whitespace"
        );
    }

    #[test]
    fn from_code_point_and_code_point_iteration() {
        assert_eq!(
            JsString::from_code_point(0x1F600),
            Some(JsString::new("😀"))
        );
        assert_eq!(
            units(&JsString::from_code_point(0xD800).unwrap()),
            vec![0xD800]
        );
        assert_eq!(JsString::from_code_point(0x110000), None);
        let s = JsString::from_code_units(&[0x61, 0xD83D, 0xDE00, 0xDE00]);
        assert_eq!(
            s.code_points().collect::<Vec<_>>(),
            vec![0x61, 0x1F600, 0xDE00]
        );
    }

    #[test]
    fn debug_escapes_unpaired_surrogates() {
        let s = JsString::from_code_units(&[0x61, 0xD83D]);
        assert_eq!(format!("{s:?}"), "\"a\\uD83D\"");
    }

    #[test]
    fn split_follows_string_prototype_semantics() {
        let s = JsString::new("a,b,c");
        let sep = JsString::new(",");
        let parts = |v: Vec<JsString>| {
            v.into_iter()
                .map(|s| s.to_string_lossy())
                .collect::<Vec<_>>()
        };
        assert_eq!(parts(s.split(&sep, u32::MAX as f64)), ["a", "b", "c"]);
        assert_eq!(parts(s.split(&sep, 2.0)), ["a", "b"]);
        assert_eq!(parts(s.split(&sep, 1.0)), ["a"]);
        assert_eq!(parts(s.split(&sep, 0.0)), Vec::<String>::new());
        assert_eq!(
            parts(JsString::new("abc").split(&JsString::empty(), u32::MAX as f64)),
            ["a", "b", "c"]
        );
        assert_eq!(
            parts(JsString::new("abc").split(&JsString::new("-"), 10.0)),
            ["abc"]
        );
        assert_eq!(parts(JsString::new(",a,").split(&sep, 10.0)), ["", "a", ""]);
    }

    #[test]
    fn replace_first_replaces_only_the_first_match() {
        let s = JsString::new("foo bar foo");
        assert_eq!(
            s.replace_first(&JsString::new("foo"), &JsString::new("baz")),
            JsString::new("baz bar foo")
        );
        assert_eq!(
            s.replace_first(&JsString::new("missing"), &JsString::new("x")),
            s
        );
        assert_eq!(
            JsString::new("abc").replace_first(&JsString::empty(), &JsString::new("X")),
            JsString::new("Xabc")
        );
    }

    #[test]
    fn handle_is_pointer_sized_and_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<JsString>();
        assert_eq!(
            std::mem::size_of::<JsString>(),
            std::mem::size_of::<usize>()
        );
    }
}
