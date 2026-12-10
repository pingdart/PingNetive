//! The object heap: generational slots, limits and accounting.
//!
//! Objects live in slots addressed by [`ObjectId`]. Freeing a slot bumps its generation so every
//! older handle becomes detectably stale; a slot whose generation would overflow is retired
//! instead of reused. The heap is **not** a collector: nothing here decides that an object is
//! unreachable. [`JsHeap::deallocate`] frees exactly the object the caller names; the M3 tracing
//! collector will be the caller. Until then, the object-count and byte limits bound growth.
//!
//! The heap hands out shared references only. Mutation is crate-private and goes through
//! `Realm`, so external code cannot bypass ordering, extensibility or accounting rules.
//!
//! Accounting is an *estimate of object structure* (slots, property entries, array elements,
//! scope bindings). It deliberately excludes string payloads and allocator overhead beyond a
//! flat per-object constant.

use std::time::Instant;

use crate::error::{HeapError, LimitKind, MemoryLimit};
use crate::gc::{GcError, GcReport, WeakTracer};
use crate::handle::{ObjectId, RealmId};
use crate::object::{HeapObject, ObjectKind};
use crate::trace::Trace;

/// Flat estimated cost of one boxed `HeapObject` plus allocator header overhead.
/// (`Slot` capacity is tracked separately in heap container metadata.)
pub(crate) const OBJECT_BASE_COST: usize = std::mem::size_of::<HeapObject>() + 16;

/// Allocation limits. They are the only memory bound until M3 adds collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub max_objects: usize,
    pub max_bytes: usize,
}

impl Default for Limits {
    /// Desktop defaults from the M0 proposal (512 MiB); mobile hosts should configure less.
    fn default() -> Self {
        Limits {
            max_objects: 16 * 1024 * 1024,
            max_bytes: 512 * 1024 * 1024,
        }
    }
}

/// A snapshot of heap counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeapStats {
    pub live_objects: usize,
    /// Slots ever created (live + free + retired).
    pub slots: usize,
    pub free_slots: usize,
    /// Slots that reached the maximum generation and are never reused.
    pub retired_slots: usize,
    /// Sum of accounted bytes across all live objects (structures, containers, string payloads).
    pub object_bytes: usize,
    /// Bytes used by heap-level metadata (slots table, free list, GC bitset/worklist, roots).
    pub metadata_bytes: usize,
    /// Total accounted heap memory (`object_bytes + metadata_bytes`).
    pub bytes_in_use: usize,
    pub total_allocations: u64,
    pub gc_runs: u64,
    pub total_reclaimed: u64,
    pub last_gc_reclaimed: usize,
    pub last_gc_pause_ns: u64,
    pub limits: Limits,
}

struct Slot {
    generation: u16,
    object: Option<Box<HeapObject>>,
}

/// Owns every object of one realm.
pub struct JsHeap {
    realm: RealmId,
    slots: Vec<Slot>,
    free: Vec<u32>,
    limits: Limits,
    live: usize,
    retired: usize,
    object_bytes: usize,
    roots_bytes: usize,
    total_allocations: u64,
    gc_marks: Vec<u64>,
    gc_worklist: Vec<u32>,
    gc_edge_buf: Vec<ObjectId>,
    gc_runs: u64,
    total_reclaimed: u64,
    last_gc_reclaimed: usize,
    last_gc_pause_ns: u64,
}

impl JsHeap {
    pub(crate) fn new(realm: RealmId, limits: Limits) -> Self {
        JsHeap {
            realm,
            slots: Vec::new(),
            free: Vec::new(),
            limits,
            live: 0,
            retired: 0,
            object_bytes: 0,
            roots_bytes: 0,
            total_allocations: 0,
            gc_marks: Vec::new(),
            gc_worklist: Vec::new(),
            gc_edge_buf: Vec::new(),
            gc_runs: 0,
            total_reclaimed: 0,
            last_gc_reclaimed: 0,
            last_gc_pause_ns: 0,
        }
    }

    pub fn realm(&self) -> RealmId {
        self.realm
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    pub(crate) fn set_roots_bytes(&mut self, bytes: usize) {
        self.roots_bytes = bytes;
    }

    pub(crate) fn container_metadata_bytes(&self) -> usize {
        let slots_b = if self.slots.capacity() > 0 {
            self.slots.capacity() * std::mem::size_of::<Slot>() + 16
        } else {
            0
        };
        let free_b = if self.free.capacity() > 0 {
            self.free.capacity() * std::mem::size_of::<u32>() + 16
        } else {
            0
        };
        let marks_b = self.gc_marks.capacity() * std::mem::size_of::<u64>();
        let work_b = self.gc_worklist.capacity() * std::mem::size_of::<u32>();
        let edge_b = self.gc_edge_buf.capacity() * std::mem::size_of::<ObjectId>();
        slots_b + free_b + marks_b + work_b + edge_b + self.roots_bytes
    }

    pub(crate) fn total_bytes_in_use(&self) -> usize {
        self.object_bytes
            .saturating_add(self.container_metadata_bytes())
    }

    pub fn stats(&self) -> HeapStats {
        let metadata_bytes = self.container_metadata_bytes();
        HeapStats {
            live_objects: self.live,
            slots: self.slots.len(),
            free_slots: self.free.len(),
            retired_slots: self.retired,
            object_bytes: self.object_bytes,
            metadata_bytes,
            bytes_in_use: self.object_bytes.saturating_add(metadata_bytes),
            total_allocations: self.total_allocations,
            gc_runs: self.gc_runs,
            total_reclaimed: self.total_reclaimed,
            last_gc_reclaimed: self.last_gc_reclaimed,
            last_gc_pause_ns: self.last_gc_pause_ns,
            limits: self.limits,
        }
    }

    fn resolve(&self, id: ObjectId) -> Result<usize, HeapError> {
        if id.realm() != self.realm {
            return Err(HeapError::Foreign {
                handle: id,
                realm: self.realm,
            });
        }
        let index = id.index() as usize;
        match self.slots.get(index) {
            Some(slot) if slot.generation == id.generation() && slot.object.is_some() => Ok(index),
            _ => Err(HeapError::Stale(id)),
        }
    }

    /// Looks up a live object. Fails for stale handles and handles from another realm.
    pub fn get(&self, id: ObjectId) -> Result<&HeapObject, HeapError> {
        let index = self.resolve(id)?;
        self.slots[index]
            .object
            .as_deref()
            .ok_or(HeapError::Stale(id))
    }

    pub(crate) fn get_mut(&mut self, id: ObjectId) -> Result<&mut HeapObject, HeapError> {
        let index = self.resolve(id)?;
        self.slots[index]
            .object
            .as_deref_mut()
            .ok_or(HeapError::Stale(id))
    }

    pub fn contains(&self, id: ObjectId) -> bool {
        self.resolve(id).is_ok()
    }

    /// Handles of every live object, in slot order.
    pub fn live_ids(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.slots.iter().enumerate().filter_map(move |(i, s)| {
            s.object
                .as_ref()
                .map(|_| ObjectId::new(self.realm, i as u32, s.generation))
        })
    }

    /// Fails if charging `extra` more bytes would exceed the byte limit.
    pub(crate) fn check_room(&self, extra: usize) -> Result<(), MemoryLimit> {
        let in_use = self.total_bytes_in_use();
        if in_use.saturating_add(extra) > self.limits.max_bytes {
            return Err(MemoryLimit {
                kind: LimitKind::Bytes,
                limit: self.limits.max_bytes,
                in_use,
                requested: extra,
            });
        }
        Ok(())
    }

    /// Predicts slot-table capacity growth if allocating one new object without a free slot.
    pub(crate) fn predict_slot_growth(&self) -> usize {
        if !self.free.is_empty() || self.slots.len() < self.slots.capacity() {
            0
        } else {
            let cap = self.slots.capacity();
            let next_cap = if cap == 0 { 4 } else { cap * 2 };
            (next_cap - cap) * std::mem::size_of::<Slot>() + if cap == 0 { 16 } else { 0 }
        }
    }

    /// Allocates an object, enforcing the limits unless `enforce` is `false` (used only for
    /// realm intrinsics and for error objects raised *because* a limit was hit).
    pub(crate) fn allocate(
        &mut self,
        mut object: HeapObject,
        enforce: bool,
    ) -> Result<ObjectId, MemoryLimit> {
        let cost = object.estimate();
        let slot_growth = self.predict_slot_growth();
        if enforce {
            if self.live + 1 > self.limits.max_objects {
                return Err(MemoryLimit {
                    kind: LimitKind::Objects,
                    limit: self.limits.max_objects,
                    in_use: self.live,
                    requested: 1,
                });
            }
            self.check_room(cost.saturating_add(slot_growth))?;
        }
        object.accounted = cost;
        let id = if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.object = Some(Box::new(object));
            ObjectId::new(self.realm, index, slot.generation)
        } else {
            if self.slots.len() >= u32::MAX as usize {
                return Err(MemoryLimit {
                    kind: LimitKind::Objects,
                    limit: u32::MAX as usize,
                    in_use: self.slots.len(),
                    requested: 1,
                });
            }
            let index = self.slots.len() as u32;
            self.slots.push(Slot {
                generation: 0,
                object: Some(Box::new(object)),
            });
            ObjectId::new(self.realm, index, 0)
        };
        self.live += 1;
        self.object_bytes = self.object_bytes.saturating_add(cost);
        self.total_allocations += 1;
        Ok(id)
    }

    /// Frees one object. The caller guarantees nothing live still refers to it; afterwards every
    /// handle to it is stale. Freeing twice, or freeing a foreign handle, is an error.
    pub fn deallocate(&mut self, id: ObjectId) -> Result<(), HeapError> {
        let index = self.resolve(id)?;
        self.free_slot(index);
        Ok(())
    }

    fn free_slot(&mut self, index: usize) -> usize {
        let slot = &mut self.slots[index];
        let reclaimed = if let Some(object) = slot.object.take() {
            let acc = object.accounted;
            self.object_bytes = self.object_bytes.saturating_sub(acc);
            acc
        } else {
            0
        };
        self.live = self.live.saturating_sub(1);
        if slot.generation == u16::MAX {
            self.retired += 1;
        } else {
            slot.generation += 1;
            self.free.push(index as u32);
        }
        reclaimed
    }

    /// Re-computes an object's accounted bytes from its actual container capacities & strings.
    pub(crate) fn sync_object_bytes(&mut self, id: ObjectId) -> Result<(), HeapError> {
        let object = self.get_mut(id)?;
        let old = object.accounted;
        let new_cost = object.estimate();
        object.accounted = new_cost;
        if new_cost >= old {
            self.object_bytes = self.object_bytes.saturating_add(new_cost - old);
        } else {
            self.object_bytes = self.object_bytes.saturating_sub(old - new_cost);
        }
        Ok(())
    }

    /// Runs an iterative mark-and-sweep collection starting from `roots` (plus optional
    /// ephemeron/weak tracer). Never recurses; validates every edge handle in the graph.
    pub(crate) fn collect_with_roots(
        &mut self,
        roots: &[ObjectId],
        roots_bytes: usize,
        weak: Option<&mut dyn WeakTracer>,
        max_pause_budget_ns: Option<u64>,
    ) -> Result<GcReport, GcError> {
        let t_total = Instant::now();
        self.roots_bytes = roots_bytes;
        let slot_count = self.slots.len();
        let word_count = slot_count.div_ceil(64);
        self.gc_marks.resize(word_count, 0);
        self.gc_marks.fill(0);
        self.gc_worklist.clear();

        let t_mark = Instant::now();
        for &root in roots {
            self.mark_object(root)?;
        }
        self.drain_mark_worklist()?;

        // Built-in ephemeron fixed-point loop for marked `WeakMap` objects + external `WeakTracer`.
        let mut weak_maps: Vec<usize> = Vec::new();
        let mut weak_sets: Vec<usize> = Vec::new();
        for idx in 0..slot_count {
            if ((self.gc_marks[idx >> 6] >> (idx & 63)) & 1) != 0 {
                if let Some(obj) = self.slots[idx].object.as_deref() {
                    match &obj.kind {
                        ObjectKind::WeakMap(w) if w.len_for_gc() > 0 => weak_maps.push(idx),
                        ObjectKind::WeakSet(w) if w.len_for_gc() > 0 => weak_sets.push(idx),
                        _ => {}
                    }
                }
            }
        }

        let mut weak_mut = weak;
        loop {
            let mut newly_marked = Vec::new();
            for &wm_idx in &weak_maps {
                if let Some(obj) = self.slots[wm_idx].object.as_deref() {
                    if let ObjectKind::WeakMap(wm) = &obj.kind {
                        for (k_id, v) in &wm.entries {
                            if self.is_slot_marked_id(*k_id) {
                                v.trace(&mut |child| {
                                    if !self.is_slot_marked_id(child) {
                                        newly_marked.push(child);
                                    }
                                });
                            }
                        }
                    }
                }
            }
            if let Some(wt) = weak_mut.as_deref_mut() {
                let realm = self.realm;
                let slots = &self.slots;
                let marks = &self.gc_marks;
                let is_marked = |id: ObjectId| -> bool {
                    if id.realm() != realm {
                        return false;
                    }
                    let idx = id.index() as usize;
                    matches!(slots.get(idx), Some(s) if s.generation == id.generation() && s.object.is_some())
                        && ((marks[idx >> 6] >> (idx & 63)) & 1) != 0
                };
                let _ = wt.trace_ephemerons(&is_marked, &mut |id| {
                    newly_marked.push(id);
                });
            }
            let mut any_new = false;
            for id in newly_marked {
                if self.mark_object(id)? {
                    any_new = true;
                }
            }
            if !self.gc_worklist.is_empty() {
                self.drain_mark_worklist()?;
            }
            if !any_new {
                break;
            }
        }

        // Prune unreachable weak entries from marked WeakMaps & WeakSets before sweeping slots.
        for &wm_idx in &weak_maps {
            let realm = self.realm;
            let mut dead_keys = Vec::new();
            if let Some(obj) = self.slots[wm_idx].object.as_deref() {
                if let ObjectKind::WeakMap(wm) = &obj.kind {
                    for &k_id in wm.entries.keys() {
                        if k_id.realm() == realm && !self.is_slot_marked_id(k_id) {
                            dead_keys.push(k_id);
                        }
                    }
                }
            }
            if !dead_keys.is_empty() {
                if let Some(obj) = self.slots[wm_idx].object.as_deref_mut() {
                    if let ObjectKind::WeakMap(wm) = &mut obj.kind {
                        for dk in dead_keys {
                            wm.remove_entry(dk);
                        }
                    }
                }
            }
        }
        for &ws_idx in &weak_sets {
            let realm = self.realm;
            let mut dead_vals = Vec::new();
            if let Some(obj) = self.slots[ws_idx].object.as_deref() {
                if let ObjectKind::WeakSet(ws) = &obj.kind {
                    for &v_id in &ws.entries {
                        if v_id.realm() == realm && !self.is_slot_marked_id(v_id) {
                            dead_vals.push(v_id);
                        }
                    }
                }
            }
            if !dead_vals.is_empty() {
                if let Some(obj) = self.slots[ws_idx].object.as_deref_mut() {
                    if let ObjectKind::WeakSet(ws) = &mut obj.kind {
                        for dv in dead_vals {
                            ws.entries.remove(&dv);
                        }
                    }
                }
            }
        }
        if let Some(wt) = weak_mut {
            let realm = self.realm;
            let slots = &self.slots;
            let marks = &self.gc_marks;
            let is_marked = |id: ObjectId| -> bool {
                if id.realm() != realm {
                    return false;
                }
                let idx = id.index() as usize;
                matches!(slots.get(idx), Some(s) if s.generation == id.generation() && s.object.is_some())
                    && ((marks[idx >> 6] >> (idx & 63)) & 1) != 0
            };
            wt.sweep_weak(&is_marked);
        }
        let mark_ns = t_mark.elapsed().as_nanos() as u64;

        let t_sweep = Instant::now();
        let mut reclaimed_objects = 0usize;
        let mut reclaimed_bytes = 0usize;
        let mut total_obj_bytes = 0usize;
        let mut dead_iter_targets: Vec<ObjectId> = Vec::new();
        for idx in 0..slot_count {
            let marked = ((self.gc_marks[idx >> 6] >> (idx & 63)) & 1) != 0;
            if self.slots[idx].object.is_some() {
                if !marked {
                    if let Some(obj) = self.slots[idx].object.as_deref() {
                        if let ObjectKind::Iterator(it) = &obj.kind {
                            if !it.exhausted {
                                dead_iter_targets.push(it.target);
                            }
                        }
                    }
                    reclaimed_bytes += self.free_slot(idx);
                    reclaimed_objects += 1;
                } else if let Some(obj) = self.slots[idx].object.as_mut() {
                    let exact = obj.estimate();
                    obj.accounted = exact;
                    total_obj_bytes += exact;
                }
            }
        }
        for target_id in dead_iter_targets {
            if let Ok(obj) = self.get_mut(target_id) {
                match &mut obj.kind {
                    ObjectKind::Map(m) => m.active_iterators = m.active_iterators.saturating_sub(1),
                    ObjectKind::Set(s) => s.active_iterators = s.active_iterators.saturating_sub(1),
                    _ => {}
                }
            }
        }
        self.object_bytes = total_obj_bytes;
        if self.total_bytes_in_use() > self.limits.max_bytes {
            self.gc_marks.clear();
            self.gc_marks.shrink_to_fit();
            self.gc_worklist.shrink_to_fit();
            self.gc_edge_buf.shrink_to_fit();
        }
        let sweep_ns = t_sweep.elapsed().as_nanos() as u64;
        let total_ns = t_total.elapsed().as_nanos() as u64;

        self.gc_runs += 1;
        self.total_reclaimed += reclaimed_objects as u64;
        self.last_gc_reclaimed = reclaimed_objects;
        self.last_gc_pause_ns = total_ns;

        let live_bytes = self.total_bytes_in_use();
        let exceeded_pause_budget = max_pause_budget_ns.is_some_and(|b| total_ns > b);
        Ok(GcReport {
            reclaimed_objects,
            reclaimed_bytes,
            live_objects: self.live,
            live_bytes,
            mark_ns,
            sweep_ns,
            total_ns,
            exceeded_pause_budget,
        })
    }

    fn is_slot_marked_id(&self, id: ObjectId) -> bool {
        if id.realm() != self.realm {
            return false;
        }
        let idx = id.index() as usize;
        matches!(
            self.slots.get(idx),
            Some(s) if s.generation == id.generation() && s.object.is_some()
        ) && ((self.gc_marks[idx >> 6] >> (idx & 63)) & 1) != 0
    }

    fn mark_object(&mut self, id: ObjectId) -> Result<bool, GcError> {
        let idx = self.resolve(id)?;
        let word = idx >> 6;
        let bit = 1u64 << (idx & 63);
        if (self.gc_marks[word] & bit) != 0 {
            return Ok(false);
        }
        self.gc_marks[word] |= bit;
        self.gc_worklist.push(idx as u32);
        Ok(true)
    }

    fn drain_mark_worklist(&mut self) -> Result<(), GcError> {
        while let Some(idx) = self.gc_worklist.pop() {
            self.gc_edge_buf.clear();
            if let Some(obj) = self.slots[idx as usize].object.as_deref() {
                obj.trace(&mut |child| self.gc_edge_buf.push(child));
            }
            for i in 0..self.gc_edge_buf.len() {
                let child = self.gc_edge_buf[i];
                self.mark_object(child)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::ObjectKind;

    fn heap(limits: Limits) -> JsHeap {
        JsHeap::new(RealmId::from_raw(7), limits)
    }

    fn obj() -> HeapObject {
        HeapObject::new(None, ObjectKind::Ordinary)
    }

    #[test]
    fn allocation_lookup_and_identity() {
        let mut h = heap(Limits::default());
        let a = h.allocate(obj(), true).unwrap();
        let b = h.allocate(obj(), true).unwrap();
        assert_ne!(a, b);
        assert!(h.get(a).is_ok() && h.get(b).is_ok());
        assert_eq!(h.stats().live_objects, 2);
        assert_eq!(h.live_ids().count(), 2);
    }

    #[test]
    fn a_freed_handle_is_stale_and_a_reused_slot_gets_a_new_generation() {
        let mut h = heap(Limits::default());
        let a = h.allocate(obj(), true).unwrap();
        h.deallocate(a).unwrap();
        assert_eq!(h.get(a).unwrap_err(), HeapError::Stale(a));
        assert_eq!(
            h.deallocate(a).unwrap_err(),
            HeapError::Stale(a),
            "double free is detected"
        );

        let b = h.allocate(obj(), true).unwrap();
        assert_eq!(b.index(), a.index(), "the slot is reused");
        assert_eq!(b.generation(), a.generation() + 1);
        assert_ne!(a, b);
        assert!(
            h.get(a).is_err(),
            "the old handle must not alias the new object"
        );
        assert!(h.get(b).is_ok());
    }

    #[test]
    fn a_handle_from_another_realm_is_rejected_even_when_index_and_generation_match() {
        let mut h1 = JsHeap::new(RealmId::from_raw(1), Limits::default());
        let mut h2 = JsHeap::new(RealmId::from_raw(2), Limits::default());
        let a = h1.allocate(obj(), true).unwrap();
        let b = h2.allocate(obj(), true).unwrap();
        assert_eq!((a.index(), a.generation()), (b.index(), b.generation()));
        assert!(matches!(h2.get(a), Err(HeapError::Foreign { .. })));
        assert!(matches!(h1.get(b), Err(HeapError::Foreign { .. })));
        assert!(matches!(h2.deallocate(a), Err(HeapError::Foreign { .. })));
        assert!(
            h1.get(a).is_ok(),
            "the foreign attempt must not disturb the owner"
        );
    }

    #[test]
    fn a_forged_handle_never_resolves() {
        let h = heap(Limits::default());
        let forged = ObjectId::new(RealmId::from_raw(7), 12345, 0);
        assert_eq!(h.get(forged).unwrap_err(), HeapError::Stale(forged));
    }

    #[test]
    fn the_object_limit_is_enforced_and_unchecked_allocation_bypasses_it() {
        let mut h = heap(Limits {
            max_objects: 2,
            max_bytes: usize::MAX,
        });
        h.allocate(obj(), true).unwrap();
        h.allocate(obj(), true).unwrap();
        let err = h.allocate(obj(), true).unwrap_err();
        assert_eq!(err.kind, LimitKind::Objects);
        assert!(h.allocate(obj(), false).is_ok());
        assert_eq!(h.stats().live_objects, 3);
    }

    #[test]
    fn the_byte_limit_is_enforced_and_freeing_returns_the_bytes() {
        let one = OBJECT_BASE_COST;
        // Account for slots Vec (cap 4) + free Vec (cap 4, allocated on deallocate).
        let slot_overhead = 4 * std::mem::size_of::<Slot>() + 16;
        let free_overhead = 4 * std::mem::size_of::<u32>() + 16;
        let mut h = heap(Limits {
            max_objects: usize::MAX,
            max_bytes: one * 2 + slot_overhead + free_overhead,
        });
        let a = h.allocate(obj(), true).unwrap();
        h.allocate(obj(), true).unwrap();
        let err = h.allocate(obj(), true).unwrap_err();
        assert_eq!(err.kind, LimitKind::Bytes);
        h.deallocate(a).unwrap();
        assert_eq!(h.stats().object_bytes, one);
        assert!(h.allocate(obj(), true).is_ok(), "freed bytes can be reused");
    }

    #[test]
    fn a_slot_at_the_maximum_generation_is_retired_not_reused() {
        let mut h = heap(Limits::default());
        let mut id = h.allocate(obj(), true).unwrap();
        for _ in 0..u16::MAX {
            h.deallocate(id).unwrap();
            id = h.allocate(obj(), true).unwrap();
            assert_eq!(id.index(), 0);
        }
        assert_eq!(id.generation(), u16::MAX);
        h.deallocate(id).unwrap();
        assert_eq!(h.stats().retired_slots, 1);
        assert!(h.get(id).is_err());
        let fresh = h.allocate(obj(), true).unwrap();
        assert_ne!(
            fresh.index(),
            0,
            "the retired slot is never handed out again"
        );
    }
}
