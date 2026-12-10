//! Array operations: element access, `length`, `push`/`pop`/`shift`/`unshift`, holes, sparse
//! storage.
//!
//! A hole (an index with no element) is distinct from an element whose value is `undefined`:
//! `array_element` returns `None` for the former and `Some(Undefined)` for the latter, and
//! `Object.keys`-style enumeration omits holes. Mutators never consult indexed properties on the
//! prototype chain (see the limits in `objects.rs`).
//!
//! Differences from ECMA-262, all reported rather than hidden:
//! * `push`/`unshift` that would make the length exceed `2^32 - 1` throw `RangeError` *before*
//!   mutating; ECMA-262 would first write the elements and then throw.
//! * Mutators assume the prototype chain contributes no indexed properties.

use crate::error::{Abrupt, ErrorKind, JsResult};
use crate::handle::ObjectId;
use crate::number::to_uint32;
use crate::object::{ArrayData, HeapObject, ObjectKind};
use crate::property::{PropKey, PropertyDescriptor};
use crate::realm::Realm;
use crate::value::{ConversionError, JsValue};

impl Realm {
    /// A new empty array whose prototype is `Array.prototype`.
    pub fn new_array(&mut self) -> JsResult<ObjectId> {
        self.new_array_from(Vec::new())
    }

    /// A new array holding `values` at indices `0..n`.
    pub fn new_array_from(&mut self, values: Vec<JsValue>) -> JsResult<ObjectId> {
        let proto = Some(self.intrinsics.array_prototype);
        self.alloc(HeapObject::new(
            proto,
            ObjectKind::Array(ArrayData::from_values(values)),
        ))
    }

    fn array_data(&self, id: ObjectId) -> JsResult<&ArrayData> {
        match &self.heap.get(id)?.kind {
            ObjectKind::Array(a) => Ok(a),
            _ => Err(Abrupt::unsupported("array operation on a non-array object")),
        }
    }

    fn array_data_mut(&mut self, id: ObjectId) -> JsResult<&mut ArrayData> {
        match &mut self.heap.get_mut(id)?.kind {
            ObjectKind::Array(a) => Ok(a),
            _ => Err(Abrupt::unsupported("array operation on a non-array object")),
        }
    }

    pub fn is_array(&self, id: ObjectId) -> JsResult<bool> {
        Ok(self.heap.get(id)?.is_array())
    }

    pub fn array_length(&self, id: ObjectId) -> JsResult<u32> {
        Ok(self.array_data(id)?.length())
    }

    /// The element at `index`: `None` for a hole or an index past the end.
    pub fn array_element(&self, id: ObjectId, index: u32) -> JsResult<Option<JsValue>> {
        Ok(self.array_data(id)?.get(index).cloned())
    }

    /// `true` when the array currently uses sparse storage.
    pub fn array_is_sparse(&self, id: ObjectId) -> JsResult<bool> {
        Ok(self.array_data(id)?.is_sparse())
    }

    /// Runs `mutate` on the array after checking that `predicted` more bytes fit, then reconciles
    /// the heap accounting with the exact change.
    fn mutate_array<R>(
        &mut self,
        id: ObjectId,
        predicted: usize,
        mutate: impl FnOnce(&mut ArrayData) -> R,
    ) -> JsResult<R> {
        if predicted > 0 {
            if self.heap.check_room(predicted).is_err() && self.can_auto_gc() {
                let mark = self.roots.push_frame_mark();
                self.roots.push_frame_value(JsValue::Object(id));
                let gc_res = self.collect_garbage();
                self.roots.pop_frame_mark(mark);
                if self.heap.total_bytes_in_use() > self.heap.limits().max_bytes {
                    self.roots.shrink_frame_if_empty();
                    self.heap.set_roots_bytes(self.roots.bytes());
                }
                if let Err(crate::gc::GcError::InvalidHandle(e)) = gc_res {
                    return Err(Abrupt::InvalidHandle(e));
                }
            }
            self.heap.check_room(predicted)?;
        }
        let array = self.array_data_mut(id)?;
        let result = mutate(array);
        self.heap.sync_object_bytes(id)?;
        Ok(result)
    }

    /// Stores an element (creating it if absent), growing `length` when needed. The caller has
    /// already established that the write is permitted.
    pub(crate) fn array_store(&mut self, id: ObjectId, index: u32, value: JsValue) -> JsResult<()> {
        let predicted = self.array_data(id)?.predict_set_growth(index);
        self.mutate_array(id, predicted, |a| a.set(index, value))
    }

    pub(crate) fn array_remove_element(&mut self, id: ObjectId, index: u32) -> JsResult<()> {
        self.mutate_array(id, 0, |a| a.remove(index))
    }

    /// `[[DefineOwnProperty]]` for arrays: elements and `length`; everything else is ordinary.
    pub(crate) fn array_define(
        &mut self,
        id: ObjectId,
        key: PropKey,
        desc: PropertyDescriptor,
    ) -> JsResult<bool> {
        match key {
            PropKey::Index(i) => {
                let present = self.array_data(id)?.get(i).is_some();
                let plain = |flag: Option<bool>| flag.unwrap_or(present);
                if desc.is_accessor_descriptor()
                    || !plain(desc.writable)
                    || !plain(desc.enumerable)
                    || !plain(desc.configurable)
                {
                    return Err(Abrupt::unsupported(
                        "array element with non-default attributes or an accessor",
                    ));
                }
                if !present && !self.heap.get(id)?.extensible {
                    return Ok(false);
                }
                match desc.value {
                    Some(value) => self.array_store(id, i, value)?,
                    None if !present => self.array_store(id, i, JsValue::Undefined)?,
                    None => {}
                }
                Ok(true)
            }
            k if k.is_length() => {
                if desc.is_accessor_descriptor()
                    || desc.enumerable == Some(true)
                    || desc.configurable == Some(true)
                {
                    return Ok(false);
                }
                if desc.writable == Some(false) {
                    return Err(Abrupt::unsupported("making an array length non-writable"));
                }
                if let Some(value) = desc.value {
                    self.array_set_length(id, &value)?;
                }
                Ok(true)
            }
            other => self.ordinary_define(id, other, desc),
        }
    }

    /// `array.length = value`: validates like `ArraySetLength` (`RangeError` for anything that is
    /// not a valid length) and deletes elements at or past the new length.
    pub fn array_set_length(&mut self, id: ObjectId, value: &JsValue) -> JsResult<()> {
        let number = match value.to_number_primitive() {
            Ok(n) => n,
            Err(ConversionError::SymbolConversion) => {
                return Err(self.throw_type_error("Cannot convert a Symbol value to a number"));
            }
            Err(ConversionError::BigIntToNumber) => {
                return Err(self.throw_type_error("Cannot convert a BigInt value to a number"));
            }
            Err(ConversionError::ObjectRequiresToPrimitive) => {
                return Err(Abrupt::unsupported(
                    "ToNumber of an object as an array length",
                ));
            }
        };
        let new_length = to_uint32(number);
        if f64::from(new_length) != number {
            return Err(self.throw_range_error("Invalid array length"));
        }
        self.array_set_length_u32(id, new_length)
    }

    pub fn array_set_length_u32(&mut self, id: ObjectId, new_length: u32) -> JsResult<()> {
        let current = self.array_data(id)?.length();
        if new_length < current {
            self.mutate_array(id, 0, |a| a.truncate_to(new_length))
        } else {
            self.mutate_array(id, 0, |a| a.set_length_up(new_length))
        }
    }

    /// Removes the element at `index`, leaving a hole.
    pub fn array_delete(&mut self, id: ObjectId, index: u32) -> JsResult<bool> {
        self.delete(id, &PropKey::Index(index))
    }

    /// `Array.prototype.push`: returns the new length.
    pub fn array_push(&mut self, id: ObjectId, values: &[JsValue]) -> JsResult<f64> {
        let length = self.array_data(id)?.length();
        if values.is_empty() {
            return Ok(f64::from(length));
        }
        self.check_can_add(id, length, values.len())?;
        for (offset, value) in values.iter().enumerate() {
            self.array_store(id, length + offset as u32, value.clone())?;
        }
        Ok(f64::from(self.array_data(id)?.length()))
    }

    /// `Array.prototype.pop`: the removed element, or `undefined` for an empty array or a hole.
    pub fn array_pop(&mut self, id: ObjectId) -> JsResult<JsValue> {
        let length = self.array_data(id)?.length();
        if length == 0 {
            return Ok(JsValue::Undefined);
        }
        let last = length - 1;
        let value = self.array_data(id)?.get(last).cloned();
        self.mutate_array(id, 0, |a| a.truncate_to(last))?;
        Ok(value.unwrap_or(JsValue::Undefined))
    }

    /// `Array.prototype.shift`: removes and returns element 0, moving the rest down (holes stay
    /// holes).
    ///
    /// On a non-extensible array the specification's element-by-element algorithm is used,
    /// because moving an element into a hole would create a property and must throw `TypeError`
    /// (after the moves that already happened). Arrays of more than `GENERIC_SHIFT_LIMIT`
    /// elements take that path only if non-extensible, and are reported `Unsupported`.
    pub fn array_shift(&mut self, id: ObjectId) -> JsResult<JsValue> {
        let length = self.array_data(id)?.length();
        if length == 0 {
            return Ok(JsValue::Undefined);
        }
        if !self.heap.get(id)?.extensible {
            return self.array_shift_generic(id, length);
        }
        let first = self.mutate_array(id, 0, ArrayData::shift_front)?;
        Ok(first.unwrap_or(JsValue::Undefined))
    }

    fn array_shift_generic(&mut self, id: ObjectId, length: u32) -> JsResult<JsValue> {
        const GENERIC_SHIFT_LIMIT: u32 = 1_000_000;
        if length > GENERIC_SHIFT_LIMIT {
            return Err(Abrupt::unsupported("shift on a large non-extensible array"));
        }
        let first = self.array_data(id)?.get(0).cloned();
        for from in 1..length {
            let to = from - 1;
            match self.array_data(id)?.get(from).cloned() {
                Some(value) => {
                    if self.array_data(id)?.get(to).is_none() {
                        return Err(self.throw_error(
                            ErrorKind::TypeError,
                            &format!("Cannot add property {to}, object is not extensible"),
                        ));
                    }
                    self.array_store(id, to, value)?;
                }
                None => self.array_remove_element(id, to)?,
            }
        }
        self.array_remove_element(id, length - 1)?;
        self.mutate_array(id, 0, |a| a.truncate_to(length - 1))?;
        Ok(first.unwrap_or(JsValue::Undefined))
    }

    /// `Array.prototype.unshift`: returns the new length.
    pub fn array_unshift(&mut self, id: ObjectId, values: &[JsValue]) -> JsResult<f64> {
        let length = self.array_data(id)?.length();
        if values.is_empty() {
            return Ok(f64::from(length));
        }
        self.check_can_add(id, length, values.len())?;
        let per_element = if self.array_data(id)?.is_sparse() {
            48
        } else {
            16
        };
        self.mutate_array(id, values.len() * per_element, |a| a.unshift_front(values))?;
        Ok(f64::from(self.array_data(id)?.length()))
    }

    /// Shared pre-checks for operations that add `count` elements: the array must be extensible
    /// and the new length must stay within `2^32 - 1`.
    fn check_can_add(&mut self, id: ObjectId, length: u32, count: usize) -> JsResult<()> {
        if !self.heap.get(id)?.extensible {
            return Err(self.throw_error(
                ErrorKind::TypeError,
                "Cannot add property, object is not extensible",
            ));
        }
        if u64::from(length) + count as u64 > u64::from(u32::MAX) {
            return Err(self.throw_range_error("Invalid array length"));
        }
        Ok(())
    }
}
