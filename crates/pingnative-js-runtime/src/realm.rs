//! The realm: one heap plus the semantics that act on it.
//!
//! # Ownership and threading
//!
//! A `Realm` is `Send` but deliberately **not** `Sync`. It can be moved between threads (the
//! engine is created on one thread and used on another on Android), but it is never shared:
//! every operation takes `&self` or `&mut self`, so at most one thread touches it at a time and
//! exclusivity is enforced by the borrow checker. To share a realm between threads wrap it in a
//! `Mutex`; no handle, value or callback ever carries a pointer into the heap.
//!
//! Native callbacks receive `&mut Realm`, so they cannot hold references into the heap across a
//! call; object handles are plain `Copy` ids that the realm re-validates on every use.
//!
//! JavaScript never runs on host worker threads. A worker produces plain data that the owner of
//! the realm turns into heap values.

use std::cell::Cell;
use std::marker::PhantomData;

use crate::equality::ObjectCoercion;
use crate::error::{codes, Abrupt, ErrorKind, JsResult};
use crate::gc::{
    GcConfig, GcError, GcReport, GcSuppressGuard, RootId, RootKind, RootScope, RootTable,
    WeakTracer,
};
use crate::handle::{ObjectId, RealmId, RealmIdentityExhausted, SymbolId};
use crate::heap::{HeapStats, JsHeap, Limits};
use crate::object::{HeapObject, ObjectKind};
use crate::property::{PropKey, Property};
use crate::string::JsString;
use crate::value::{JsValue, PrimitiveHint};

/// Realm configuration.
#[derive(Clone, Copy, Debug)]
pub struct RealmConfig {
    pub limits: Limits,
    pub gc: GcConfig,
    /// Maximum nesting of native calls before a `RangeError` (`PING-E1315`) is thrown.
    ///
    /// The default (1000) is a proposal that has not been tied to real native stack usage; hosts
    /// with small thread stacks should measure before raising it.
    pub max_call_depth: u32,
}

impl Default for RealmConfig {
    fn default() -> Self {
        RealmConfig {
            limits: Limits::default(),
            gc: GcConfig::default(),
            max_call_depth: 1000,
        }
    }
}

/// The realm's built-in prototype objects. They are created empty: built-in *methods*
/// (`Array.prototype.map`, …) arrive with generated-code integration.
#[derive(Clone, Copy, Debug)]
pub struct Intrinsics {
    pub object_prototype: ObjectId,
    pub function_prototype: ObjectId,
    pub array_prototype: ObjectId,
    pub error_prototype: ObjectId,
    pub type_error_prototype: ObjectId,
    pub range_error_prototype: ObjectId,
    pub reference_error_prototype: ObjectId,
    pub syntax_error_prototype: ObjectId,
    pub map_prototype: ObjectId,
    pub set_prototype: ObjectId,
    pub weak_map_prototype: ObjectId,
    pub weak_set_prototype: ObjectId,
    pub iterator_prototype: ObjectId,
    pub module_env: ObjectId,
    pub to_primitive_symbol: SymbolId,
}

impl Intrinsics {
    pub fn error_prototype_for(&self, kind: ErrorKind) -> ObjectId {
        match kind {
            ErrorKind::Error => self.error_prototype,
            ErrorKind::TypeError => self.type_error_prototype,
            ErrorKind::RangeError => self.range_error_prototype,
            ErrorKind::ReferenceError => self.reference_error_prototype,
            ErrorKind::SyntaxError => self.syntax_error_prototype,
        }
    }
}

/// A statically compiled native function body, called by the realm. Registered once per realm;
/// it receives the realm exclusively, so it may allocate and mutate freely.
pub type NativeDispatch = fn(&mut Realm, &crate::functions::CallContext<'_>) -> JsResult<JsValue>;

/// One JavaScript realm.
pub struct Realm {
    pub(crate) id: RealmId,
    pub(crate) heap: JsHeap,
    pub(crate) symbols: Vec<Option<JsString>>,
    pub(crate) symbol_registry: std::collections::HashMap<JsString, SymbolId>,
    pub(crate) intrinsics: Intrinsics,
    pub(crate) roots: RootTable,
    pub(crate) gc_config: GcConfig,
    pub(crate) next_gc_objects: usize,
    pub(crate) next_gc_bytes: usize,
    pub(crate) gc_in_progress: bool,
    pub(crate) gc_suppress_depth: u32,
    pub(crate) dispatcher: Option<NativeDispatch>,
    pub(crate) call_depth: u32,
    pub(crate) max_call_depth: u32,
    /// `Cell<()>` is `Send` but not `Sync`; it makes the whole realm `!Sync`.
    _not_sync: PhantomData<Cell<()>>,
}

impl Default for Realm {
    fn default() -> Self {
        Self::new()
    }
}

impl Realm {
    pub fn new() -> Self {
        Self::try_new().expect("realm identity space exhausted")
    }

    pub fn try_new() -> Result<Self, RealmIdentityExhausted> {
        Self::try_with_config(RealmConfig::default())
    }

    pub fn with_config(config: RealmConfig) -> Self {
        Self::try_with_config(config).expect("realm identity space exhausted")
    }

    pub fn try_with_config(config: RealmConfig) -> Result<Self, RealmIdentityExhausted> {
        let id = RealmId::try_fresh()?;
        let mut heap = JsHeap::new(id, config.limits);
        let mut alloc = |proto: Option<ObjectId>, kind: ObjectKind| {
            heap.allocate(HeapObject::new(proto, kind), false)
                .expect("realm intrinsics are allocated without limits")
        };
        let object_prototype = alloc(None, ObjectKind::Ordinary);
        let function_prototype = alloc(Some(object_prototype), ObjectKind::Ordinary);
        // `Array.prototype` is itself an array exotic object.
        let array_prototype = alloc(
            Some(object_prototype),
            ObjectKind::Array(crate::object::ArrayData::from_values(Vec::new())),
        );
        let error_prototype = alloc(Some(object_prototype), ObjectKind::Ordinary);
        let type_error_prototype = alloc(Some(error_prototype), ObjectKind::Ordinary);
        let range_error_prototype = alloc(Some(error_prototype), ObjectKind::Ordinary);
        let reference_error_prototype = alloc(Some(error_prototype), ObjectKind::Ordinary);
        let syntax_error_prototype = alloc(Some(error_prototype), ObjectKind::Ordinary);
        let map_prototype = alloc(Some(object_prototype), ObjectKind::Ordinary);
        let set_prototype = alloc(Some(object_prototype), ObjectKind::Ordinary);
        let weak_map_prototype = alloc(Some(object_prototype), ObjectKind::Ordinary);
        let weak_set_prototype = alloc(Some(object_prototype), ObjectKind::Ordinary);
        let iterator_prototype = alloc(Some(object_prototype), ObjectKind::Ordinary);
        let module_env = alloc(None, ObjectKind::Ordinary);
        let intrinsics = Intrinsics {
            object_prototype,
            function_prototype,
            array_prototype,
            error_prototype,
            type_error_prototype,
            range_error_prototype,
            reference_error_prototype,
            syntax_error_prototype,
            map_prototype,
            set_prototype,
            weak_map_prototype,
            weak_set_prototype,
            iterator_prototype,
            module_env,
            to_primitive_symbol: SymbolId(0),
        };
        let mut realm = Realm {
            id,
            heap,
            symbols: vec![Some(JsString::new("Symbol.toPrimitive"))],
            symbol_registry: std::collections::HashMap::new(),
            intrinsics,
            roots: RootTable::default(),
            gc_config: config.gc,
            next_gc_objects: config.gc.initial_object_threshold.max(1),
            next_gc_bytes: config.gc.initial_byte_threshold.max(1),
            gc_in_progress: false,
            gc_suppress_depth: 0,
            dispatcher: None,
            call_depth: 0,
            max_call_depth: config.max_call_depth,
            _not_sync: PhantomData,
        };
        for (proto, kind) in [
            (error_prototype, ErrorKind::Error),
            (type_error_prototype, ErrorKind::TypeError),
            (range_error_prototype, ErrorKind::RangeError),
            (reference_error_prototype, ErrorKind::ReferenceError),
            (syntax_error_prototype, ErrorKind::SyntaxError),
        ] {
            realm
                .define_builtin(proto, "name", JsValue::string(kind.name()))
                .expect("intrinsic properties are defined without limits");
            realm
                .define_builtin(proto, "message", JsValue::string(""))
                .expect("intrinsic properties are defined without limits");
        }
        // `Function.prototype` has its own `length` (0) and `name` (""), non-writable,
        // non-enumerable and configurable, which functions inherit once their own are deleted.
        for (name, value) in [
            ("length", JsValue::Number(0.0)),
            ("name", JsValue::string("")),
        ] {
            realm
                .define_builtin_property(
                    function_prototype,
                    name,
                    Property::data(value, false, false, true),
                )
                .expect("intrinsic properties are defined without limits");
        }
        Ok(realm)
    }

    pub fn id(&self) -> RealmId {
        self.id
    }

    /// Read-only view of the heap (lookup, statistics, handle enumeration).
    pub fn heap(&self) -> &JsHeap {
        &self.heap
    }

    pub fn stats(&self) -> HeapStats {
        self.heap.stats()
    }

    pub fn gc_config(&self) -> GcConfig {
        self.gc_config
    }

    pub fn set_gc_config(&mut self, config: GcConfig) {
        self.gc_config = config;
        self.next_gc_objects = config.initial_object_threshold.max(1);
        self.next_gc_bytes = config.initial_byte_threshold.max(1);
    }

    pub fn root_counts(&self) -> (usize, usize) {
        (self.roots.persistent_count(), self.roots.frame_count())
    }

    /// Registers a persistent root (module binding, React state, event listener, async callback).
    pub fn add_root(&mut self, value: JsValue, kind: RootKind) -> RootId {
        let root_id = self.roots.add(self.id, value, kind);
        self.heap.set_roots_bytes(self.roots.bytes());
        root_id
    }

    /// Convenience for rooting an [`ObjectId`] as a persistent root.
    pub fn root_object(&mut self, id: ObjectId, kind: RootKind) -> RootId {
        self.add_root(JsValue::Object(id), kind)
    }

    /// Updates the value stored in an existing persistent root.
    pub fn update_root(&mut self, id: RootId, value: JsValue) -> Result<(), GcError> {
        self.roots.update(self.id, id, value)
    }

    /// Unregisters a persistent root, returning its stored value.
    pub fn remove_root(&mut self, id: RootId) -> Result<JsValue, GcError> {
        let v = self.roots.remove(self.id, id)?;
        self.heap.set_roots_bytes(self.roots.bytes());
        Ok(v)
    }

    /// Opens an RAII scope for stack-disciplined temporary roots.
    pub fn root_scope(&mut self) -> RootScope<'_> {
        RootScope::new(self)
    }

    /// Runs `f` inside an RAII temporary root scope.
    pub fn with_root_scope<R>(&mut self, f: impl FnOnce(&mut RootScope<'_>) -> R) -> R {
        let mut scope = RootScope::new(self);
        f(&mut scope)
    }

    /// Suppresses automatic garbage collection while the returned guard is alive.
    pub fn suppress_gc(&mut self) -> GcSuppressGuard<'_> {
        GcSuppressGuard::new(self)
    }

    pub fn is_gc_suppressed(&self) -> bool {
        self.gc_suppress_depth > 0
    }

    pub(crate) fn can_auto_gc(&self) -> bool {
        self.gc_config.auto_collect && !self.gc_in_progress && self.gc_suppress_depth == 0
    }

    /// Runs a full stop-the-world mark-and-sweep collection from all intrinsic, persistent, and
    /// active frame roots.
    pub fn collect_garbage(&mut self) -> Result<GcReport, GcError> {
        self.collect_garbage_with_weak(None)
    }

    /// Runs a full mark-and-sweep collection with an optional weak-reference / ephemeron tracer.
    pub fn collect_garbage_with_weak(
        &mut self,
        weak: Option<&mut dyn WeakTracer>,
    ) -> Result<GcReport, GcError> {
        if self.gc_in_progress {
            return Err(GcError::NestedCollection);
        }
        self.gc_in_progress = true;
        let mut root_ids = vec![
            self.intrinsics.object_prototype,
            self.intrinsics.function_prototype,
            self.intrinsics.array_prototype,
            self.intrinsics.error_prototype,
            self.intrinsics.type_error_prototype,
            self.intrinsics.range_error_prototype,
            self.intrinsics.reference_error_prototype,
            self.intrinsics.syntax_error_prototype,
            self.intrinsics.map_prototype,
            self.intrinsics.set_prototype,
            self.intrinsics.weak_map_prototype,
            self.intrinsics.weak_set_prototype,
            self.intrinsics.iterator_prototype,
            self.intrinsics.module_env,
        ];
        self.roots.collect_root_objects(&mut root_ids);
        let roots_bytes = self.roots.bytes();
        let max_pause = self.gc_config.max_pause_budget_ns;
        let result = self
            .heap
            .collect_with_roots(&root_ids, roots_bytes, weak, max_pause);
        self.gc_in_progress = false;
        let report = result?;
        if self.heap.total_bytes_in_use() > self.heap.limits().max_bytes {
            self.roots.shrink_frame_if_empty();
            self.heap.set_roots_bytes(self.roots.bytes());
        }
        let pct = self.gc_config.growth_factor_percent.max(100);
        self.next_gc_objects = (report.live_objects.saturating_mul(pct) / 100)
            .max(self.gc_config.initial_object_threshold)
            .max(1);
        self.next_gc_bytes = (report.live_bytes.saturating_mul(pct) / 100)
            .max(self.gc_config.initial_byte_threshold)
            .max(1);
        Ok(report)
    }

    /// Safe point: triggers automatic collection if thresholds are reached and GC is not suppressed.
    pub fn safepoint(&mut self) -> Result<Option<GcReport>, GcError> {
        if !self.can_auto_gc() {
            return Ok(None);
        }
        let stats = self.heap.stats();
        if stats.live_objects >= self.next_gc_objects || stats.bytes_in_use >= self.next_gc_bytes {
            self.collect_garbage().map(Some)
        } else {
            Ok(None)
        }
    }

    pub fn intrinsics(&self) -> &Intrinsics {
        &self.intrinsics
    }

    /// Controlled deallocation: frees exactly this object. The caller guarantees that nothing
    /// live still refers to it; afterwards every handle to it is stale and is rejected with
    /// `HeapError::Stale`. Intended for the tracing collector (M3), and for tests.
    pub fn free_object(&mut self, id: ObjectId) -> JsResult<()> {
        self.heap.deallocate(id).map_err(Abrupt::from)
    }

    /// Defines a non-enumerable, writable, configurable data property without a limit check.
    /// Used for realm intrinsics and for error objects raised because a limit was reached.
    pub(crate) fn define_builtin(
        &mut self,
        id: ObjectId,
        name: &str,
        value: JsValue,
    ) -> Result<(), Abrupt> {
        self.define_builtin_property(id, name, Property::data(value, true, false, true))
    }

    pub(crate) fn define_builtin_property(
        &mut self,
        id: ObjectId,
        name: &str,
        property: Property,
    ) -> Result<(), Abrupt> {
        self.heap
            .get_mut(id)?
            .props
            .insert(PropKey::named(name), property);
        self.heap.sync_object_bytes(id)?;
        Ok(())
    }

    /// Creates a new symbol. Symbols are unique per realm.
    pub fn new_symbol(&mut self, description: Option<JsString>) -> SymbolId {
        let id = SymbolId(self.symbols.len() as u32);
        self.symbols.push(description);
        id
    }

    /// Global symbol registry (`Symbol.for(key)`).
    pub fn symbol_for(&mut self, key: JsString) -> SymbolId {
        if let Some(&existing) = self.symbol_registry.get(&key) {
            return existing;
        }
        let id = self.new_symbol(Some(key.clone()));
        self.symbol_registry.insert(key, id);
        id
    }

    pub fn symbol_key_for(&self, symbol: SymbolId) -> Option<&JsString> {
        self.symbol_registry
            .iter()
            .find_map(|(k, &v)| if v == symbol { Some(k) } else { None })
    }

    pub fn symbol_description(&self, symbol: SymbolId) -> Option<&JsString> {
        self.symbols.get(symbol.0 as usize).and_then(Option::as_ref)
    }

    /// `typeof` for any value; objects are `"function"` when callable.
    pub fn type_of(&self, value: &JsValue) -> JsResult<&'static str> {
        match value {
            JsValue::Object(id) => Ok(if self.heap.get(*id)?.is_callable() {
                "function"
            } else {
                "object"
            }),
            other => Ok(other.type_of_primitive().unwrap_or("object")),
        }
    }

    /// Creates an error object. The allocation bypasses the heap limits so that a limit error can
    /// itself be reported.
    pub fn new_error(
        &mut self,
        kind: ErrorKind,
        message: &str,
        code: Option<&str>,
    ) -> JsResult<ObjectId> {
        let proto = self.intrinsics.error_prototype_for(kind);
        let id = self
            .heap
            .allocate(HeapObject::new(Some(proto), ObjectKind::Error(kind)), false)?;
        let mark = self.roots.push_frame_mark();
        self.roots.push_frame_value(JsValue::Object(id));
        let res = (|| {
            self.define_builtin(id, "message", JsValue::string(message))?;
            if let Some(code) = code {
                self.define_builtin(id, "code", JsValue::string(code))?;
            }
            Ok(id)
        })();
        self.roots.pop_frame_mark(mark);
        res
    }

    /// A thrown JavaScript exception of the given kind (or the allocation failure, if any).
    pub fn throw_error(&mut self, kind: ErrorKind, message: &str) -> Abrupt {
        match self.new_error(kind, message, None) {
            Ok(id) => Abrupt::Throw(JsValue::Object(id)),
            Err(e) => e,
        }
    }

    pub fn throw_type_error(&mut self, message: &str) -> Abrupt {
        self.throw_error(ErrorKind::TypeError, message)
    }

    pub fn throw_range_error(&mut self, message: &str) -> Abrupt {
        self.throw_error(ErrorKind::RangeError, message)
    }

    pub(crate) fn throw_with_code(&mut self, kind: ErrorKind, message: &str, code: &str) -> Abrupt {
        match self.new_error(kind, message, Some(code)) {
            Ok(id) => Abrupt::Throw(JsValue::Object(id)),
            Err(e) => e,
        }
    }

    /// Converts an interruption into the JavaScript exception a `catch` block would observe.
    ///
    /// * `Throw` passes through.
    /// * `Unsupported` becomes a `TypeError` whose `code` is `PING-E1310`.
    /// * `MemoryLimit` becomes a `RangeError` whose `code` is `PING-E1314`.
    /// * `InvalidHandle` is an engine bug and is returned unchanged: JavaScript can never catch it.
    pub fn into_exception(&mut self, abrupt: Abrupt) -> Result<JsValue, Abrupt> {
        match abrupt {
            Abrupt::Throw(v) => Ok(v),
            Abrupt::Unsupported(u) => {
                let message = format!("unsupported operation: {}", u.operation);
                let id = self.new_error(ErrorKind::TypeError, &message, Some(u.code))?;
                Ok(JsValue::Object(id))
            }
            Abrupt::MemoryLimit(m) => {
                let id = self.new_error(
                    ErrorKind::RangeError,
                    &m.to_string(),
                    Some(codes::MEMORY_LIMIT),
                )?;
                Ok(JsValue::Object(id))
            }
            Abrupt::InvalidHandle(e) => Err(Abrupt::InvalidHandle(e)),
        }
    }
}

/// `ToPrimitive` for objects needs `valueOf`/`toString` dispatch, which depends on built-in
/// methods that arrive later. Until then it is reported explicitly instead of guessing.
impl ObjectCoercion for Realm {
    type Error = Abrupt;

    fn to_primitive(&mut self, _object: ObjectId, _hint: PrimitiveHint) -> Result<JsValue, Abrupt> {
        Err(Abrupt::unsupported(
            "ToPrimitive of an object (valueOf/toString dispatch is not implemented yet)",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_collection_is_rejected() {
        let mut realm = Realm::new();
        realm.gc_in_progress = true;
        assert_eq!(
            realm.collect_garbage().unwrap_err(),
            GcError::NestedCollection
        );
        realm.gc_in_progress = false;
        assert!(realm.collect_garbage().is_ok());
    }
}
