//! Tracing mark-and-sweep garbage collector, root management, and scheduling.
//!
//! All collection is safe Rust (`#![forbid(unsafe_code)]`), uses an iterative marking worklist
//! (no recursion), and operates only at defined safe points (explicit calls, allocation/growth
//! pressure, or `Realm::safepoint`).

use std::fmt;

use crate::error::HeapError;
use crate::handle::{ObjectId, RealmId};
use crate::realm::Realm;
use crate::value::JsValue;

/// Categories of roots for integration contracts (AOT frames, React state, async callbacks).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RootKind {
    Module,
    ReactState,
    HookFrame,
    Closure,
    EventListener,
    DomRef,
    PromiseCallback,
    AsyncRequest,
    Host,
}

/// Generational handle to a persistent root registered with a [`Realm`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RootId {
    pub(crate) realm: RealmId,
    pub(crate) index: u32,
    pub(crate) generation: u32,
}

impl RootId {
    pub const fn realm(self) -> RealmId {
        self.realm
    }
}

/// Errors raised by garbage collection or root management.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GcError {
    /// A collection was triggered re-entrantly while another collection was already running.
    NestedCollection,
    /// A root handle was stale, double-removed, or belonged to another realm.
    InvalidRoot(RootId),
    /// An invalid or foreign object handle was encountered in the root set or heap graph.
    InvalidHandle(HeapError),
}

impl fmt::Display for GcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GcError::NestedCollection => write!(f, "nested garbage collection is forbidden"),
            GcError::InvalidRoot(r) => write!(
                f,
                "invalid root handle (realm {}, index {}, generation {})",
                r.realm.raw(),
                r.index,
                r.generation
            ),
            GcError::InvalidHandle(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for GcError {}

impl From<HeapError> for GcError {
    fn from(e: HeapError) -> Self {
        GcError::InvalidHandle(e)
    }
}

/// Garbage collector scheduling and pause-budget configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GcConfig {
    /// Whether allocation and growth paths automatically collect when thresholds or limits hit.
    pub auto_collect: bool,
    /// Initial live-object threshold before the first automatic collection.
    pub initial_object_threshold: usize,
    /// Initial accounted-byte threshold before the first automatic collection.
    pub initial_byte_threshold: usize,
    /// Threshold growth factor in percent after each collection (e.g. 200 = 2.0x surviving).
    pub growth_factor_percent: usize,
    /// Optional pause-time budget in nanoseconds for telemetry (`exceeded_pause_budget`).
    pub max_pause_budget_ns: Option<u64>,
}

impl Default for GcConfig {
    fn default() -> Self {
        GcConfig {
            auto_collect: true,
            initial_object_threshold: 4096,
            initial_byte_threshold: 1024 * 1024,
            growth_factor_percent: 200,
            max_pause_budget_ns: Some(8_000_000),
        }
    }
}

/// Summary of one mark-and-sweep collection cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GcReport {
    pub reclaimed_objects: usize,
    pub reclaimed_bytes: usize,
    pub live_objects: usize,
    pub live_bytes: usize,
    pub mark_ns: u64,
    pub sweep_ns: u64,
    pub total_ns: u64,
    pub exceeded_pause_budget: bool,
}

/// Ephemeron / weak-reference hook for future M4 `WeakMap` and `WeakSet` support.
///
/// Implementations must NOT treat weak keys as strong roots: `trace_ephemerons` is called after
/// strong marking reaches a fixpoint and may mark values only when their weak key is already
/// strongly marked (`is_marked(key)`).
pub trait WeakTracer {
    /// Marks any ephemeron values whose keys are already marked. Returns `true` if at least
    /// one new object was marked (requiring another strong-mark drain for fixed-point).
    fn trace_ephemerons(
        &mut self,
        is_marked: &dyn Fn(ObjectId) -> bool,
        mark: &mut dyn FnMut(ObjectId),
    ) -> bool;

    /// Prunes weak entries whose targets/keys were not marked, prior to slot sweeping.
    fn sweep_weak(&mut self, is_marked: &dyn Fn(ObjectId) -> bool);
}

#[derive(Clone, Debug)]
struct RootSlot {
    generation: u32,
    entry: Option<(JsValue, RootKind)>,
}

/// Owns persistent roots (module globals, React state, listeners, async callbacks) and
/// stack-disciplined native frame roots (arguments, locals, temporaries).
#[derive(Debug, Default)]
pub(crate) struct RootTable {
    persistent: Vec<RootSlot>,
    free: Vec<u32>,
    frame_roots: Vec<JsValue>,
}

impl RootTable {
    pub(crate) fn add(&mut self, realm: RealmId, value: JsValue, kind: RootKind) -> RootId {
        if let Some(index) = self.free.pop() {
            let slot = &mut self.persistent[index as usize];
            slot.entry = Some((value, kind));
            RootId {
                realm,
                index,
                generation: slot.generation,
            }
        } else {
            let index = self.persistent.len() as u32;
            self.persistent.push(RootSlot {
                generation: 0,
                entry: Some((value, kind)),
            });
            RootId {
                realm,
                index,
                generation: 0,
            }
        }
    }

    pub(crate) fn remove(&mut self, realm: RealmId, id: RootId) -> Result<JsValue, GcError> {
        if id.realm != realm {
            return Err(GcError::InvalidRoot(id));
        }
        let Some(slot) = self.persistent.get_mut(id.index as usize) else {
            return Err(GcError::InvalidRoot(id));
        };
        if slot.generation != id.generation {
            return Err(GcError::InvalidRoot(id));
        }
        let Some((val, _)) = slot.entry.take() else {
            return Err(GcError::InvalidRoot(id));
        };
        if slot.generation < u32::MAX {
            slot.generation += 1;
            self.free.push(id.index);
        }
        Ok(val)
    }

    pub(crate) fn update(
        &mut self,
        realm: RealmId,
        id: RootId,
        value: JsValue,
    ) -> Result<(), GcError> {
        if id.realm != realm {
            return Err(GcError::InvalidRoot(id));
        }
        let Some(slot) = self.persistent.get_mut(id.index as usize) else {
            return Err(GcError::InvalidRoot(id));
        };
        if slot.generation != id.generation {
            return Err(GcError::InvalidRoot(id));
        }
        let Some((_, kind)) = slot.entry.as_ref().map(|(_, k)| ((), *k)) else {
            return Err(GcError::InvalidRoot(id));
        };
        slot.entry = Some((value, kind));
        Ok(())
    }

    pub(crate) fn push_frame_mark(&self) -> usize {
        self.frame_roots.len()
    }

    pub(crate) fn push_frame_value(&mut self, value: JsValue) {
        self.frame_roots.push(value);
    }

    pub(crate) fn pop_frame_mark(&mut self, mark: usize) {
        self.frame_roots.truncate(mark);
    }

    pub(crate) fn shrink_frame_if_empty(&mut self) {
        if self.frame_roots.is_empty() {
            self.frame_roots.shrink_to_fit();
        }
    }

    pub(crate) fn persistent_count(&self) -> usize {
        self.persistent.iter().filter(|s| s.entry.is_some()).count()
    }

    pub(crate) fn frame_count(&self) -> usize {
        self.frame_roots.len()
    }

    pub(crate) fn collect_root_objects(&self, out: &mut Vec<ObjectId>) {
        for slot in &self.persistent {
            if let Some((JsValue::Object(id), _)) = &slot.entry {
                out.push(*id);
            }
        }
        for val in &self.frame_roots {
            if let JsValue::Object(id) = val {
                out.push(*id);
            }
        }
    }

    pub(crate) fn bytes(&self) -> usize {
        let p = self.persistent.capacity() * std::mem::size_of::<RootSlot>();
        let f = self.free.capacity() * std::mem::size_of::<u32>();
        let fr = self.frame_roots.capacity() * std::mem::size_of::<JsValue>();
        p + f + fr
    }
}

/// RAII scope for temporary native stack roots (locals, arguments, temporaries).
/// All values rooted through this scope are automatically unrooted on drop.
pub struct RootScope<'a> {
    realm: &'a mut Realm,
    mark: usize,
}

impl<'a> RootScope<'a> {
    pub(crate) fn new(realm: &'a mut Realm) -> Self {
        let mark = realm.roots.push_frame_mark();
        RootScope { realm, mark }
    }

    pub fn realm(&mut self) -> &mut Realm {
        self.realm
    }

    pub fn root_value(&mut self, value: JsValue) {
        self.realm.roots.push_frame_value(value);
    }

    pub fn root_object(&mut self, id: ObjectId) -> ObjectId {
        self.realm.roots.push_frame_value(JsValue::Object(id));
        id
    }
}

impl Drop for RootScope<'_> {
    fn drop(&mut self) {
        self.realm.roots.pop_frame_mark(self.mark);
    }
}

/// RAII guard that suppresses automatic garbage collection during unsafe execution regions.
pub struct GcSuppressGuard<'a> {
    realm: &'a mut Realm,
}

impl<'a> GcSuppressGuard<'a> {
    pub(crate) fn new(realm: &'a mut Realm) -> Self {
        realm.gc_suppress_depth += 1;
        GcSuppressGuard { realm }
    }

    pub fn realm(&mut self) -> &mut Realm {
        self.realm
    }
}

impl Drop for GcSuppressGuard<'_> {
    fn drop(&mut self) {
        self.realm.gc_suppress_depth = self.realm.gc_suppress_depth.saturating_sub(1);
    }
}
