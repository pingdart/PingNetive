//! The object property protocol: reads, writes, deletion, descriptors, prototypes.
//!
//! Semantics follow ECMA-262 `OrdinaryGet`, `OrdinarySet`, `OrdinaryDelete`,
//! `ValidateAndApplyPropertyDescriptor` and `OrdinaryOwnPropertyKeys`, with these documented
//! limits:
//!
//! * No `Proxy` and no exotic objects other than arrays.
//! * Array elements are always plain writable/enumerable/configurable data properties. Defining
//!   an element with other attributes, or as an accessor, is reported as `Unsupported`. The array
//!   `length` is always writable; making it non-writable is `Unsupported`.
//! * `ToPrimitive` of an object is `Unsupported` (see `Realm::to_primitive`).
//! * Setting the prototype of an array to an object whose chain has indexed properties is
//!   `Unsupported`, because array mutators read holes as `undefined` without consulting indexed
//!   prototype properties.

use crate::equality::same_value;
use crate::error::{Abrupt, JsResult};
use crate::handle::ObjectId;
use crate::object::{HeapObject, ObjectKind, ProxyData};
use crate::property::{PropKey, Property, PropertyDescriptor, PropertySlot};
use crate::realm::Realm;
use crate::trace::Trace;
use crate::value::JsValue;

impl Realm {
    pub(crate) fn alloc(&mut self, object: HeapObject) -> JsResult<ObjectId> {
        let est = object
            .estimate()
            .saturating_add(self.heap.predict_slot_growth());
        let stats = self.heap.stats();
        let over_threshold =
            stats.live_objects >= self.next_gc_objects || stats.bytes_in_use >= self.next_gc_bytes;
        let would_hit_limit =
            stats.live_objects + 1 > stats.limits.max_objects || self.heap.check_room(est).is_err();
        if self.can_auto_gc() && (over_threshold || would_hit_limit) {
            let mark = self.roots.push_frame_mark();
            object.trace(&mut |child| self.roots.push_frame_value(JsValue::Object(child)));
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
        self.heap.allocate(object, true).map_err(Abrupt::from)
    }

    /// A new empty object whose prototype is `Object.prototype`.
    pub fn new_object(&mut self) -> JsResult<ObjectId> {
        let proto = Some(self.intrinsics.object_prototype);
        self.alloc(HeapObject::new(proto, ObjectKind::Ordinary))
    }

    /// A new empty object with an explicit prototype (`None` is a null prototype).
    pub fn new_object_with_prototype(&mut self, proto: Option<ObjectId>) -> JsResult<ObjectId> {
        if let Some(p) = proto {
            self.heap.get(p)?;
        }
        self.alloc(HeapObject::new(proto, ObjectKind::Ordinary))
    }

    /// Creates a `Proxy(target, handler)`.
    pub fn new_proxy(&mut self, target: ObjectId, handler: ObjectId) -> JsResult<ObjectId> {
        self.heap.get(target)?;
        self.heap.get(handler)?;
        self.alloc(HeapObject::new(
            None,
            ObjectKind::Proxy(ProxyData {
                target,
                handler,
                revoked: false,
            }),
        ))
    }

    /// Revokes a `Proxy` object.
    pub fn revoke_proxy(&mut self, id: ObjectId) -> JsResult<()> {
        if let ObjectKind::Proxy(p) = &mut self.heap.get_mut(id)?.kind {
            p.revoked = true;
        }
        Ok(())
    }

    pub(crate) fn proxy_parts(&mut self, id: ObjectId) -> JsResult<Option<(ObjectId, ObjectId)>> {
        match self.heap.get(id)?.kind {
            ObjectKind::Proxy(p) => {
                if p.revoked {
                    Err(self.throw_type_error(
                        "Cannot perform operation on a Proxy that has been revoked",
                    ))
                } else {
                    Ok(Some((p.target, p.handler)))
                }
            }
            _ => Ok(None),
        }
    }

    fn prop_key_to_js(&self, key: &PropKey) -> JsValue {
        match key {
            PropKey::String(s) => JsValue::String(s.clone()),
            PropKey::Index(i) => JsValue::string(&i.to_string()),
            PropKey::Symbol(s) => JsValue::Symbol(*s),
        }
    }

    fn is_callable_or_proxy(&self, val: &JsValue) -> JsResult<bool> {
        let JsValue::Object(id) = val else {
            return Ok(false);
        };
        let mut cur = *id;
        for _ in 0..32 {
            match self.heap.get(cur)?.kind {
                ObjectKind::Function(_) => return Ok(true),
                ObjectKind::Proxy(p) if !p.revoked => cur = p.target,
                _ => return Ok(false),
            }
        }
        Ok(false)
    }

    fn get_proxy_trap(&mut self, handler: ObjectId, trap_name: &str) -> JsResult<Option<JsValue>> {
        let val = self.get(handler, &PropKey::named(trap_name))?;
        match val {
            JsValue::Undefined | JsValue::Null => Ok(None),
            other => {
                if self.is_callable_or_proxy(&other)? {
                    Ok(Some(other))
                } else {
                    Err(self.throw_type_error(&format!(
                        "'{trap_name}' on proxy handler is not a function"
                    )))
                }
            }
        }
    }

    pub fn get_prototype_of(&self, id: ObjectId) -> JsResult<Option<ObjectId>> {
        Ok(self.heap.get(id)?.proto)
    }

    pub fn is_extensible(&self, id: ObjectId) -> JsResult<bool> {
        Ok(self.heap.get(id)?.extensible)
    }

    /// `Object.preventExtensions`.
    pub fn prevent_extensions(&mut self, id: ObjectId) -> JsResult<()> {
        self.heap.get_mut(id)?.extensible = false;
        Ok(())
    }

    /// `[[SetPrototypeOf]]`: `Ok(false)` when the object is not extensible or the change would
    /// create a cycle.
    pub fn set_prototype_of(&mut self, id: ObjectId, proto: Option<ObjectId>) -> JsResult<bool> {
        let (current, extensible, is_array) = {
            let o = self.heap.get(id)?;
            (o.proto, o.extensible, o.is_array())
        };
        if let Some(p) = proto {
            self.heap.get(p)?;
        }
        if current == proto {
            return Ok(true);
        }
        if !extensible {
            return Ok(false);
        }
        let mut cursor = proto;
        while let Some(p) = cursor {
            if p == id {
                return Ok(false);
            }
            let node = self.heap.get(p)?;
            if is_array {
                let indexed = node.props.has_indexed()
                    || matches!(&node.kind, ObjectKind::Array(a) if a.has_elements());
                if indexed {
                    return Err(Abrupt::unsupported(
                        "setting an array's prototype to an object that has indexed properties",
                    ));
                }
            }
            cursor = node.proto;
        }
        self.heap.get_mut(id)?.proto = proto;
        Ok(true)
    }

    /// The own property at `key`, including the virtual array elements and array `length`.
    pub fn get_own_property(&self, id: ObjectId, key: &PropKey) -> JsResult<Option<Property>> {
        let object = self.heap.get(id)?;
        if let ObjectKind::Array(array) = &object.kind {
            match key {
                PropKey::Index(i) => {
                    return Ok(array
                        .get(*i)
                        .map(|v| Property::data(v.clone(), true, true, true)));
                }
                k if k.is_length() => {
                    return Ok(Some(Property::data(
                        JsValue::Number(f64::from(array.length())),
                        true,
                        false,
                        false,
                    )));
                }
                _ => {}
            }
        }
        Ok(object.props.get(key).cloned())
    }

    /// `Object.getOwnPropertyDescriptor`.
    pub fn get_own_descriptor(
        &self,
        id: ObjectId,
        key: &PropKey,
    ) -> JsResult<Option<PropertyDescriptor>> {
        Ok(self
            .get_own_property(id, key)?
            .map(|p| PropertyDescriptor::from_property(&p)))
    }

    pub fn has_own_property(&self, id: ObjectId, key: &PropKey) -> JsResult<bool> {
        Ok(self.get_own_property(id, key)?.is_some())
    }

    /// The `in` operator: own or inherited.
    pub fn has_property(&self, id: ObjectId, key: &PropKey) -> JsResult<bool> {
        let mut cursor = Some(id);
        while let Some(current) = cursor {
            if self.get_own_property(current, key)?.is_some() {
                return Ok(true);
            }
            cursor = self.heap.get(current)?.proto;
        }
        Ok(false)
    }

    /// `[[Get]]`: walks the prototype chain; an accessor's getter runs with the original object
    /// as `this`. A missing property is `undefined`.
    pub fn get(&mut self, id: ObjectId, key: &PropKey) -> JsResult<JsValue> {
        self.get_with_receiver(id, key, JsValue::Object(id))
    }

    /// `[[Get]]` with an explicit `receiver` (used by `Proxy` and `Reflect.get`).
    pub fn get_with_receiver(
        &mut self,
        id: ObjectId,
        key: &PropKey,
        receiver: JsValue,
    ) -> JsResult<JsValue> {
        if let Some((target, handler)) = self.proxy_parts(id)? {
            if let Some(trap) = self.get_proxy_trap(handler, "get")? {
                let k = self.prop_key_to_js(key);
                return self.call(
                    &trap,
                    JsValue::Object(handler),
                    &[JsValue::Object(target), k, receiver],
                );
            }
            return self.get_with_receiver(target, key, receiver);
        }
        let mut cursor = id;
        loop {
            match self.get_own_property(cursor, key)? {
                Some(Property {
                    slot: PropertySlot::Data { value, .. },
                    ..
                }) => return Ok(value),
                Some(Property {
                    slot: PropertySlot::Accessor { get, .. },
                    ..
                }) => {
                    return match get {
                        Some(getter) => self.call(&JsValue::Object(getter), receiver, &[]),
                        None => Ok(JsValue::Undefined),
                    };
                }
                None => match self.heap.get(cursor)?.proto {
                    Some(parent) => cursor = parent,
                    None => return Ok(JsValue::Undefined),
                },
            }
        }
    }

    /// `[[HasProperty]]` (`key in obj` / `Reflect.has`), honoring `Proxy` `has` traps.
    pub fn has_property_mut(&mut self, id: ObjectId, key: &PropKey) -> JsResult<bool> {
        if let Some((target, handler)) = self.proxy_parts(id)? {
            if let Some(trap) = self.get_proxy_trap(handler, "has")? {
                let k = self.prop_key_to_js(key);
                let res = self.call(
                    &trap,
                    JsValue::Object(handler),
                    &[JsValue::Object(target), k],
                )?;
                return Ok(res.to_boolean());
            }
            return self.has_property_mut(target, key);
        }
        let mut cursor = id;
        loop {
            if self.get_own_property(cursor, key)?.is_some() {
                return Ok(true);
            }
            match self.heap.get(cursor)?.proto {
                Some(parent) => cursor = parent,
                None => return Ok(false),
            }
        }
    }

    /// `[[Set]]` with the object as its own receiver. `Ok(false)` means the assignment was
    /// rejected (a strict-mode caller throws `TypeError`; see [`Realm::put`]).
    pub fn set(&mut self, id: ObjectId, key: PropKey, value: JsValue) -> JsResult<bool> {
        self.set_with_receiver(id, key, value, JsValue::Object(id))
    }

    /// `[[Set]]` with an explicit `receiver` (used by `Proxy` and `Reflect.set`).
    pub fn set_with_receiver(
        &mut self,
        id: ObjectId,
        key: PropKey,
        value: JsValue,
        receiver: JsValue,
    ) -> JsResult<bool> {
        if let Some((target, handler)) = self.proxy_parts(id)? {
            if let Some(trap) = self.get_proxy_trap(handler, "set")? {
                let k = self.prop_key_to_js(&key);
                let res = self.call(
                    &trap,
                    JsValue::Object(handler),
                    &[JsValue::Object(target), k, value, receiver],
                )?;
                return Ok(res.to_boolean());
            }
            return self.set_with_receiver(target, key, value, receiver);
        }
        let recv_id = match receiver {
            JsValue::Object(rid) => rid,
            _ => id,
        };
        let mut holder = id;
        loop {
            match self.get_own_property(holder, &key)? {
                Some(prop) => {
                    return match prop.slot {
                        PropertySlot::Data {
                            writable: false, ..
                        } => Ok(false),
                        PropertySlot::Data { .. } => self.set_on_receiver(recv_id, key, value),
                        PropertySlot::Accessor { set: None, .. } => Ok(false),
                        PropertySlot::Accessor {
                            set: Some(setter), ..
                        } => {
                            self.call(&JsValue::Object(setter), receiver, &[value])?;
                            Ok(true)
                        }
                    };
                }
                None => match self.heap.get(holder)?.proto {
                    Some(parent) => holder = parent,
                    None => return self.set_on_receiver(recv_id, key, value),
                },
            }
        }
    }

    fn set_on_receiver(
        &mut self,
        receiver: ObjectId,
        key: PropKey,
        value: JsValue,
    ) -> JsResult<bool> {
        match self.get_own_property(receiver, &key)? {
            Some(existing) => match existing.slot {
                PropertySlot::Accessor { .. }
                | PropertySlot::Data {
                    writable: false, ..
                } => Ok(false),
                PropertySlot::Data { .. } => {
                    let desc = PropertyDescriptor {
                        value: Some(value),
                        ..Default::default()
                    };
                    self.define_own_property(receiver, key, desc)
                }
            },
            None => self.create_data_property(receiver, key, value),
        }
    }

    /// Strict-mode assignment: a rejected `[[Set]]` throws `TypeError`.
    pub fn put(&mut self, id: ObjectId, key: PropKey, value: JsValue) -> JsResult<()> {
        let shown = key.display();
        if self.set(id, key, value)? {
            Ok(())
        } else {
            Err(self.throw_type_error(&format!(
                "Cannot assign to read only property '{shown}' of object"
            )))
        }
    }

    pub fn create_data_property(
        &mut self,
        id: ObjectId,
        key: PropKey,
        value: JsValue,
    ) -> JsResult<bool> {
        self.define_own_property(id, key, PropertyDescriptor::data(value))
    }

    /// `[[DefineOwnProperty]]` (`Object.defineProperty` without the throwing wrapper).
    pub fn define_own_property(
        &mut self,
        id: ObjectId,
        key: PropKey,
        desc: PropertyDescriptor,
    ) -> JsResult<bool> {
        if let Some((target, _)) = self.proxy_parts(id)? {
            return self.define_own_property(target, key, desc);
        }
        if desc.is_accessor_descriptor() && desc.is_data_descriptor() {
            return Err(self.throw_type_error(
                "Invalid property descriptor. Cannot both specify accessors and a value or writable attribute",
            ));
        }
        if self.heap.get(id)?.is_array() {
            return self.array_define(id, key, desc);
        }
        self.ordinary_define(id, key, desc)
    }

    /// Like [`Realm::define_own_property`] but throws `TypeError` when the definition is rejected.
    pub fn define_property_strict(
        &mut self,
        id: ObjectId,
        key: PropKey,
        desc: PropertyDescriptor,
    ) -> JsResult<()> {
        let shown = key.display();
        if self.define_own_property(id, key, desc)? {
            Ok(())
        } else {
            Err(self.throw_type_error(&format!("Cannot redefine property: {shown}")))
        }
    }

    pub(crate) fn ordinary_define(
        &mut self,
        id: ObjectId,
        key: PropKey,
        desc: PropertyDescriptor,
    ) -> JsResult<bool> {
        let (current, extensible) = {
            let o = self.heap.get(id)?;
            (o.props.get(&key).cloned(), o.extensible)
        };
        let Some(current) = current else {
            if !extensible {
                return Ok(false);
            }
            let enumerable = desc.enumerable.unwrap_or(false);
            let configurable = desc.configurable.unwrap_or(false);
            let property = if desc.is_accessor_descriptor() {
                Property {
                    slot: PropertySlot::Accessor {
                        get: desc.get.flatten(),
                        set: desc.set.flatten(),
                    },
                    enumerable,
                    configurable,
                }
            } else {
                Property::data(
                    desc.value.unwrap_or(JsValue::Undefined),
                    desc.writable.unwrap_or(false),
                    enumerable,
                    configurable,
                )
            };
            let predicted = self
                .heap
                .get(id)?
                .props
                .predict_insert_growth(&key, &property);
            if self.heap.check_room(predicted).is_err() && self.can_auto_gc() {
                let mark = self.roots.push_frame_mark();
                self.roots.push_frame_value(JsValue::Object(id));
                match &property.slot {
                    PropertySlot::Data { value, .. } => self.roots.push_frame_value(value.clone()),
                    PropertySlot::Accessor { get, set } => {
                        if let Some(g) = get {
                            self.roots.push_frame_value(JsValue::Object(*g));
                        }
                        if let Some(s) = set {
                            self.roots.push_frame_value(JsValue::Object(*s));
                        }
                    }
                }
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
            self.heap.get_mut(id)?.props.insert(key, property);
            self.heap.sync_object_bytes(id)?;
            return Ok(true);
        };

        if desc.is_empty() {
            return Ok(true);
        }
        if !current.configurable {
            if desc.configurable == Some(true) {
                return Ok(false);
            }
            if desc.enumerable.is_some_and(|e| e != current.enumerable) {
                return Ok(false);
            }
            if !desc.is_generic_descriptor()
                && desc.is_accessor_descriptor() != current.is_accessor()
            {
                return Ok(false);
            }
            match &current.slot {
                PropertySlot::Accessor { get, set } => {
                    if desc.get.is_some_and(|g| g != *get) || desc.set.is_some_and(|s| s != *set) {
                        return Ok(false);
                    }
                }
                PropertySlot::Data {
                    value,
                    writable: false,
                } => {
                    if desc.writable == Some(true) {
                        return Ok(false);
                    }
                    if desc.value.as_ref().is_some_and(|v| !same_value(v, value)) {
                        return Ok(false);
                    }
                }
                PropertySlot::Data { .. } => {}
            }
        }

        let mut updated = current.clone();
        if !desc.is_generic_descriptor() && desc.is_accessor_descriptor() != current.is_accessor() {
            updated.slot = if desc.is_accessor_descriptor() {
                PropertySlot::Accessor {
                    get: None,
                    set: None,
                }
            } else {
                PropertySlot::Data {
                    value: JsValue::Undefined,
                    writable: false,
                }
            };
        }
        match &mut updated.slot {
            PropertySlot::Data { value, writable } => {
                if let Some(v) = desc.value {
                    *value = v;
                }
                if let Some(w) = desc.writable {
                    *writable = w;
                }
            }
            PropertySlot::Accessor { get, set } => {
                if let Some(g) = desc.get {
                    *get = g;
                }
                if let Some(s) = desc.set {
                    *set = s;
                }
            }
        }
        if let Some(e) = desc.enumerable {
            updated.enumerable = e;
        }
        if let Some(c) = desc.configurable {
            updated.configurable = c;
        }
        self.heap.get_mut(id)?.props.insert(key, updated);
        Ok(true)
    }

    /// `[[Delete]]`: `Ok(false)` for a non-configurable property.
    pub fn delete(&mut self, id: ObjectId, key: &PropKey) -> JsResult<bool> {
        if let Some((target, handler)) = self.proxy_parts(id)? {
            if let Some(trap) = self.get_proxy_trap(handler, "deleteProperty")? {
                let k = self.prop_key_to_js(key);
                let res = self.call(
                    &trap,
                    JsValue::Object(handler),
                    &[JsValue::Object(target), k],
                )?;
                return Ok(res.to_boolean());
            }
            return self.delete(target, key);
        }
        let Some(existing) = self.get_own_property(id, key)? else {
            return Ok(true);
        };
        if !existing.configurable {
            return Ok(false);
        }
        if self.heap.get(id)?.is_array() {
            if let PropKey::Index(i) = key {
                self.array_remove_element(id, *i)?;
                return Ok(true);
            }
        }
        if self.heap.get_mut(id)?.props.remove(key).is_some() {
            self.heap.sync_object_bytes(id)?;
        }
        Ok(true)
    }

    /// Strict-mode `delete`: a non-configurable property throws `TypeError`.
    pub fn delete_strict(&mut self, id: ObjectId, key: &PropKey) -> JsResult<bool> {
        if self.delete(id, key)? {
            Ok(true)
        } else {
            let shown = key.display();
            Err(self.throw_type_error(&format!("Cannot delete property '{shown}'")))
        }
    }

    /// `[[OwnPropertyKeys]]`: array indices ascending, then strings in insertion order, then
    /// symbols in insertion order. For arrays `length` follows the indices.
    pub fn own_keys(&self, id: ObjectId) -> JsResult<Vec<PropKey>> {
        let object = self.heap.get(id)?;
        let mut keys = Vec::new();
        if let ObjectKind::Array(array) = &object.kind {
            keys.extend(array.indices().into_iter().map(PropKey::Index));
            keys.push(PropKey::named("length"));
        }
        // Non-array objects keep their indexed keys inside the property map (already first).
        keys.extend(object.props.ordered_keys());
        Ok(keys)
    }

    /// `Object.keys`: enumerable own string-keyed properties, in `own_keys` order.
    pub fn enumerable_own_keys(&self, id: ObjectId) -> JsResult<Vec<PropKey>> {
        let mut out = Vec::new();
        for key in self.own_keys(id)? {
            if key.is_symbol() {
                continue;
            }
            if self
                .get_own_property(id, &key)?
                .is_some_and(|p| p.enumerable)
            {
                out.push(key);
            }
        }
        Ok(out)
    }
}
