//! Native JavaScript collections (`Map`, `Set`, `WeakMap`, `WeakSet`) and iteration runtime.
//!
//! * `Map` and `Set` use `SameValueZero` equality (`NaN` matches `NaN`, `-0` matches `+0`, and
//!   objects compare by `ObjectId` identity without stringification) and preserve insertion order,
//!   including live mutation during iteration.
//! * `WeakMap` and `WeakSet` require object keys/values (`JsValue::Object`); non-registered
//!   `Symbol` weak keys are currently unsupported and rejected with `TypeError`. Weak entries
//!   are integrated with the M3/M4 tracing GC using ephemeron fixed-point marking (`WeakMap`) and
//!   weak-reference pruning (`WeakMap` and `WeakSet`).
//! * Modern ES2025 `Set` combinators (`union`, `intersection`, `difference`,
//!   `symmetricDifference`, `isSubsetOf`, `isSupersetOf`, `isDisjointFrom`) are not implemented
//!   and report `Abrupt::Unsupported` explicitly if queried.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use crate::error::{Abrupt, JsResult};
use crate::handle::ObjectId;
use crate::number::canonical_key_bits;
use crate::object::{HeapObject, ObjectKind};
use crate::property::PropKey;
use crate::realm::Realm;
use crate::string::JsString;
use crate::trace::Trace;
use crate::value::JsValue;

/// Key wrapper implementing ECMA-262 `SameValueZero` equality and hashing.
#[derive(Clone, Debug)]
pub(crate) struct CollectionKey(pub(crate) JsValue);

impl PartialEq for CollectionKey {
    fn eq(&self, other: &Self) -> bool {
        crate::equality::same_value_zero(&self.0, &other.0)
    }
}

impl Eq for CollectionKey {}

impl Hash for CollectionKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match &self.0 {
            JsValue::Undefined => 0u8.hash(state),
            JsValue::Null => 1u8.hash(state),
            JsValue::Bool(b) => {
                2u8.hash(state);
                b.hash(state);
            }
            JsValue::Number(n) => {
                3u8.hash(state);
                canonical_key_bits(*n).hash(state);
            }
            JsValue::String(s) => {
                4u8.hash(state);
                s.hash(state);
            }
            JsValue::BigInt(n) => {
                7u8.hash(state);
                n.hash(state);
            }
            JsValue::Symbol(s) => {
                5u8.hash(state);
                s.0.hash(state);
            }
            JsValue::Object(id) => {
                6u8.hash(state);
                id.hash(state);
            }
        }
    }
}

fn normalize_zero(mut v: JsValue) -> JsValue {
    if let JsValue::Number(ref mut n) = v {
        if *n == 0.0 {
            *n = 0.0;
        }
    }
    v
}

fn val_str_bytes(v: &JsValue) -> usize {
    match v {
        JsValue::String(s) => s.shared_bytes_estimate(),
        _ => 0,
    }
}

/// Backing storage for JavaScript `Map`.
#[derive(Clone, Debug, Default)]
pub struct MapData {
    entries: Vec<Option<(JsValue, JsValue)>>,
    index: HashMap<CollectionKey, usize>,
    live: usize,
    string_bytes: usize,
    pub(crate) active_iterators: u32,
}

impl MapData {
    pub fn len(&self) -> usize {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    pub fn get(&self, key: &JsValue) -> Option<&JsValue> {
        let pos = self.index.get(&CollectionKey(key.clone())).copied()?;
        self.entries[pos].as_ref().map(|(_, v)| v)
    }

    pub fn has(&self, key: &JsValue) -> bool {
        self.index.contains_key(&CollectionKey(key.clone()))
    }

    pub(crate) fn set(&mut self, key: JsValue, value: JsValue) {
        let key = normalize_zero(key);
        let ck = CollectionKey(key.clone());
        if let Some(&pos) = self.index.get(&ck) {
            if let Some(entry) = self.entries[pos].as_mut() {
                self.string_bytes = self
                    .string_bytes
                    .saturating_sub(val_str_bytes(&entry.1))
                    .saturating_add(val_str_bytes(&value));
                entry.1 = value;
            }
            return;
        }
        self.string_bytes = self
            .string_bytes
            .saturating_add(val_str_bytes(&key))
            .saturating_add(val_str_bytes(&value));
        let pos = self.entries.len();
        self.entries.push(Some((key, value)));
        self.index.insert(ck, pos);
        self.live += 1;
    }

    pub(crate) fn delete(&mut self, key: &JsValue) -> bool {
        let Some(pos) = self.index.remove(&CollectionKey(key.clone())) else {
            return false;
        };
        if let Some((k, v)) = self.entries[pos].take() {
            self.string_bytes = self
                .string_bytes
                .saturating_sub(val_str_bytes(&k) + val_str_bytes(&v));
        }
        self.live -= 1;
        let tombstones = self.entries.len() - self.live;
        if self.active_iterators == 0 && tombstones > 16 && tombstones > self.live {
            self.compact();
        }
        true
    }

    pub(crate) fn clear(&mut self) {
        self.index.clear();
        self.live = 0;
        self.string_bytes = 0;
        if self.active_iterators == 0 {
            self.entries.clear();
        } else {
            self.entries.fill(None);
        }
    }

    fn compact(&mut self) {
        self.entries.retain(Option::is_some);
        self.index.clear();
        for (i, slot) in self.entries.iter().enumerate() {
            if let Some((k, _)) = slot {
                self.index.insert(CollectionKey(k.clone()), i);
            }
        }
    }

    pub(crate) fn bytes(&self) -> usize {
        let vec_b = if self.entries.capacity() > 0 {
            self.entries.capacity() * std::mem::size_of::<Option<(JsValue, JsValue)>>() + 16
        } else {
            0
        };
        let map_b = if self.index.capacity() > 0 {
            self.index.capacity() * (std::mem::size_of::<(CollectionKey, usize)>() + 1) + 32
        } else {
            0
        };
        vec_b + map_b + self.string_bytes
    }

    pub(crate) fn predict_set_growth(&self, key: &JsValue, value: &JsValue) -> usize {
        let val_str = match value {
            JsValue::String(s) => s.shared_bytes_estimate(),
            _ => 0,
        };
        if self.has(key) {
            return val_str;
        }
        let key_str = match key {
            JsValue::String(s) => s.shared_bytes_estimate(),
            _ => 0,
        };
        let mut growth = key_str + val_str;
        let cap = self.entries.capacity();
        if self.entries.len() == cap {
            let next = if cap == 0 { 4 } else { cap * 2 };
            growth += (next - cap) * std::mem::size_of::<Option<(JsValue, JsValue)>>()
                + if cap == 0 { 16 } else { 0 };
        }
        let mcap = self.index.capacity();
        if (self.index.len() + 1) * 8 >= mcap * 7 {
            let next = if mcap == 0 { 14 } else { mcap * 2 };
            growth += (next - mcap) * (std::mem::size_of::<(CollectionKey, usize)>() + 1)
                + if mcap == 0 { 32 } else { 0 };
        }
        growth
    }
}

impl Trace for MapData {
    fn trace(&self, visitor: &mut dyn FnMut(ObjectId)) {
        for (k, v) in self.entries.iter().flatten() {
            k.trace(visitor);
            v.trace(visitor);
        }
    }
}

/// Backing storage for JavaScript `Set`.
#[derive(Clone, Debug, Default)]
pub struct SetData {
    entries: Vec<Option<JsValue>>,
    index: HashMap<CollectionKey, usize>,
    live: usize,
    string_bytes: usize,
    pub(crate) active_iterators: u32,
}

impl SetData {
    pub fn len(&self) -> usize {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    pub fn has(&self, value: &JsValue) -> bool {
        self.index.contains_key(&CollectionKey(value.clone()))
    }

    pub(crate) fn add(&mut self, value: JsValue) {
        let value = normalize_zero(value);
        let ck = CollectionKey(value.clone());
        if self.index.contains_key(&ck) {
            return;
        }
        self.string_bytes = self.string_bytes.saturating_add(val_str_bytes(&value));
        let pos = self.entries.len();
        self.entries.push(Some(value));
        self.index.insert(ck, pos);
        self.live += 1;
    }

    pub(crate) fn delete(&mut self, value: &JsValue) -> bool {
        let Some(pos) = self.index.remove(&CollectionKey(value.clone())) else {
            return false;
        };
        if let Some(v) = self.entries[pos].take() {
            self.string_bytes = self.string_bytes.saturating_sub(val_str_bytes(&v));
        }
        self.live -= 1;
        let tombstones = self.entries.len() - self.live;
        if self.active_iterators == 0 && tombstones > 16 && tombstones > self.live {
            self.compact();
        }
        true
    }

    pub(crate) fn clear(&mut self) {
        self.index.clear();
        self.live = 0;
        self.string_bytes = 0;
        if self.active_iterators == 0 {
            self.entries.clear();
        } else {
            self.entries.fill(None);
        }
    }

    fn compact(&mut self) {
        self.entries.retain(Option::is_some);
        self.index.clear();
        for (i, slot) in self.entries.iter().enumerate() {
            if let Some(v) = slot {
                self.index.insert(CollectionKey(v.clone()), i);
            }
        }
    }

    pub(crate) fn bytes(&self) -> usize {
        let vec_b = if self.entries.capacity() > 0 {
            self.entries.capacity() * std::mem::size_of::<Option<JsValue>>() + 16
        } else {
            0
        };
        let map_b = if self.index.capacity() > 0 {
            self.index.capacity() * (std::mem::size_of::<(CollectionKey, usize)>() + 1) + 32
        } else {
            0
        };
        vec_b + map_b + self.string_bytes
    }

    pub(crate) fn predict_add_growth(&self, value: &JsValue) -> usize {
        if self.has(value) {
            return 0;
        }
        let mut growth = match value {
            JsValue::String(s) => s.shared_bytes_estimate(),
            _ => 0,
        };
        let cap = self.entries.capacity();
        if self.entries.len() == cap {
            let next = if cap == 0 { 4 } else { cap * 2 };
            growth += (next - cap) * std::mem::size_of::<Option<JsValue>>()
                + if cap == 0 { 16 } else { 0 };
        }
        let mcap = self.index.capacity();
        if (self.index.len() + 1) * 8 >= mcap * 7 {
            let next = if mcap == 0 { 14 } else { mcap * 2 };
            growth += (next - mcap) * (std::mem::size_of::<(CollectionKey, usize)>() + 1)
                + if mcap == 0 { 32 } else { 0 };
        }
        growth
    }
}

impl Trace for SetData {
    fn trace(&self, visitor: &mut dyn FnMut(ObjectId)) {
        for v in self.entries.iter().flatten() {
            v.trace(visitor);
        }
    }
}

/// Backing storage for JavaScript `WeakMap` (ephemeron semantics; keys are weak).
#[derive(Clone, Debug, Default)]
pub struct WeakMapData {
    pub(crate) entries: HashMap<ObjectId, JsValue>,
    pub(crate) string_bytes: usize,
}

impl WeakMapData {
    pub(crate) fn len_for_gc(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn bytes(&self) -> usize {
        let map_b = if self.entries.capacity() > 0 {
            self.entries.capacity() * (std::mem::size_of::<(ObjectId, JsValue)>() + 1) + 32
        } else {
            0
        };
        map_b + self.string_bytes
    }

    pub(crate) fn insert_entry(&mut self, key: ObjectId, value: JsValue) {
        self.string_bytes = self.string_bytes.saturating_add(val_str_bytes(&value));
        if let Some(prev) = self.entries.insert(key, value) {
            self.string_bytes = self.string_bytes.saturating_sub(val_str_bytes(&prev));
        }
    }

    pub(crate) fn remove_entry(&mut self, key: ObjectId) -> bool {
        if let Some(prev) = self.entries.remove(&key) {
            self.string_bytes = self.string_bytes.saturating_sub(val_str_bytes(&prev));
            true
        } else {
            false
        }
    }

    pub(crate) fn predict_set_growth(&self, key: ObjectId, value: &JsValue) -> usize {
        let val_str = match value {
            JsValue::String(s) => s.shared_bytes_estimate(),
            _ => 0,
        };
        if self.entries.contains_key(&key) {
            return val_str;
        }
        let mut growth = val_str;
        let mcap = self.entries.capacity();
        if (self.entries.len() + 1) * 8 >= mcap * 7 {
            let next = if mcap == 0 { 14 } else { mcap * 2 };
            growth += (next - mcap) * (std::mem::size_of::<(ObjectId, JsValue)>() + 1)
                + if mcap == 0 { 32 } else { 0 };
        }
        growth
    }
}

/// Backing storage for JavaScript `WeakSet` (weak object references).
#[derive(Clone, Debug, Default)]
pub struct WeakSetData {
    pub(crate) entries: HashSet<ObjectId>,
}

impl WeakSetData {
    pub(crate) fn len_for_gc(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn bytes(&self) -> usize {
        if self.entries.capacity() > 0 {
            self.entries.capacity() * (std::mem::size_of::<ObjectId>() + 1) + 32
        } else {
            0
        }
    }

    pub(crate) fn predict_add_growth(&self, value: ObjectId) -> usize {
        if self.entries.contains(&value) {
            return 0;
        }
        let mcap = self.entries.capacity();
        if (self.entries.len() + 1) * 8 >= mcap * 7 {
            let next = if mcap == 0 { 14 } else { mcap * 2 };
            (next - mcap) * (std::mem::size_of::<ObjectId>() + 1) + if mcap == 0 { 32 } else { 0 }
        } else {
            0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IteratorKind {
    MapKeys,
    MapValues,
    MapEntries,
    SetValues,
    SetEntries,
    ArrayValues,
}

/// Native iterator state object for `Map`, `Set`, and `Array` iteration.
#[derive(Clone, Debug)]
pub struct IteratorData {
    pub(crate) target: ObjectId,
    pub(crate) kind: IteratorKind,
    pub(crate) next_index: usize,
    pub(crate) exhausted: bool,
}

impl Trace for IteratorData {
    fn trace(&self, visitor: &mut dyn FnMut(ObjectId)) {
        if !self.exhausted {
            visitor(self.target);
        }
    }
}

impl Realm {
    // ---- Map --------------------------------------------------------------------------------

    pub fn new_map(&mut self) -> JsResult<ObjectId> {
        let proto = Some(self.intrinsics.map_prototype);
        self.alloc(HeapObject::new(proto, ObjectKind::Map(MapData::default())))
    }

    pub fn new_map_from_iterable(&mut self, iterable: &JsValue) -> JsResult<ObjectId> {
        let map_id = self.new_map()?;
        if iterable.is_nullish() {
            return Ok(map_id);
        }
        let mark = self.roots.push_frame_mark();
        self.roots.push_frame_value(JsValue::Object(map_id));
        self.roots.push_frame_value(iterable.clone());
        let res = self.populate_map_from_iterable(map_id, iterable);
        self.roots.pop_frame_mark(mark);
        res.map(|()| map_id)
    }

    fn populate_map_from_iterable(&mut self, map_id: ObjectId, iterable: &JsValue) -> JsResult<()> {
        let mut items = Vec::new();
        self.collect_iterable_items(iterable, &mut items)?;
        for item in items {
            let JsValue::Object(entry_id) = item else {
                return Err(self.throw_type_error("Iterator value is not an entry object"));
            };
            let k = self.get(entry_id, &PropKey::Index(0))?;
            let v = self.get(entry_id, &PropKey::Index(1))?;
            self.map_set(map_id, k, v)?;
        }
        Ok(())
    }

    fn map_data(&self, id: ObjectId) -> JsResult<&MapData> {
        match &self.heap.get(id)?.kind {
            ObjectKind::Map(m) => Ok(m),
            _ => Err(Abrupt::unsupported("map operation on a non-map object")),
        }
    }

    fn map_data_mut(&mut self, id: ObjectId) -> JsResult<&mut MapData> {
        match &mut self.heap.get_mut(id)?.kind {
            ObjectKind::Map(m) => Ok(m),
            _ => Err(Abrupt::unsupported("map operation on a non-map object")),
        }
    }

    pub fn map_size(&self, id: ObjectId) -> JsResult<usize> {
        Ok(self.map_data(id)?.len())
    }

    pub fn map_has(&self, id: ObjectId, key: &JsValue) -> JsResult<bool> {
        Ok(self.map_data(id)?.has(key))
    }

    pub fn map_get(&self, id: ObjectId, key: &JsValue) -> JsResult<JsValue> {
        Ok(self
            .map_data(id)?
            .get(key)
            .cloned()
            .unwrap_or(JsValue::Undefined))
    }

    pub fn map_set(&mut self, id: ObjectId, key: JsValue, value: JsValue) -> JsResult<ObjectId> {
        let predicted = self.map_data(id)?.predict_set_growth(&key, &value);
        if predicted > 0 && self.heap.check_room(predicted).is_err() && self.can_auto_gc() {
            let mark = self.roots.push_frame_mark();
            self.roots.push_frame_value(JsValue::Object(id));
            self.roots.push_frame_value(key.clone());
            self.roots.push_frame_value(value.clone());
            let gc_res = self.collect_garbage();
            self.roots.pop_frame_mark(mark);
            if let Err(crate::gc::GcError::InvalidHandle(e)) = gc_res {
                return Err(Abrupt::InvalidHandle(e));
            }
        }
        self.heap.check_room(predicted)?;
        self.map_data_mut(id)?.set(key, value);
        self.heap.sync_object_bytes(id)?;
        Ok(id)
    }

    pub fn map_delete(&mut self, id: ObjectId, key: &JsValue) -> JsResult<bool> {
        let removed = self.map_data_mut(id)?.delete(key);
        if removed {
            self.heap.sync_object_bytes(id)?;
        }
        Ok(removed)
    }

    pub fn map_clear(&mut self, id: ObjectId) -> JsResult<()> {
        self.map_data_mut(id)?.clear();
        self.heap.sync_object_bytes(id)?;
        Ok(())
    }

    pub fn map_keys(&mut self, id: ObjectId) -> JsResult<ObjectId> {
        self.new_collection_iterator(id, IteratorKind::MapKeys)
    }

    pub fn map_values(&mut self, id: ObjectId) -> JsResult<ObjectId> {
        self.new_collection_iterator(id, IteratorKind::MapValues)
    }

    pub fn map_entries(&mut self, id: ObjectId) -> JsResult<ObjectId> {
        self.new_collection_iterator(id, IteratorKind::MapEntries)
    }

    pub fn map_for_each(
        &mut self,
        id: ObjectId,
        callback: &JsValue,
        this_arg: JsValue,
    ) -> JsResult<()> {
        if !self.is_callable(callback)? {
            return Err(self.throw_type_error("Map.prototype.forEach callback is not a function"));
        }
        let iter = self.map_entries(id)?;
        let mark = self.roots.push_frame_mark();
        self.roots.push_frame_value(JsValue::Object(id));
        self.roots.push_frame_value(JsValue::Object(iter));
        self.roots.push_frame_value(callback.clone());
        self.roots.push_frame_value(this_arg.clone());
        let res = (|| {
            loop {
                let (entry, done) = self.iterator_next(iter)?;
                if done {
                    break;
                }
                let JsValue::Object(pair_id) = entry else {
                    break;
                };
                let k = self.get(pair_id, &PropKey::Index(0))?;
                let v = self.get(pair_id, &PropKey::Index(1))?;
                self.call(callback, this_arg.clone(), &[v, k, JsValue::Object(id)])?;
            }
            Ok(())
        })();
        self.roots.pop_frame_mark(mark);
        res
    }

    // ---- Set --------------------------------------------------------------------------------

    pub fn new_set(&mut self) -> JsResult<ObjectId> {
        let proto = Some(self.intrinsics.set_prototype);
        self.alloc(HeapObject::new(proto, ObjectKind::Set(SetData::default())))
    }

    pub fn new_set_from_iterable(&mut self, iterable: &JsValue) -> JsResult<ObjectId> {
        let set_id = self.new_set()?;
        if iterable.is_nullish() {
            return Ok(set_id);
        }
        let mark = self.roots.push_frame_mark();
        self.roots.push_frame_value(JsValue::Object(set_id));
        self.roots.push_frame_value(iterable.clone());
        let res = (|| {
            let mut items = Vec::new();
            self.collect_iterable_items(iterable, &mut items)?;
            for item in items {
                self.set_add(set_id, item)?;
            }
            Ok(set_id)
        })();
        self.roots.pop_frame_mark(mark);
        res
    }

    fn set_data(&self, id: ObjectId) -> JsResult<&SetData> {
        match &self.heap.get(id)?.kind {
            ObjectKind::Set(s) => Ok(s),
            _ => Err(Abrupt::unsupported("set operation on a non-set object")),
        }
    }

    fn set_data_mut(&mut self, id: ObjectId) -> JsResult<&mut SetData> {
        match &mut self.heap.get_mut(id)?.kind {
            ObjectKind::Set(s) => Ok(s),
            _ => Err(Abrupt::unsupported("set operation on a non-set object")),
        }
    }

    pub fn set_size(&self, id: ObjectId) -> JsResult<usize> {
        Ok(self.set_data(id)?.len())
    }

    pub fn set_has(&self, id: ObjectId, value: &JsValue) -> JsResult<bool> {
        Ok(self.set_data(id)?.has(value))
    }

    pub fn set_add(&mut self, id: ObjectId, value: JsValue) -> JsResult<ObjectId> {
        let predicted = self.set_data(id)?.predict_add_growth(&value);
        if predicted > 0 && self.heap.check_room(predicted).is_err() && self.can_auto_gc() {
            let mark = self.roots.push_frame_mark();
            self.roots.push_frame_value(JsValue::Object(id));
            self.roots.push_frame_value(value.clone());
            let gc_res = self.collect_garbage();
            self.roots.pop_frame_mark(mark);
            if let Err(crate::gc::GcError::InvalidHandle(e)) = gc_res {
                return Err(Abrupt::InvalidHandle(e));
            }
        }
        self.heap.check_room(predicted)?;
        self.set_data_mut(id)?.add(value);
        self.heap.sync_object_bytes(id)?;
        Ok(id)
    }

    pub fn set_delete(&mut self, id: ObjectId, value: &JsValue) -> JsResult<bool> {
        let removed = self.set_data_mut(id)?.delete(value);
        if removed {
            self.heap.sync_object_bytes(id)?;
        }
        Ok(removed)
    }

    pub fn set_clear(&mut self, id: ObjectId) -> JsResult<()> {
        self.set_data_mut(id)?.clear();
        self.heap.sync_object_bytes(id)?;
        Ok(())
    }

    pub fn set_values(&mut self, id: ObjectId) -> JsResult<ObjectId> {
        self.new_collection_iterator(id, IteratorKind::SetValues)
    }

    pub fn set_keys(&mut self, id: ObjectId) -> JsResult<ObjectId> {
        self.set_values(id)
    }

    pub fn set_entries(&mut self, id: ObjectId) -> JsResult<ObjectId> {
        self.new_collection_iterator(id, IteratorKind::SetEntries)
    }

    pub fn set_for_each(
        &mut self,
        id: ObjectId,
        callback: &JsValue,
        this_arg: JsValue,
    ) -> JsResult<()> {
        if !self.is_callable(callback)? {
            return Err(self.throw_type_error("Set.prototype.forEach callback is not a function"));
        }
        let iter = self.set_values(id)?;
        let mark = self.roots.push_frame_mark();
        self.roots.push_frame_value(JsValue::Object(id));
        self.roots.push_frame_value(JsValue::Object(iter));
        self.roots.push_frame_value(callback.clone());
        self.roots.push_frame_value(this_arg.clone());
        let res = (|| {
            loop {
                let (val, done) = self.iterator_next(iter)?;
                if done {
                    break;
                }
                self.call(
                    callback,
                    this_arg.clone(),
                    &[val.clone(), val, JsValue::Object(id)],
                )?;
            }
            Ok(())
        })();
        self.roots.pop_frame_mark(mark);
        res
    }

    /// Explicit diagnostic for ES2025 Set combinators not yet implemented in M4.
    pub fn set_unsupported_method(&self, method: &str) -> Abrupt {
        Abrupt::unsupported(format!("Set.prototype.{method}"))
    }

    // ---- WeakMap ----------------------------------------------------------------------------

    pub fn new_weak_map(&mut self) -> JsResult<ObjectId> {
        let proto = Some(self.intrinsics.weak_map_prototype);
        self.alloc(HeapObject::new(
            proto,
            ObjectKind::WeakMap(WeakMapData::default()),
        ))
    }

    pub fn new_weak_map_from_iterable(&mut self, iterable: &JsValue) -> JsResult<ObjectId> {
        let wm_id = self.new_weak_map()?;
        if iterable.is_nullish() {
            return Ok(wm_id);
        }
        let mark = self.roots.push_frame_mark();
        self.roots.push_frame_value(JsValue::Object(wm_id));
        self.roots.push_frame_value(iterable.clone());
        let res = (|| {
            let mut items = Vec::new();
            self.collect_iterable_items(iterable, &mut items)?;
            for item in items {
                let JsValue::Object(entry_id) = item else {
                    return Err(self.throw_type_error("Iterator value is not an entry object"));
                };
                let k = self.get(entry_id, &PropKey::Index(0))?;
                let v = self.get(entry_id, &PropKey::Index(1))?;
                self.weak_map_set(wm_id, k, v)?;
            }
            Ok(wm_id)
        })();
        self.roots.pop_frame_mark(mark);
        res
    }

    fn weak_map_data(&self, id: ObjectId) -> JsResult<&WeakMapData> {
        match &self.heap.get(id)?.kind {
            ObjectKind::WeakMap(w) => Ok(w),
            _ => Err(Abrupt::unsupported(
                "weakmap operation on a non-weakmap object",
            )),
        }
    }

    fn weak_map_data_mut(&mut self, id: ObjectId) -> JsResult<&mut WeakMapData> {
        match &mut self.heap.get_mut(id)?.kind {
            ObjectKind::WeakMap(w) => Ok(w),
            _ => Err(Abrupt::unsupported(
                "weakmap operation on a non-weakmap object",
            )),
        }
    }

    pub fn weak_map_set(
        &mut self,
        id: ObjectId,
        key: JsValue,
        value: JsValue,
    ) -> JsResult<ObjectId> {
        let JsValue::Object(key_id) = key else {
            return Err(self.throw_type_error("Invalid value used as weak map key"));
        };
        let _ = self.heap.get(key_id)?;
        let predicted = self.weak_map_data(id)?.predict_set_growth(key_id, &value);
        if predicted > 0 && self.heap.check_room(predicted).is_err() && self.can_auto_gc() {
            let mark = self.roots.push_frame_mark();
            self.roots.push_frame_value(JsValue::Object(id));
            self.roots.push_frame_value(JsValue::Object(key_id));
            self.roots.push_frame_value(value.clone());
            let gc_res = self.collect_garbage();
            self.roots.pop_frame_mark(mark);
            if let Err(crate::gc::GcError::InvalidHandle(e)) = gc_res {
                return Err(Abrupt::InvalidHandle(e));
            }
        }
        self.heap.check_room(predicted)?;
        self.weak_map_data_mut(id)?.insert_entry(key_id, value);
        self.heap.sync_object_bytes(id)?;
        Ok(id)
    }

    pub fn weak_map_get(&self, id: ObjectId, key: &JsValue) -> JsResult<JsValue> {
        let data = self.weak_map_data(id)?;
        let JsValue::Object(key_id) = key else {
            return Ok(JsValue::Undefined);
        };
        let _ = self.heap.get(*key_id)?;
        Ok(data
            .entries
            .get(key_id)
            .cloned()
            .unwrap_or(JsValue::Undefined))
    }

    pub fn weak_map_has(&self, id: ObjectId, key: &JsValue) -> JsResult<bool> {
        let data = self.weak_map_data(id)?;
        let JsValue::Object(key_id) = key else {
            return Ok(false);
        };
        let _ = self.heap.get(*key_id)?;
        Ok(data.entries.contains_key(key_id))
    }

    pub fn weak_map_delete(&mut self, id: ObjectId, key: &JsValue) -> JsResult<bool> {
        let _ = self.weak_map_data(id)?;
        let JsValue::Object(key_id) = key else {
            return Ok(false);
        };
        let _ = self.heap.get(*key_id)?;
        let removed = self.weak_map_data_mut(id)?.remove_entry(*key_id);
        if removed {
            self.heap.sync_object_bytes(id)?;
        }
        Ok(removed)
    }

    // ---- WeakSet ----------------------------------------------------------------------------

    pub fn new_weak_set(&mut self) -> JsResult<ObjectId> {
        let proto = Some(self.intrinsics.weak_set_prototype);
        self.alloc(HeapObject::new(
            proto,
            ObjectKind::WeakSet(WeakSetData::default()),
        ))
    }

    pub fn new_weak_set_from_iterable(&mut self, iterable: &JsValue) -> JsResult<ObjectId> {
        let ws_id = self.new_weak_set()?;
        if iterable.is_nullish() {
            return Ok(ws_id);
        }
        let mark = self.roots.push_frame_mark();
        self.roots.push_frame_value(JsValue::Object(ws_id));
        self.roots.push_frame_value(iterable.clone());
        let res = (|| {
            let mut items = Vec::new();
            self.collect_iterable_items(iterable, &mut items)?;
            for item in items {
                self.weak_set_add(ws_id, item)?;
            }
            Ok(ws_id)
        })();
        self.roots.pop_frame_mark(mark);
        res
    }

    fn weak_set_data(&self, id: ObjectId) -> JsResult<&WeakSetData> {
        match &self.heap.get(id)?.kind {
            ObjectKind::WeakSet(w) => Ok(w),
            _ => Err(Abrupt::unsupported(
                "weakset operation on a non-weakset object",
            )),
        }
    }

    fn weak_set_data_mut(&mut self, id: ObjectId) -> JsResult<&mut WeakSetData> {
        match &mut self.heap.get_mut(id)?.kind {
            ObjectKind::WeakSet(w) => Ok(w),
            _ => Err(Abrupt::unsupported(
                "weakset operation on a non-weakset object",
            )),
        }
    }

    pub fn weak_set_add(&mut self, id: ObjectId, value: JsValue) -> JsResult<ObjectId> {
        let JsValue::Object(val_id) = value else {
            return Err(self.throw_type_error("Invalid value used in weak set"));
        };
        let _ = self.heap.get(val_id)?;
        let predicted = self.weak_set_data(id)?.predict_add_growth(val_id);
        if predicted > 0 && self.heap.check_room(predicted).is_err() && self.can_auto_gc() {
            let mark = self.roots.push_frame_mark();
            self.roots.push_frame_value(JsValue::Object(id));
            self.roots.push_frame_value(JsValue::Object(val_id));
            let gc_res = self.collect_garbage();
            self.roots.pop_frame_mark(mark);
            if let Err(crate::gc::GcError::InvalidHandle(e)) = gc_res {
                return Err(Abrupt::InvalidHandle(e));
            }
        }
        self.heap.check_room(predicted)?;
        self.weak_set_data_mut(id)?.entries.insert(val_id);
        self.heap.sync_object_bytes(id)?;
        Ok(id)
    }

    pub fn weak_set_has(&self, id: ObjectId, value: &JsValue) -> JsResult<bool> {
        let data = self.weak_set_data(id)?;
        let JsValue::Object(val_id) = value else {
            return Ok(false);
        };
        let _ = self.heap.get(*val_id)?;
        Ok(data.entries.contains(val_id))
    }

    pub fn weak_set_delete(&mut self, id: ObjectId, value: &JsValue) -> JsResult<bool> {
        let _ = self.weak_set_data(id)?;
        let JsValue::Object(val_id) = value else {
            return Ok(false);
        };
        let _ = self.heap.get(*val_id)?;
        let removed = self.weak_set_data_mut(id)?.entries.remove(val_id);
        if removed {
            self.heap.sync_object_bytes(id)?;
        }
        Ok(removed)
    }

    // ---- Iteration runtime ------------------------------------------------------------------

    pub fn array_values(&mut self, id: ObjectId) -> JsResult<ObjectId> {
        if !self.heap.get(id)?.is_array() {
            return Err(self.throw_type_error("Array.prototype.values called on non-array"));
        }
        let proto = Some(self.intrinsics.iterator_prototype);
        self.alloc(HeapObject::new(
            proto,
            ObjectKind::Iterator(IteratorData {
                target: id,
                kind: IteratorKind::ArrayValues,
                next_index: 0,
                exhausted: false,
            }),
        ))
    }

    fn new_collection_iterator(
        &mut self,
        target: ObjectId,
        kind: IteratorKind,
    ) -> JsResult<ObjectId> {
        match kind {
            IteratorKind::MapKeys | IteratorKind::MapValues | IteratorKind::MapEntries => {
                self.map_data_mut(target)?.active_iterators += 1;
            }
            IteratorKind::SetValues | IteratorKind::SetEntries => {
                self.set_data_mut(target)?.active_iterators += 1;
            }
            IteratorKind::ArrayValues => {}
        }
        let proto = Some(self.intrinsics.iterator_prototype);
        self.alloc(HeapObject::new(
            proto,
            ObjectKind::Iterator(IteratorData {
                target,
                kind,
                next_index: 0,
                exhausted: false,
            }),
        ))
    }

    /// Advances an iterator by one step, returning `(value, done)`.
    pub fn iterator_next(&mut self, iter_id: ObjectId) -> JsResult<(JsValue, bool)> {
        let (target, kind, mut next_index, exhausted) = match &self.heap.get(iter_id)?.kind {
            ObjectKind::Iterator(it) => (it.target, it.kind, it.next_index, it.exhausted),
            _ => {
                return Err(self
                    .throw_type_error("Iterator.prototype.next called on incompatible receiver"))
            }
        };
        if exhausted {
            return Ok((JsValue::Undefined, true));
        }

        enum Step {
            Value(JsValue, usize),
            Pair(JsValue, JsValue, usize),
            Done,
        }

        let step = match &self.heap.get(target)?.kind {
            ObjectKind::Map(m) => {
                let mut found = Step::Done;
                while next_index < m.entries.len() {
                    if let Some((k, v)) = &m.entries[next_index] {
                        let new_idx = next_index + 1;
                        found = match kind {
                            IteratorKind::MapKeys => Step::Value(k.clone(), new_idx),
                            IteratorKind::MapValues => Step::Value(v.clone(), new_idx),
                            IteratorKind::MapEntries => Step::Pair(k.clone(), v.clone(), new_idx),
                            _ => Step::Done,
                        };
                        break;
                    }
                    next_index += 1;
                }
                found
            }
            ObjectKind::Set(s) => {
                let mut found = Step::Done;
                while next_index < s.entries.len() {
                    if let Some(v) = &s.entries[next_index] {
                        let new_idx = next_index + 1;
                        found = match kind {
                            IteratorKind::SetValues => Step::Value(v.clone(), new_idx),
                            IteratorKind::SetEntries => Step::Pair(v.clone(), v.clone(), new_idx),
                            _ => Step::Done,
                        };
                        break;
                    }
                    next_index += 1;
                }
                found
            }
            ObjectKind::Array(a) => {
                let len = a.length() as usize;
                if next_index < len {
                    let v = a
                        .get(next_index as u32)
                        .cloned()
                        .unwrap_or(JsValue::Undefined);
                    Step::Value(v, next_index + 1)
                } else {
                    Step::Done
                }
            }
            _ => Step::Done,
        };

        match step {
            Step::Value(val, new_idx) => {
                if let ObjectKind::Iterator(it) = &mut self.heap.get_mut(iter_id)?.kind {
                    it.next_index = new_idx;
                }
                Ok((val, false))
            }
            Step::Pair(a, b, new_idx) => {
                let mark = self.roots.push_frame_mark();
                self.roots.push_frame_value(JsValue::Object(iter_id));
                self.roots.push_frame_value(a.clone());
                self.roots.push_frame_value(b.clone());
                let pair = self.new_array_from(vec![a, b]);
                self.roots.pop_frame_mark(mark);
                let pair_id = pair?;
                if let ObjectKind::Iterator(it) = &mut self.heap.get_mut(iter_id)?.kind {
                    it.next_index = new_idx;
                }
                Ok((JsValue::Object(pair_id), false))
            }
            Step::Done => {
                self.finish_iterator(iter_id, target)?;
                Ok((JsValue::Undefined, true))
            }
        }
    }

    fn finish_iterator(&mut self, iter_id: ObjectId, target: ObjectId) -> JsResult<()> {
        if let ObjectKind::Iterator(it) = &mut self.heap.get_mut(iter_id)?.kind {
            if it.exhausted {
                return Ok(());
            }
            it.exhausted = true;
        }
        if let Ok(obj) = self.heap.get_mut(target) {
            match &mut obj.kind {
                ObjectKind::Map(m) => m.active_iterators = m.active_iterators.saturating_sub(1),
                ObjectKind::Set(s) => s.active_iterators = s.active_iterators.saturating_sub(1),
                _ => {}
            }
        }
        Ok(())
    }

    /// Advances an iterator and materializes `{ value, done }` as a JavaScript object.
    pub fn iterator_next_result(&mut self, iter_id: ObjectId) -> JsResult<ObjectId> {
        let (value, done) = self.iterator_next(iter_id)?;
        let mark = self.roots.push_frame_mark();
        self.roots.push_frame_value(value.clone());
        let res = (|| {
            let obj = self.new_object()?;
            self.roots.push_frame_value(JsValue::Object(obj));
            self.put(obj, PropKey::named("value"), value)?;
            self.put(obj, PropKey::named("done"), JsValue::Bool(done))?;
            Ok(obj)
        })();
        self.roots.pop_frame_mark(mark);
        res
    }

    fn collect_iterable_items(
        &mut self,
        iterable: &JsValue,
        out: &mut Vec<JsValue>,
    ) -> JsResult<()> {
        match iterable {
            JsValue::String(s) => {
                // ECMAScript %StringIterator%: iterates Unicode code points (keeping surrogate pairs intact).
                let units: Vec<u16> = (0..s.len()).filter_map(|i| s.code_unit_at(i)).collect();
                let mut i = 0;
                while i < units.len() {
                    let u = units[i];
                    if (0xD800..=0xDBFF).contains(&u)
                        && i + 1 < units.len()
                        && (0xDC00..=0xDFFF).contains(&units[i + 1])
                    {
                        out.push(JsValue::String(JsString::from_code_units(&units[i..i + 2])));
                        i += 2;
                    } else {
                        out.push(JsValue::String(JsString::from_code_units(&[u])));
                        i += 1;
                    }
                }
                Ok(())
            }
            JsValue::Object(id) => {
                let kind_tag = match &self.heap.get(*id)?.kind {
                    ObjectKind::Array(_) => 0,
                    ObjectKind::Map(_) => 1,
                    ObjectKind::Set(_) => 2,
                    ObjectKind::Iterator(_) => 3,
                    _ => 4,
                };
                match kind_tag {
                    0 => {
                        let len = self.array_length(*id)?;
                        for idx in 0..len {
                            let val = self.get(*id, &PropKey::Index(idx))?;
                            out.push(val);
                        }
                        Ok(())
                    }
                    1 => {
                        let iter = self.map_entries(*id)?;
                        self.drain_native_iterator(iter, out)
                    }
                    2 => {
                        let iter = self.set_values(*id)?;
                        self.drain_native_iterator(iter, out)
                    }
                    3 => self.drain_native_iterator(*id, out),
                    _ => {
                        let next_fn = self.get(*id, &PropKey::named("next"))?;
                        if !self.is_callable(&next_fn)? {
                            return Err(self.throw_type_error("object is not iterable"));
                        }
                        let mark = self.roots.push_frame_mark();
                        self.roots.push_frame_value(JsValue::Object(*id));
                        self.roots.push_frame_value(next_fn.clone());
                        let res = (|| {
                            loop {
                                let step = self.call(&next_fn, JsValue::Object(*id), &[])?;
                                let JsValue::Object(step_id) = step else {
                                    return Err(
                                        self.throw_type_error("Iterator result is not an object")
                                    );
                                };
                                let done = self.get(step_id, &PropKey::named("done"))?.to_boolean();
                                if done {
                                    break;
                                }
                                let val = self.get(step_id, &PropKey::named("value"))?;
                                out.push(val);
                            }
                            Ok(())
                        })();
                        self.roots.pop_frame_mark(mark);
                        res
                    }
                }
            }
            _ => Err(self.throw_type_error("value is not iterable")),
        }
    }

    fn drain_native_iterator(&mut self, iter: ObjectId, out: &mut Vec<JsValue>) -> JsResult<()> {
        let mark = self.roots.push_frame_mark();
        self.roots.push_frame_value(JsValue::Object(iter));
        let res = (|| {
            loop {
                let (val, done) = self.iterator_next(iter)?;
                if done {
                    break;
                }
                out.push(val);
            }
            Ok(())
        })();
        self.roots.pop_frame_mark(mark);
        res
    }
}
