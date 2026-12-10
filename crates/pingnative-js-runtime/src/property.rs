//! Property keys, property attributes and the ordered property table.
//!
//! JavaScript fixes the order in which an object's own keys are enumerated: array-index keys in
//! ascending numeric order, then string keys in insertion order, then symbol keys in insertion
//! order. [`PropertyMap`] stores the three groups separately so that order falls out of the
//! structure rather than being recomputed.

use std::collections::{BTreeMap, HashMap};

use crate::handle::{ObjectId, SymbolId};
use crate::string::JsString;
use crate::value::{ConversionError, JsValue};

/// A property key. Keys that are canonical array indices (`"0"`, `"1"`, …, `"4294967294"`) are
/// always represented as [`PropKey::Index`], so `o[1]` and `o["1"]` are the same key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PropKey {
    Index(u32),
    String(JsString),
    Symbol(SymbolId),
}

impl PropKey {
    /// Largest valid array index (`2^32 - 2`).
    pub const MAX_INDEX: u32 = u32::MAX - 1;

    /// Normalizes a string into a key (canonical array indices become `Index`).
    pub fn from_js_string(s: &JsString) -> PropKey {
        match parse_array_index(s) {
            Some(i) => PropKey::Index(i),
            None => PropKey::String(s.clone()),
        }
    }

    /// Convenience for Rust text.
    pub fn named(text: &str) -> PropKey {
        PropKey::from_js_string(&JsString::new(text))
    }

    /// `ToPropertyKey` for a number (`ToString(x)`, normalized).
    pub fn from_number(x: f64) -> PropKey {
        if x >= 0.0 && x <= f64::from(Self::MAX_INDEX) && x.fract() == 0.0 {
            PropKey::Index(x as u32)
        } else {
            PropKey::from_js_string(&JsString::new(&crate::number::number_to_string(x)))
        }
    }

    /// `ToPropertyKey` for primitives. Objects need `ToPrimitive` and are reported as such.
    pub fn from_value(v: &JsValue) -> Result<PropKey, ConversionError> {
        match v {
            JsValue::Symbol(s) => Ok(PropKey::Symbol(*s)),
            JsValue::Number(n) => Ok(PropKey::from_number(*n)),
            other => Ok(PropKey::from_js_string(&other.to_string_primitive()?)),
        }
    }

    /// The key as a JavaScript value (symbols stay symbols; indices become strings).
    pub fn to_value(&self) -> JsValue {
        match self {
            PropKey::Index(i) => JsValue::String(JsString::new(&i.to_string())),
            PropKey::String(s) => JsValue::String(s.clone()),
            PropKey::Symbol(s) => JsValue::Symbol(*s),
        }
    }

    pub fn is_symbol(&self) -> bool {
        matches!(self, PropKey::Symbol(_))
    }

    pub fn is_length(&self) -> bool {
        matches!(self, PropKey::String(s) if s.as_ascii_str() == Some("length"))
    }

    /// Human-readable form for error messages.
    pub fn display(&self) -> String {
        match self {
            PropKey::Index(i) => i.to_string(),
            PropKey::String(s) => s.to_string_lossy(),
            PropKey::Symbol(s) => format!("Symbol({})", s.0),
        }
    }
}

fn parse_array_index(s: &JsString) -> Option<u32> {
    let text = s.as_ascii_str()?;
    let b = text.as_bytes();
    if b.is_empty() || b.len() > 10 || (b[0] == b'0' && b.len() > 1) {
        return None;
    }
    if !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n: u64 = text.parse().ok()?;
    (n <= u64::from(PropKey::MAX_INDEX)).then_some(n as u32)
}

/// The value half of a property: a data slot or an accessor pair.
#[derive(Clone, Debug)]
pub enum PropertySlot {
    Data {
        value: JsValue,
        writable: bool,
    },
    Accessor {
        get: Option<ObjectId>,
        set: Option<ObjectId>,
    },
}

/// A stored property: its slot plus the `enumerable` and `configurable` attributes.
#[derive(Clone, Debug)]
pub struct Property {
    pub slot: PropertySlot,
    pub enumerable: bool,
    pub configurable: bool,
}

impl Property {
    pub fn data(value: JsValue, writable: bool, enumerable: bool, configurable: bool) -> Self {
        Property {
            slot: PropertySlot::Data { value, writable },
            enumerable,
            configurable,
        }
    }

    pub fn is_accessor(&self) -> bool {
        matches!(self.slot, PropertySlot::Accessor { .. })
    }

    pub fn value(&self) -> Option<&JsValue> {
        match &self.slot {
            PropertySlot::Data { value, .. } => Some(value),
            PropertySlot::Accessor { .. } => None,
        }
    }
}

/// A (possibly partial) property descriptor, as used by `Object.defineProperty`.
///
/// For `get`/`set` the outer `Option` means "field present"; the inner `Option` is the function
/// (`None` meaning `undefined`).
#[derive(Clone, Debug, Default)]
pub struct PropertyDescriptor {
    pub value: Option<JsValue>,
    pub writable: Option<bool>,
    pub get: Option<Option<ObjectId>>,
    pub set: Option<Option<ObjectId>>,
    pub enumerable: Option<bool>,
    pub configurable: Option<bool>,
}

impl PropertyDescriptor {
    /// `{ value, writable: true, enumerable: true, configurable: true }` (CreateDataProperty).
    pub fn data(value: JsValue) -> Self {
        PropertyDescriptor {
            value: Some(value),
            writable: Some(true),
            enumerable: Some(true),
            configurable: Some(true),
            ..Default::default()
        }
    }

    pub fn is_accessor_descriptor(&self) -> bool {
        self.get.is_some() || self.set.is_some()
    }

    pub fn is_data_descriptor(&self) -> bool {
        self.value.is_some() || self.writable.is_some()
    }

    pub fn is_generic_descriptor(&self) -> bool {
        !self.is_accessor_descriptor() && !self.is_data_descriptor()
    }

    pub fn is_empty(&self) -> bool {
        self.is_generic_descriptor() && self.enumerable.is_none() && self.configurable.is_none()
    }

    /// The complete descriptor of an existing property.
    pub fn from_property(p: &Property) -> Self {
        let mut d = PropertyDescriptor {
            enumerable: Some(p.enumerable),
            configurable: Some(p.configurable),
            ..Default::default()
        };
        match &p.slot {
            PropertySlot::Data { value, writable } => {
                d.value = Some(value.clone());
                d.writable = Some(*writable);
            }
            PropertySlot::Accessor { get, set } => {
                d.get = Some(*get);
                d.set = Some(*set);
            }
        }
        d
    }
}

/// Number of named entries above which a hash index is built.
const LOOKUP_THRESHOLD: usize = 8;

/// An object's own properties, with JavaScript key ordering built in.
#[derive(Clone, Debug, Default)]
pub(crate) struct PropertyMap {
    /// Array-index keys, ascending.
    indexed: BTreeMap<u32, Property>,
    /// String and symbol keys in insertion order. `None` marks a deleted entry.
    named: Vec<Option<(PropKey, Property)>>,
    /// Position index, built once `named` grows past [`LOOKUP_THRESHOLD`].
    lookup: Option<HashMap<PropKey, usize>>,
    live_named: usize,
}

impl PropertyMap {
    pub(crate) fn len(&self) -> usize {
        self.indexed.len() + self.live_named
    }

    pub(crate) fn has_indexed(&self) -> bool {
        !self.indexed.is_empty()
    }

    fn named_position(&self, key: &PropKey) -> Option<usize> {
        match &self.lookup {
            Some(map) => map.get(key).copied(),
            None => self
                .named
                .iter()
                .position(|e| matches!(e, Some((k, _)) if k == key)),
        }
    }

    pub(crate) fn get(&self, key: &PropKey) -> Option<&Property> {
        match key {
            PropKey::Index(i) => self.indexed.get(i),
            _ => self
                .named_position(key)
                .and_then(|p| self.named[p].as_ref().map(|(_, prop)| prop)),
        }
    }

    /// Inserts or replaces a property. A replaced property keeps its position in the order.
    pub(crate) fn insert(&mut self, key: PropKey, prop: Property) {
        match key {
            PropKey::Index(i) => {
                self.indexed.insert(i, prop);
            }
            _ => {
                if let Some(p) = self.named_position(&key) {
                    if let Some(entry) = self.named[p].as_mut() {
                        entry.1 = prop;
                    }
                    return;
                }
                self.named.push(Some((key.clone(), prop)));
                self.live_named += 1;
                let pos = self.named.len() - 1;
                match &mut self.lookup {
                    Some(map) => {
                        map.insert(key, pos);
                    }
                    None if self.live_named > LOOKUP_THRESHOLD => self.rebuild_lookup(),
                    None => {}
                }
            }
        }
    }

    /// Removes a property. Re-inserting the key later places it at the end of the order.
    pub(crate) fn remove(&mut self, key: &PropKey) -> Option<Property> {
        match key {
            PropKey::Index(i) => self.indexed.remove(i),
            _ => {
                let p = self.named_position(key)?;
                let (_, prop) = self.named[p].take()?;
                self.live_named -= 1;
                if let Some(map) = &mut self.lookup {
                    map.remove(key);
                }
                let tombstones = self.named.len() - self.live_named;
                if tombstones > 16 && tombstones > self.live_named {
                    self.compact();
                }
                Some(prop)
            }
        }
    }

    fn compact(&mut self) {
        self.named.retain(Option::is_some);
        if self.lookup.is_some() || self.live_named > LOOKUP_THRESHOLD {
            self.rebuild_lookup();
        }
    }

    fn rebuild_lookup(&mut self) {
        self.lookup = Some(
            self.named
                .iter()
                .enumerate()
                .filter_map(|(i, e)| e.as_ref().map(|(k, _)| (k.clone(), i)))
                .collect(),
        );
    }

    /// Own keys in JavaScript order: indices ascending, then strings, then symbols.
    pub(crate) fn ordered_keys(&self) -> Vec<PropKey> {
        let mut keys: Vec<PropKey> = self.indexed.keys().map(|i| PropKey::Index(*i)).collect();
        keys.extend(
            self.named
                .iter()
                .flatten()
                .filter(|(k, _)| !k.is_symbol())
                .map(|(k, _)| k.clone()),
        );
        keys.extend(
            self.named
                .iter()
                .flatten()
                .filter(|(k, _)| k.is_symbol())
                .map(|(k, _)| k.clone()),
        );
        keys
    }

    pub(crate) fn properties(&self) -> impl Iterator<Item = &Property> {
        self.indexed
            .values()
            .chain(self.named.iter().flatten().map(|(_, p)| p))
    }

    /// Accounted heap bytes of this `PropertyMap`, including `Vec` capacity slack, the
    /// `HashMap` lookup table (when present), `BTreeMap` node overhead, and shared string
    /// payloads.
    pub(crate) fn bytes(&self) -> usize {
        let named_cap = self.named.capacity();
        let named_bytes = if named_cap > 0 {
            named_cap * std::mem::size_of::<Option<(PropKey, Property)>>() + 16
        } else {
            0
        };
        let lookup_bytes = self.lookup.as_ref().map_or(0, |m| {
            let cap = m.capacity().max(1);
            cap * (std::mem::size_of::<(PropKey, usize)>() + 1) + 32
        });
        let indexed_bytes = self.indexed.len() * (std::mem::size_of::<(u32, Property)>() + 24);
        let mut string_bytes = 0usize;
        for (k, p) in self.named.iter().flatten() {
            if let PropKey::String(s) = k {
                string_bytes += s.shared_bytes_estimate();
            }
            if let PropertySlot::Data {
                value: JsValue::String(s),
                ..
            } = &p.slot
            {
                string_bytes += s.shared_bytes_estimate();
            }
        }
        for p in self.indexed.values() {
            if let PropertySlot::Data {
                value: JsValue::String(s),
                ..
            } = &p.slot
            {
                string_bytes += s.shared_bytes_estimate();
            }
        }
        named_bytes + lookup_bytes + indexed_bytes + string_bytes
    }

    /// Estimates extra bytes inserting `key`/`prop` would add (for pre-mutation limit checks).
    pub(crate) fn predict_insert_growth(&self, key: &PropKey, prop: &Property) -> usize {
        let val_str = match &prop.slot {
            PropertySlot::Data {
                value: JsValue::String(s),
                ..
            } => s.shared_bytes_estimate(),
            _ => 0,
        };
        match key {
            PropKey::Index(_) => std::mem::size_of::<(u32, Property)>() + 24 + val_str,
            _ => {
                let key_str = match key {
                    PropKey::String(s) => s.shared_bytes_estimate(),
                    _ => 0,
                };
                let mut growth = key_str + val_str;
                let cap = self.named.capacity();
                if self.named.len() == cap {
                    let new_cap = if cap == 0 { 4 } else { cap * 2 };
                    growth += (new_cap - cap) * std::mem::size_of::<Option<(PropKey, Property)>>()
                        + if cap == 0 { 16 } else { 0 };
                }
                if let Some(m) = &self.lookup {
                    if (m.len() + 1) * 8 >= m.capacity() * 7 {
                        let cur = m.capacity().max(1);
                        let next = (cur * 2).max(16);
                        growth += (next - cur) * (std::mem::size_of::<(PropKey, usize)>() + 1) + 32;
                    }
                } else if self.live_named + 1 > LOOKUP_THRESHOLD {
                    growth += 16 * (std::mem::size_of::<(PropKey, usize)>() + 1) + 32;
                }
                growth
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(n: f64) -> Property {
        Property::data(JsValue::Number(n), true, true, true)
    }

    fn key_names(m: &PropertyMap) -> Vec<String> {
        m.ordered_keys().iter().map(PropKey::display).collect()
    }

    #[test]
    fn canonical_array_indices_normalize_and_others_stay_strings() {
        assert_eq!(PropKey::named("0"), PropKey::Index(0));
        assert_eq!(PropKey::named("10"), PropKey::Index(10));
        assert_eq!(PropKey::named("4294967294"), PropKey::Index(4294967294));
        for s in [
            "4294967295",
            "01",
            "-1",
            "1.5",
            "",
            " 1",
            "1e3",
            "0x1",
            "+1",
        ] {
            assert!(
                matches!(PropKey::named(s), PropKey::String(_)),
                "{s:?} must stay a string key"
            );
        }
        assert_eq!(PropKey::from_number(3.0), PropKey::Index(3));
        assert_eq!(PropKey::from_number(-0.0), PropKey::Index(0));
        assert_eq!(PropKey::from_number(1.5), PropKey::named("1.5"));
        assert_eq!(PropKey::from_number(-1.0), PropKey::named("-1"));
        assert_eq!(
            PropKey::from_number(4294967295.0),
            PropKey::named("4294967295")
        );
        assert_eq!(PropKey::from_number(f64::NAN), PropKey::named("NaN"));
    }

    #[test]
    fn keys_enumerate_indices_then_strings_then_symbols() {
        let mut m = PropertyMap::default();
        m.insert(PropKey::named("b"), p(1.0));
        m.insert(PropKey::Symbol(SymbolId(1)), p(2.0));
        m.insert(PropKey::named("10"), p(3.0));
        m.insert(PropKey::named("a"), p(4.0));
        m.insert(PropKey::named("2"), p(5.0));
        m.insert(PropKey::Symbol(SymbolId(0)), p(6.0));
        assert_eq!(
            key_names(&m),
            ["2", "10", "b", "a", "Symbol(1)", "Symbol(0)"]
        );
    }

    #[test]
    fn replacing_keeps_position_and_deleting_then_reinserting_moves_to_the_end() {
        let mut m = PropertyMap::default();
        for k in ["a", "b", "c"] {
            m.insert(PropKey::named(k), p(0.0));
        }
        m.insert(PropKey::named("a"), p(9.0));
        assert_eq!(key_names(&m), ["a", "b", "c"]);
        assert!(m.remove(&PropKey::named("a")).is_some());
        assert!(m.remove(&PropKey::named("a")).is_none());
        m.insert(PropKey::named("a"), p(1.0));
        assert_eq!(key_names(&m), ["b", "c", "a"]);
    }

    #[test]
    fn hash_index_and_compaction_preserve_order_and_lookups() {
        let mut m = PropertyMap::default();
        for i in 0..200 {
            m.insert(PropKey::named(&format!("k{i}")), p(f64::from(i)));
        }
        for i in 0..150 {
            assert!(m.remove(&PropKey::named(&format!("k{i}"))).is_some());
        }
        assert_eq!(m.len(), 50);
        assert_eq!(key_names(&m).first().map(String::as_str), Some("k150"));
        assert_eq!(key_names(&m).last().map(String::as_str), Some("k199"));
        assert!(m.get(&PropKey::named("k199")).is_some());
        assert!(m.get(&PropKey::named("k0")).is_none());
        m.insert(PropKey::named("k0"), p(0.0));
        assert_eq!(key_names(&m).last().map(String::as_str), Some("k0"));
    }

    #[test]
    fn descriptor_classification() {
        let d = PropertyDescriptor::data(JsValue::Undefined);
        assert!(d.is_data_descriptor() && !d.is_accessor_descriptor() && !d.is_empty());
        assert!(PropertyDescriptor::default().is_empty());
        let acc = PropertyDescriptor {
            get: Some(None),
            ..Default::default()
        };
        assert!(acc.is_accessor_descriptor());
    }
}
