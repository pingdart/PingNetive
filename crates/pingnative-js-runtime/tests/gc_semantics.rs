//! Comprehensive M3 garbage collection, root management, and heap safety tests.

use std::collections::{HashMap, HashSet};

use pingnative_js_runtime::{
    Abrupt, CallContext, CodeId, FunctionKind, FunctionSpec, GcConfig, GcError, HeapError,
    JsResult, JsString, JsValue, LimitKind, Limits, MemoryLimit, ObjectId, PropKey,
    PropertyDescriptor, Realm, RealmConfig, RootKind, WeakTracer,
};

fn k(name: &str) -> PropKey {
    PropKey::named(name)
}

#[test]
fn reachable_preserved_and_unreachable_reclaimed() {
    let mut realm = Realm::new();
    let intrinsics = realm.stats().live_objects;

    let live = realm.new_object().unwrap();
    let root = realm.root_object(live, RootKind::Host);
    realm.put(live, k("x"), JsValue::Number(42.0)).unwrap();

    for _ in 0..50 {
        let dead = realm.new_object().unwrap();
        realm.put(dead, k("y"), JsValue::Number(99.0)).unwrap();
    }
    assert_eq!(realm.stats().live_objects, intrinsics + 51);

    let report = realm.collect_garbage().unwrap();
    assert_eq!(report.reclaimed_objects, 50);
    assert_eq!(report.live_objects, intrinsics + 1);
    assert_eq!(
        realm
            .get(live, &k("x"))
            .unwrap()
            .to_number_primitive()
            .unwrap(),
        42.0
    );

    realm.remove_root(root).unwrap();
    let report2 = realm.collect_garbage().unwrap();
    assert_eq!(report2.reclaimed_objects, 1);
    assert_eq!(report2.live_objects, intrinsics);
    assert!(matches!(
        realm.get(live, &k("x")),
        Err(Abrupt::InvalidHandle(HeapError::Stale(id))) if id == live
    ));
}

#[test]
fn circular_object_graphs_are_reclaimed_completely() {
    let mut realm = Realm::new();
    let intrinsics = realm.stats().live_objects;

    // Self-cycle, 2-cycle, and 5-node ring — all unreachable.
    let self_ref = realm.new_object().unwrap();
    realm
        .put(self_ref, k("self"), JsValue::Object(self_ref))
        .unwrap();

    let a = realm.new_object().unwrap();
    let b = realm.new_object().unwrap();
    realm.put(a, k("peer"), JsValue::Object(b)).unwrap();
    realm.put(b, k("peer"), JsValue::Object(a)).unwrap();

    let ring: Vec<ObjectId> = (0..5).map(|_| realm.new_object().unwrap()).collect();
    for i in 0..5 {
        realm
            .put(ring[i], k("next"), JsValue::Object(ring[(i + 1) % 5]))
            .unwrap();
    }

    assert_eq!(realm.stats().live_objects, intrinsics + 8);
    let report = realm.collect_garbage().unwrap();
    assert_eq!(report.reclaimed_objects, 8);
    assert_eq!(report.live_objects, intrinsics);
    for id in [self_ref, a, b].into_iter().chain(ring) {
        assert!(!realm.heap().contains(id));
    }
}

#[test]
fn shared_diamond_graphs_and_nested_arrays_are_preserved_when_rooted() {
    let mut realm = Realm::new();
    let intrinsics = realm.stats().live_objects;

    let leaf = realm.new_object().unwrap();
    realm
        .put(leaf, k("tag"), JsValue::string("shared"))
        .unwrap();

    let left = realm.new_array_from(vec![JsValue::Object(leaf)]).unwrap();
    let right = realm.new_array_from(vec![JsValue::Object(leaf)]).unwrap();
    let outer = realm
        .new_array_from(vec![JsValue::Object(left), JsValue::Object(right)])
        .unwrap();
    // Sparse distant element also keeps an object alive.
    let sparse_val = realm.new_object().unwrap();
    realm
        .put(outer, PropKey::Index(50_000), JsValue::Object(sparse_val))
        .unwrap();

    let _dead = realm.new_array_from(vec![JsValue::Number(1.0)]).unwrap();
    let root = realm.root_object(outer, RootKind::Module);

    let report = realm.collect_garbage().unwrap();
    assert_eq!(report.reclaimed_objects, 1);
    assert_eq!(report.live_objects, intrinsics + 5);
    assert!(realm.heap().contains(leaf));
    assert!(realm.heap().contains(sparse_val));

    realm.remove_root(root).unwrap();
    let report2 = realm.collect_garbage().unwrap();
    assert_eq!(report2.reclaimed_objects, 5);
    assert_eq!(report2.live_objects, intrinsics);
}

#[test]
fn function_and_closure_scope_chain_lifetime() {
    let mut realm = Realm::new();
    let intrinsics = realm.stats().live_objects;

    let captured_obj = realm.new_object().unwrap();
    let outer_scope = realm.new_scope(None, 1).unwrap();
    realm
        .scope_initialize(outer_scope, 0, JsValue::Object(captured_obj))
        .unwrap();
    let inner_scope = realm.new_scope(Some(outer_scope), 1).unwrap();
    realm
        .scope_initialize(inner_scope, 0, JsValue::Number(7.0))
        .unwrap();

    let fn_obj = realm
        .new_function(FunctionSpec {
            code: CodeId(1),
            env: Some(inner_scope),
            name: JsString::new("closure"),
            length: 0,
            kind: FunctionKind::Normal,
        })
        .unwrap();

    let root = realm.root_object(fn_obj, RootKind::Closure);
    let _dead_fn = realm
        .new_function(FunctionSpec {
            code: CodeId(2),
            env: None,
            name: JsString::new("dead"),
            length: 0,
            kind: FunctionKind::Arrow,
        })
        .unwrap();

    let report = realm.collect_garbage().unwrap();
    assert_eq!(report.reclaimed_objects, 1);
    assert_eq!(report.live_objects, intrinsics + 4);
    assert!(realm.heap().contains(captured_obj));

    realm.remove_root(root).unwrap();
    let report2 = realm.collect_garbage().unwrap();
    assert_eq!(report2.reclaimed_objects, 4);
    assert_eq!(report2.live_objects, intrinsics);
}

#[test]
fn prototype_chain_and_accessor_functions_stay_alive_and_reclaim_together() {
    let mut realm = Realm::new();
    let intrinsics = realm.stats().live_objects;

    let proto = realm.new_object().unwrap();
    let getter = realm
        .new_function(FunctionSpec {
            code: CodeId(10),
            env: None,
            name: JsString::new("get_v"),
            length: 0,
            kind: FunctionKind::Normal,
        })
        .unwrap();
    let setter = realm
        .new_function(FunctionSpec {
            code: CodeId(11),
            env: None,
            name: JsString::new("set_v"),
            length: 1,
            kind: FunctionKind::Normal,
        })
        .unwrap();
    let obj = realm.new_object_with_prototype(Some(proto)).unwrap();
    realm
        .define_own_property(
            obj,
            k("v"),
            PropertyDescriptor {
                get: Some(Some(getter)),
                set: Some(Some(setter)),
                enumerable: Some(true),
                configurable: Some(true),
                ..Default::default()
            },
        )
        .unwrap();

    let root = realm.root_object(obj, RootKind::ReactState);
    let r1 = realm.collect_garbage().unwrap();
    assert_eq!(r1.reclaimed_objects, 0);
    assert_eq!(r1.live_objects, intrinsics + 4);
    assert!(realm.heap().contains(proto));
    assert!(realm.heap().contains(getter));
    assert!(realm.heap().contains(setter));

    realm.remove_root(root).unwrap();
    let r2 = realm.collect_garbage().unwrap();
    assert_eq!(r2.reclaimed_objects, 4);
    assert_eq!(r2.live_objects, intrinsics);
}

#[test]
fn root_registration_update_removal_and_stale_root_errors() {
    let mut realm = Realm::new();
    let a = realm.new_object().unwrap();
    let b = realm.new_object().unwrap();
    let rid = realm.root_object(a, RootKind::HookFrame);
    assert_eq!(realm.root_counts(), (1, 0));

    realm.update_root(rid, JsValue::Object(b)).unwrap();
    let r1 = realm.collect_garbage().unwrap();
    assert_eq!(r1.reclaimed_objects, 1);
    assert!(!realm.heap().contains(a));
    assert!(realm.heap().contains(b));

    let removed = realm.remove_root(rid).unwrap();
    assert!(matches!(removed, JsValue::Object(id) if id == b));
    assert_eq!(realm.root_counts(), (0, 0));
    assert_eq!(
        realm.remove_root(rid).unwrap_err(),
        GcError::InvalidRoot(rid)
    );

    let other = Realm::new();
    let foreign_rid = other.id();
    assert_ne!(foreign_rid, realm.id());
    let mut other = other;
    let foreign_obj = other.new_object().unwrap();
    let foreign_root = other.root_object(foreign_obj, RootKind::DomRef);
    assert_eq!(
        realm.remove_root(foreign_root).unwrap_err(),
        GcError::InvalidRoot(foreign_root)
    );
}

#[test]
fn deep_one_million_object_graph_traces_without_recursion_and_reclaims() {
    let mut realm = Realm::with_config(RealmConfig {
        limits: Limits {
            max_bytes: 1024 * 1024 * 1024,
            ..Default::default()
        },
        gc: GcConfig {
            auto_collect: false,
            ..Default::default()
        },
        ..Default::default()
    });
    let intrinsics = realm.stats().live_objects;
    let next_key = k("next");

    let mut head = realm.new_object().unwrap();
    for _ in 1..1_000_000 {
        let node = realm.new_object().unwrap();
        realm
            .put(node, next_key.clone(), JsValue::Object(head))
            .unwrap();
        head = node;
    }
    let root = realm.root_object(head, RootKind::Host);
    let report = realm.collect_garbage().unwrap();
    assert_eq!(report.reclaimed_objects, 0);
    assert_eq!(report.live_objects, intrinsics + 1_000_000);

    realm.remove_root(root).unwrap();
    let report2 = realm.collect_garbage().unwrap();
    assert_eq!(report2.reclaimed_objects, 1_000_000);
    assert_eq!(report2.live_objects, intrinsics);
}

#[test]
fn repeated_allocation_and_collection_keeps_heap_bounded() {
    let mut realm = Realm::with_config(RealmConfig {
        gc: GcConfig {
            auto_collect: true,
            initial_object_threshold: 200,
            initial_byte_threshold: 64 * 1024,
            growth_factor_percent: 200,
            max_pause_budget_ns: None,
        },
        ..Default::default()
    });
    let intrinsics = realm.stats().live_objects;
    let anchor = realm.new_object().unwrap();
    let _root = realm.root_object(anchor, RootKind::Module);

    for cycle in 0..20 {
        for i in 0..250 {
            let tmp = realm.new_object().unwrap();
            realm
                .put(tmp, k("v"), JsValue::Number(f64::from(cycle * 250 + i)))
                .unwrap();
        }
        realm.safepoint().unwrap();
    }
    let stats = realm.stats();
    assert!(
        stats.gc_runs >= 1,
        "automatic or safepoint GC should have run"
    );
    assert!(
        stats.live_objects < intrinsics + 1_000,
        "live objects ({}) should stay bounded well below 5,000 total allocations",
        stats.live_objects
    );
}

#[test]
fn allocation_limit_triggers_gc_and_preserves_heap_on_failure() {
    let intrinsics = Realm::new().stats().live_objects;
    let mut realm = Realm::with_config(RealmConfig {
        limits: Limits {
            max_objects: intrinsics + 5,
            max_bytes: usize::MAX,
        },
        gc: GcConfig {
            auto_collect: true,
            initial_object_threshold: 1000,
            ..Default::default()
        },
        ..Default::default()
    });

    // Allocate 5 unreachable objects: allocating a 6th triggers GC and succeeds!
    for _ in 0..5 {
        realm.new_object().unwrap();
    }
    let recovered = realm.new_object().unwrap();
    assert!(realm.stats().gc_runs >= 1);
    assert!(realm.heap().contains(recovered));

    // Now root 5 objects: a 6th must fail with MemoryLimit and leave heap intact.
    let mut scope = realm.root_scope();
    scope.root_object(recovered);
    for _ in 0..4 {
        let o = scope.realm().new_object().unwrap();
        scope.root_object(o);
    }
    let err = scope.realm().new_object().unwrap_err();
    assert!(matches!(
        err,
        Abrupt::MemoryLimit(MemoryLimit {
            kind: LimitKind::Objects,
            ..
        })
    ));
    assert_eq!(scope.realm().stats().live_objects, intrinsics + 5);
}

#[test]
fn native_dispatch_roots_arguments_and_forbids_nested_gc() {
    fn callback_that_collects(realm: &mut Realm, call: &CallContext<'_>) -> JsResult<JsValue> {
        let _junk = realm.new_object()?;
        realm.collect_garbage().unwrap();
        // `call.function`, `call.this`, and `call.args` must still be valid!
        assert!(realm.heap().contains(call.function));
        if let JsValue::Object(this_id) = *call.this {
            assert!(realm.heap().contains(this_id));
            realm.put(this_id, k("survived"), JsValue::Bool(true))?;
        }
        if let Some(JsValue::Object(arg_id)) = call.args.first() {
            assert!(realm.heap().contains(*arg_id));
        }
        Ok(call.args.first().cloned().unwrap_or(JsValue::Undefined))
    }

    let mut realm = Realm::new();
    realm.set_dispatcher(callback_that_collects);
    let fn_id = realm
        .new_function(FunctionSpec {
            code: CodeId(1),
            env: None,
            name: JsString::new("cb"),
            length: 1,
            kind: FunctionKind::Normal,
        })
        .unwrap();
    let receiver = realm.new_object().unwrap();
    let arg = realm.new_object().unwrap();

    // Even with zero explicit external roots, `call` protects callee/this/args during dispatch.
    let ret = realm
        .call(
            &JsValue::Object(fn_id),
            JsValue::Object(receiver),
            &[JsValue::Object(arg)],
        )
        .unwrap();
    assert!(matches!(ret, JsValue::Object(id) if id == arg));
    assert!(matches!(
        realm.get(receiver, &k("survived")).unwrap(),
        JsValue::Bool(true)
    ));
}

#[test]
fn suppress_gc_defers_automatic_collection_until_guard_drops() {
    let mut realm = Realm::with_config(RealmConfig {
        gc: GcConfig {
            auto_collect: true,
            initial_object_threshold: 5,
            initial_byte_threshold: usize::MAX,
            ..Default::default()
        },
        ..Default::default()
    });
    let runs_before = realm.stats().gc_runs;
    {
        let mut guard = realm.suppress_gc();
        assert!(guard.realm().is_gc_suppressed());
        for _ in 0..20 {
            guard.realm().new_object().unwrap();
        }
        assert_eq!(guard.realm().stats().gc_runs, runs_before);
    }
    assert!(!realm.is_gc_suppressed());
    assert!(realm.safepoint().unwrap().is_some());
}

#[test]
fn weak_tracer_ephemeron_fixpoint_does_not_keep_weak_keys_alive() {
    struct EphemeronTable {
        entries: HashMap<ObjectId, ObjectId>,
        swept: usize,
    }
    impl WeakTracer for EphemeronTable {
        fn trace_ephemerons(
            &mut self,
            is_marked: &dyn Fn(ObjectId) -> bool,
            mark: &mut dyn FnMut(ObjectId),
        ) -> bool {
            let mut marked_any = false;
            for (&k_id, &v_id) in &self.entries {
                if is_marked(k_id) && !is_marked(v_id) {
                    mark(v_id);
                    marked_any = true;
                }
            }
            marked_any
        }
        fn sweep_weak(&mut self, is_marked: &dyn Fn(ObjectId) -> bool) {
            let before = self.entries.len();
            self.entries.retain(|k_id, _| is_marked(*k_id));
            self.swept += before - self.entries.len();
        }
    }

    let mut realm = Realm::new();
    let live_key = realm.new_object().unwrap();
    let live_val = realm.new_object().unwrap();
    let dead_key = realm.new_object().unwrap();
    let dead_val = realm.new_object().unwrap();

    let root = realm.root_object(live_key, RootKind::Host);
    let mut weak = EphemeronTable {
        entries: HashMap::from([(live_key, live_val), (dead_key, dead_val)]),
        swept: 0,
    };

    let report = realm.collect_garbage_with_weak(Some(&mut weak)).unwrap();
    assert_eq!(weak.swept, 1);
    assert!(realm.heap().contains(live_key));
    assert!(
        realm.heap().contains(live_val),
        "ephemeron value kept alive by marked key"
    );
    assert!(!realm.heap().contains(dead_key));
    assert!(!realm.heap().contains(dead_val));
    assert_eq!(report.reclaimed_objects, 2);

    realm.remove_root(root).unwrap();
    let report2 = realm.collect_garbage_with_weak(Some(&mut weak)).unwrap();
    assert_eq!(weak.swept, 2);
    assert_eq!(report2.reclaimed_objects, 2);
}

#[test]
fn deterministic_randomized_heap_graphs_preserve_reachable_and_reclaim_unreachable() {
    let mut seed: u64 = 0x5EED_C0DE_139B_0003;
    let mut next_u64 = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };

    let mut realm = Realm::with_config(RealmConfig {
        limits: Limits {
            max_bytes: 1024 * 1024 * 1024,
            ..Default::default()
        },
        gc: GcConfig {
            auto_collect: false,
            ..Default::default()
        },
        ..Default::default()
    });
    let intrinsics = realm.stats().live_objects;

    let mut nodes: Vec<ObjectId> = Vec::new();
    let mut edges: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
    let mut roots: Vec<(pingnative_js_runtime::RootId, ObjectId)> = Vec::new();

    for step in 0..400 {
        let op = next_u64() % 4;
        match op {
            0 | 1 => {
                let o = realm.new_object().unwrap();
                nodes.push(o);
                if next_u64() % 4 == 0 {
                    let rid = realm.root_object(o, RootKind::Host);
                    roots.push((rid, o));
                }
            }
            2 if !nodes.is_empty() => {
                let from = nodes[(next_u64() as usize) % nodes.len()];
                let to = nodes[(next_u64() as usize) % nodes.len()];
                if realm.heap().contains(from) && realm.heap().contains(to) {
                    let slot = format!("e{}", step % 5);
                    realm.put(from, k(&slot), JsValue::Object(to)).unwrap();
                    edges.entry(from).or_default().push(to);
                }
            }
            _ if !roots.is_empty() => {
                let idx = (next_u64() as usize) % roots.len();
                let (rid, _) = roots.swap_remove(idx);
                realm.remove_root(rid).unwrap();
            }
            _ => {}
        }

        if step % 80 == 79 {
            // Compute ground-truth reachability via BFS on live `edges` from `roots`.
            let mut expected_live: HashSet<ObjectId> = HashSet::new();
            let mut queue: Vec<ObjectId> = roots.iter().map(|(_, id)| *id).collect();
            while let Some(cur) = queue.pop() {
                if !expected_live.insert(cur) {
                    continue;
                }
                for key_i in 0..5 {
                    if let Ok(JsValue::Object(child)) = realm.get(cur, &k(&format!("e{key_i}"))) {
                        queue.push(child);
                    }
                }
            }

            let report = realm.collect_garbage().unwrap();
            assert_eq!(report.live_objects, intrinsics + expected_live.len());
            for id in &nodes {
                if expected_live.contains(id) {
                    assert!(
                        realm.heap().contains(*id),
                        "reachable node {id:?} was collected"
                    );
                } else {
                    assert!(
                        !realm.heap().contains(*id),
                        "unreachable node {id:?} was not collected"
                    );
                }
            }
            nodes.retain(|id| expected_live.contains(id));
        }
    }
}

#[test]
fn proxy_module_env_and_rooted_construction_under_gc_pressure() {
    let mut realm = Realm::new();
    let baseline = realm.stats().live_objects;

    // 1. Proxy keeps target and handler alive while rooted; all three reclaim when unrooted.
    let target = realm.new_object().unwrap();
    let t_root = realm.root_object(target, RootKind::Host);
    let handler = realm.new_object().unwrap();
    let h_root = realm.root_object(handler, RootKind::Host);
    let proxy = realm.new_proxy(target, handler).unwrap();
    let p_root = realm.root_object(proxy, RootKind::Host);
    realm.remove_root(t_root).unwrap();
    realm.remove_root(h_root).unwrap();

    // 2. Module env intrinsic root preserves live module bindings across GC.
    let mod_obj = realm.new_object().unwrap();
    let mod_env = realm.intrinsics().module_env;
    realm
        .put(mod_env, k("live"), JsValue::Object(mod_obj))
        .unwrap();

    let r1 = realm.collect_garbage().unwrap();
    assert!(realm.heap().contains(proxy));
    assert!(realm.heap().contains(target));
    assert!(realm.heap().contains(handler));
    assert!(realm.heap().contains(mod_obj));
    assert_eq!(r1.live_objects, baseline + 4);

    // 3. Rooted linked-list construction under default automatic GC pressure (5,000 nodes).
    let mut head = realm.new_object().unwrap();
    let head_root = realm.root_object(head, RootKind::Host);
    for i in 1..5_000 {
        let node = realm.new_object().unwrap();
        let tmp = realm.root_object(node, RootKind::Host);
        realm.put(node, k("next"), JsValue::Object(head)).unwrap();
        realm.put(node, k("v"), JsValue::Number(i as f64)).unwrap();
        realm.update_root(head_root, JsValue::Object(node)).unwrap();
        realm.remove_root(tmp).unwrap();
        head = node;
    }
    let r2 = realm.collect_garbage().unwrap();
    assert_eq!(r2.live_objects, baseline + 4 + 5_000);

    // Unroot proxy & linked list; only module_env binding remains live.
    realm.remove_root(p_root).unwrap();
    realm.remove_root(head_root).unwrap();
    let r3 = realm.collect_garbage().unwrap();
    assert!(!realm.heap().contains(proxy));
    assert!(!realm.heap().contains(target));
    assert!(!realm.heap().contains(handler));
    assert!(realm.heap().contains(mod_obj));
    assert_eq!(r3.live_objects, baseline + 1);
}
