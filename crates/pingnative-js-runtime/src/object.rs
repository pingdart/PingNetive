//! Heap object representation.
//!
//! A [`HeapObject`] is owned by a [`JsHeap`](crate::heap::JsHeap) and is reachable only through
//! an [`ObjectId`]. Its fields are private and its mutators are crate-private: callers read
//! through the accessors here and mutate through `Realm` operations, which preserve the
//! invariants (ordering, extensibility, accounting).

use std::collections::BTreeMap;

use crate::collections::{IteratorData, MapData, SetData, WeakMapData, WeakSetData};
use crate::error::ErrorKind;
use crate::handle::ObjectId;
use crate::property::{PropKey, Property, PropertyMap, PropertySlot};
use crate::trace::Trace;
use crate::value::JsValue;

/// Identifies a statically compiled native function body in the generated crate. The heap stores
/// only this index; function bodies are compiled Rust, never interpreted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CodeId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FunctionKind {
    Normal,
    Arrow,
}

/// A function object's native half: which compiled body to run and the closure environment it
/// captured. Function *properties* live in the object's ordinary property map.
#[derive(Clone, Debug)]
pub struct FunctionData {
    pub code: CodeId,
    pub env: Option<ObjectId>,
    pub kind: FunctionKind,
}

/// A closure environment: a fixed number of binding slots plus the enclosing scope. A slot of
/// `None` is uninitialized (the temporal dead zone); initialization is a separate step. Scopes
/// are heap objects so closures that capture the same scope share its bindings by reference.
#[derive(Clone, Debug)]
pub struct ScopeData {
    pub(crate) parent: Option<ObjectId>,
    pub(crate) slots: Vec<Option<JsValue>>,
}

impl ScopeData {
    pub fn parent(&self) -> Option<ObjectId> {
        self.parent
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

/// Dense storage keeps `None` for holes and may be shorter than the array length (trailing
/// elements are implicit holes). Sparse storage is used when a write lands far beyond the dense
/// part, so `a[1_000_000] = 1` does not allocate a million slots.
#[derive(Clone, Debug)]
enum ArrayStorage {
    Dense(Vec<Option<JsValue>>),
    Sparse(BTreeMap<u32, JsValue>),
}

/// A write further than this past the end of the dense part switches to sparse storage.
const DENSE_GAP_LIMIT: u32 = 1024;
const DENSE_ELEMENT_COST: usize = std::mem::size_of::<Option<JsValue>>();
const SPARSE_ELEMENT_COST: usize = 48;

/// Array element storage and `length`.
///
/// Every element is an ordinary writable, enumerable, configurable data property; elements with
/// other attributes or accessors are not supported (reported as `Unsupported`). A hole (absent
/// index) is distinct from an element whose value is `undefined`.
#[derive(Clone, Debug)]
pub struct ArrayData {
    length: u32,
    storage: ArrayStorage,
}

impl ArrayData {
    pub(crate) fn from_values(values: Vec<JsValue>) -> Self {
        ArrayData {
            length: values.len() as u32,
            storage: ArrayStorage::Dense(values.into_iter().map(Some).collect()),
        }
    }

    pub fn length(&self) -> u32 {
        self.length
    }

    pub fn is_sparse(&self) -> bool {
        matches!(self.storage, ArrayStorage::Sparse(_))
    }

    /// The element at `index`, or `None` for a hole or an index at or past `length`.
    pub fn get(&self, index: u32) -> Option<&JsValue> {
        match &self.storage {
            ArrayStorage::Dense(v) => v.get(index as usize).and_then(Option::as_ref),
            ArrayStorage::Sparse(m) => m.get(&index),
        }
    }

    /// Present indices in ascending order.
    pub fn indices(&self) -> Vec<u32> {
        match &self.storage {
            ArrayStorage::Dense(v) => v
                .iter()
                .enumerate()
                .filter(|(_, e)| e.is_some())
                .map(|(i, _)| i as u32)
                .collect(),
            ArrayStorage::Sparse(m) => m.keys().copied().collect(),
        }
    }

    pub(crate) fn has_elements(&self) -> bool {
        match &self.storage {
            ArrayStorage::Dense(v) => v.iter().any(Option::is_some),
            ArrayStorage::Sparse(m) => !m.is_empty(),
        }
    }

    /// Estimated bytes of element storage, including `Vec` capacity slack, `BTreeMap` node
    /// overhead, and string element payloads.
    pub(crate) fn bytes(&self) -> usize {
        match &self.storage {
            ArrayStorage::Dense(v) => {
                let cap = v.capacity();
                let buf = if cap > 0 {
                    cap * DENSE_ELEMENT_COST + 16
                } else {
                    0
                };
                let str_bytes: usize = v
                    .iter()
                    .flatten()
                    .filter_map(|val| match val {
                        JsValue::String(s) => Some(s.shared_bytes_estimate()),
                        _ => None,
                    })
                    .sum();
                buf + str_bytes
            }
            ArrayStorage::Sparse(m) => {
                let str_bytes: usize = m
                    .values()
                    .filter_map(|val| match val {
                        JsValue::String(s) => Some(s.shared_bytes_estimate()),
                        _ => None,
                    })
                    .sum();
                m.len() * SPARSE_ELEMENT_COST + str_bytes
            }
        }
    }

    /// Bytes `set(index, _)` would add, for the limit check that must happen before mutating.
    pub(crate) fn predict_set_growth(&self, index: u32) -> usize {
        match &self.storage {
            ArrayStorage::Dense(v) => {
                let len = v.len() as u32;
                let cap = v.capacity();
                if index < len {
                    0
                } else if index - len > DENSE_GAP_LIMIT {
                    let present = v.iter().filter(|e| e.is_some()).count() + 1;
                    (present * SPARSE_ELEMENT_COST).saturating_sub(cap * DENSE_ELEMENT_COST)
                } else {
                    let needed = index as usize + 1;
                    if needed <= cap {
                        0
                    } else {
                        let next_cap = needed.next_power_of_two().max(4);
                        (next_cap - cap) * DENSE_ELEMENT_COST + if cap == 0 { 16 } else { 0 }
                    }
                }
            }
            ArrayStorage::Sparse(m) => {
                if m.contains_key(&index) {
                    0
                } else {
                    SPARSE_ELEMENT_COST
                }
            }
        }
    }

    /// Writes an element, growing `length` when `index >= length`.
    pub(crate) fn set(&mut self, index: u32, value: JsValue) {
        if let ArrayStorage::Dense(v) = &mut self.storage {
            let len = v.len() as u32;
            if index < len {
                v[index as usize] = Some(value);
                self.length = self.length.max(index + 1);
                return;
            }
            if index - len <= DENSE_GAP_LIMIT {
                v.resize(index as usize, None);
                v.push(Some(value));
                self.length = self.length.max(index + 1);
                return;
            }
            let moved: BTreeMap<u32, JsValue> = std::mem::take(v)
                .into_iter()
                .enumerate()
                .filter_map(|(i, e)| e.map(|x| (i as u32, x)))
                .collect();
            self.storage = ArrayStorage::Sparse(moved);
        }
        if let ArrayStorage::Sparse(m) = &mut self.storage {
            m.insert(index, value);
            self.length = self.length.max(index + 1);
        }
    }

    pub(crate) fn remove(&mut self, index: u32) {
        match &mut self.storage {
            ArrayStorage::Dense(v) => {
                if let Some(slot) = v.get_mut(index as usize) {
                    *slot = None;
                }
                while matches!(v.last(), Some(None)) {
                    v.pop();
                }
            }
            ArrayStorage::Sparse(m) => {
                m.remove(&index);
            }
        }
    }

    /// Sets `length`, deleting every element at or past the new length.
    pub(crate) fn truncate_to(&mut self, new_length: u32) {
        match &mut self.storage {
            ArrayStorage::Dense(v) => {
                v.truncate(new_length as usize);
                while matches!(v.last(), Some(None)) {
                    v.pop();
                }
            }
            ArrayStorage::Sparse(m) => {
                m.split_off(&new_length);
            }
        }
        self.length = new_length;
    }

    pub(crate) fn set_length_up(&mut self, new_length: u32) {
        self.length = new_length;
    }

    /// Removes and returns element 0, moving every other element down by one and keeping holes.
    pub(crate) fn shift_front(&mut self) -> Option<JsValue> {
        let first = match &mut self.storage {
            ArrayStorage::Dense(v) => {
                let first = if v.is_empty() { None } else { v.remove(0) };
                while matches!(v.last(), Some(None)) {
                    v.pop();
                }
                first
            }
            ArrayStorage::Sparse(m) => {
                let first = m.remove(&0);
                *m = std::mem::take(m)
                    .into_iter()
                    .map(|(k, v)| (k - 1, v))
                    .collect();
                first
            }
        };
        self.length -= 1;
        first
    }

    /// Inserts `values` at the front, moving every existing element up and keeping holes.
    pub(crate) fn unshift_front(&mut self, values: &[JsValue]) {
        let n = values.len() as u32;
        match &mut self.storage {
            ArrayStorage::Dense(v) => {
                v.splice(0..0, values.iter().cloned().map(Some));
            }
            ArrayStorage::Sparse(m) => {
                let mut shifted: BTreeMap<u32, JsValue> = std::mem::take(m)
                    .into_iter()
                    .map(|(k, v)| (k + n, v))
                    .collect();
                for (i, value) in values.iter().enumerate() {
                    shifted.insert(i as u32, value.clone());
                }
                *m = shifted;
            }
        }
        self.length += n;
    }
}

impl Trace for ArrayData {
    fn trace(&self, visitor: &mut dyn FnMut(ObjectId)) {
        match &self.storage {
            ArrayStorage::Dense(v) => v.iter().flatten().for_each(|e| e.trace(visitor)),
            ArrayStorage::Sparse(m) => m.values().for_each(|e| e.trace(visitor)),
        }
    }
}

/// A Proxy object's target, handler, and revocation flag.
#[derive(Clone, Copy, Debug)]
pub struct ProxyData {
    pub target: ObjectId,
    pub handler: ObjectId,
    pub revoked: bool,
}

/// What kind of object this is, with its kind-specific state.
#[derive(Clone, Debug)]
pub enum ObjectKind {
    Ordinary,
    Array(ArrayData),
    Function(FunctionData),
    Scope(ScopeData),
    Error(ErrorKind),
    Map(MapData),
    Set(SetData),
    WeakMap(WeakMapData),
    WeakSet(WeakSetData),
    Iterator(IteratorData),
    Proxy(ProxyData),
}

/// An object stored in the heap.
#[derive(Clone, Debug)]
pub struct HeapObject {
    pub(crate) proto: Option<ObjectId>,
    pub(crate) extensible: bool,
    pub(crate) props: PropertyMap,
    pub(crate) kind: ObjectKind,
    /// Bytes this object currently contributes to the heap's accounting.
    pub(crate) accounted: usize,
}

impl HeapObject {
    pub(crate) fn new(proto: Option<ObjectId>, kind: ObjectKind) -> Self {
        HeapObject {
            proto,
            extensible: true,
            props: PropertyMap::default(),
            kind,
            accounted: 0,
        }
    }

    pub fn prototype(&self) -> Option<ObjectId> {
        self.proto
    }

    pub fn is_extensible(&self) -> bool {
        self.extensible
    }

    pub fn kind(&self) -> &ObjectKind {
        &self.kind
    }

    pub fn is_array(&self) -> bool {
        matches!(self.kind, ObjectKind::Array(_))
    }

    pub fn is_callable(&self) -> bool {
        matches!(self.kind, ObjectKind::Function(_))
    }

    /// A stored property. Array elements and the array `length` are virtual and are read through
    /// `Realm::get_own_property`.
    pub fn stored_property(&self, key: &PropKey) -> Option<&Property> {
        self.props.get(key)
    }

    pub fn stored_property_count(&self) -> usize {
        self.props.len()
    }

    /// Bytes this object is charged for in the heap accounting (an estimate; see `JsHeap`).
    pub fn accounted_bytes(&self) -> usize {
        self.accounted
    }

    /// Accounted size of this object's structure, property containers, array/scope capacity,
    /// and string payloads.
    pub(crate) fn estimate(&self) -> usize {
        let kind = match &self.kind {
            ObjectKind::Array(a) => a.bytes(),
            ObjectKind::Map(m) => m.bytes(),
            ObjectKind::Set(s) => s.bytes(),
            ObjectKind::WeakMap(w) => w.bytes(),
            ObjectKind::WeakSet(w) => w.bytes(),
            ObjectKind::Scope(s) => {
                let cap = s.slots.capacity();
                let buf = if cap > 0 {
                    cap * std::mem::size_of::<Option<JsValue>>() + 16
                } else {
                    0
                };
                let str_bytes: usize = s
                    .slots
                    .iter()
                    .flatten()
                    .filter_map(|v| match v {
                        JsValue::String(st) => Some(st.shared_bytes_estimate()),
                        _ => None,
                    })
                    .sum();
                buf + str_bytes
            }
            _ => 0,
        };
        crate::heap::OBJECT_BASE_COST + self.props.bytes() + kind
    }
}

impl Trace for Property {
    fn trace(&self, visitor: &mut dyn FnMut(ObjectId)) {
        match &self.slot {
            PropertySlot::Data { value, .. } => value.trace(visitor),
            PropertySlot::Accessor { get, set } => {
                get.trace(visitor);
                set.trace(visitor);
            }
        }
    }
}

impl Trace for HeapObject {
    /// Reports every handle this object holds: its prototype, property values and accessors,
    /// and kind-specific references (array elements, a function's closure environment, a
    /// scope's parent and bindings).
    fn trace(&self, visitor: &mut dyn FnMut(ObjectId)) {
        self.proto.trace(visitor);
        self.props.properties().for_each(|p| p.trace(visitor));
        match &self.kind {
            ObjectKind::Ordinary
            | ObjectKind::Error(_)
            | ObjectKind::WeakMap(_)
            | ObjectKind::WeakSet(_) => {}
            ObjectKind::Array(a) => a.trace(visitor),
            ObjectKind::Function(f) => f.env.trace(visitor),
            ObjectKind::Map(m) => m.trace(visitor),
            ObjectKind::Set(s) => s.trace(visitor),
            ObjectKind::Iterator(it) => it.trace(visitor),
            ObjectKind::Proxy(p) => {
                p.target.trace(visitor);
                p.handler.trace(visitor);
            }
            ObjectKind::Scope(s) => {
                s.parent.trace(visitor);
                s.slots.iter().flatten().for_each(|v| v.trace(visitor));
            }
        }
    }
}
