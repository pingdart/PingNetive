//! M4-008: Garbage collection stress tests for Map, Set, WeakMap, WeakSet, and Iterators.

use pingnative_js_runtime::{
    Abrupt, GcConfig, JsValue, LimitKind, Limits, PropKey, Realm, RealmConfig, RootKind,
};

#[test]
fn strong_map_and_set_keep_keys_and_values_alive_and_reclaim_when_unrooted() {
    let mut realm = Realm::new();
    let intrinsics = realm.stats().live_objects;

    let k = realm.new_object().unwrap();
    let v = realm.new_object().unwrap();
    let s_elem = realm.new_object().unwrap();

    let map = realm.new_map().unwrap();
    realm
        .map_set(map, JsValue::Object(k), JsValue::Object(v))
        .unwrap();
    let set = realm.new_set().unwrap();
    realm.set_add(set, JsValue::Object(s_elem)).unwrap();

    let rm = realm.root_object(map, RootKind::Module);
    let rs = realm.root_object(set, RootKind::Module);
    let r1 = realm.collect_garbage().unwrap();
    assert_eq!(r1.reclaimed_objects, 0);
    assert_eq!(r1.live_objects, intrinsics + 5);
    assert!(realm.heap().contains(k));
    assert!(realm.heap().contains(v));
    assert!(realm.heap().contains(s_elem));

    realm.remove_root(rm).unwrap();
    realm.remove_root(rs).unwrap();
    let r2 = realm.collect_garbage().unwrap();
    assert_eq!(r2.reclaimed_objects, 5);
    assert_eq!(r2.live_objects, intrinsics);
}

#[test]
fn weak_map_and_weak_set_validate_keys_and_reclaim_unreachable_entries() {
    let mut realm = Realm::new();
    let intrinsics = realm.stats().live_objects;

    let wm = realm.new_weak_map().unwrap();
    let ws = realm.new_weak_set().unwrap();
    let rwm = realm.root_object(wm, RootKind::Host);
    let rws = realm.root_object(ws, RootKind::Host);

    // Primitive keys/values are rejected on set/add, and return undefined/false on get/has/delete.
    for prim in [
        JsValue::Undefined,
        JsValue::Null,
        JsValue::Bool(true),
        JsValue::Number(1.0),
        JsValue::string("k"),
    ] {
        assert!(matches!(
            realm.weak_map_set(wm, prim.clone(), JsValue::Number(1.0)),
            Err(Abrupt::Throw(_))
        ));
        assert!(matches!(
            realm.weak_map_get(wm, &prim).unwrap(),
            JsValue::Undefined
        ));
        assert!(!realm.weak_map_has(wm, &prim).unwrap());
        assert!(!realm.weak_map_delete(wm, &prim).unwrap());

        assert!(matches!(
            realm.weak_set_add(ws, prim.clone()),
            Err(Abrupt::Throw(_))
        ));
        assert!(!realm.weak_set_has(ws, &prim).unwrap());
        assert!(!realm.weak_set_delete(ws, &prim).unwrap());
    }

    let live_k = realm.new_object().unwrap();
    let live_v = realm.new_object().unwrap();
    let dead_k = realm.new_object().unwrap();
    let dead_v = realm.new_object().unwrap();
    let live_ws_elem = realm.new_object().unwrap();
    let dead_ws_elem = realm.new_object().unwrap();

    let rk = realm.root_object(live_k, RootKind::Host);
    let rwe = realm.root_object(live_ws_elem, RootKind::Host);

    realm
        .weak_map_set(wm, JsValue::Object(live_k), JsValue::Object(live_v))
        .unwrap();
    realm
        .weak_map_set(wm, JsValue::Object(dead_k), JsValue::Object(dead_v))
        .unwrap();
    realm
        .weak_set_add(ws, JsValue::Object(live_ws_elem))
        .unwrap();
    realm
        .weak_set_add(ws, JsValue::Object(dead_ws_elem))
        .unwrap();

    let r1 = realm.collect_garbage().unwrap();
    assert!(realm.heap().contains(live_k));
    assert!(realm.heap().contains(live_v));
    assert!(realm.heap().contains(live_ws_elem));
    assert!(!realm.heap().contains(dead_k));
    assert!(!realm.heap().contains(dead_v));
    assert!(!realm.heap().contains(dead_ws_elem));
    assert!(realm.weak_map_has(wm, &JsValue::Object(live_k)).unwrap());
    assert!(realm
        .weak_set_has(ws, &JsValue::Object(live_ws_elem))
        .unwrap());
    assert_eq!(r1.live_objects, intrinsics + 5);

    realm.remove_root(rk).unwrap();
    realm.remove_root(rwe).unwrap();
    let r2 = realm.collect_garbage().unwrap();
    assert!(!realm.heap().contains(live_k));
    assert!(!realm.heap().contains(live_v));
    assert!(!realm.heap().contains(live_ws_elem));
    assert_eq!(r2.live_objects, intrinsics + 2);

    realm.remove_root(rwm).unwrap();
    realm.remove_root(rws).unwrap();
    let r3 = realm.collect_garbage().unwrap();
    assert_eq!(r3.live_objects, intrinsics);
}

#[test]
fn weak_map_ephemeron_chains_and_cyclic_key_value_graphs() {
    let mut realm = Realm::new();
    let intrinsics = realm.stats().live_objects;

    let wm1 = realm.new_weak_map().unwrap();
    let wm2 = realm.new_weak_map().unwrap();
    let _r1 = realm.root_object(wm1, RootKind::Host);
    let _r2 = realm.root_object(wm2, RootKind::Host);

    // Chain: wm1[k1] = k2, wm2[k2] = v_cycle, and v_cycle.back = k1 (cyclic key/value graph!)
    let k1 = realm.new_object().unwrap();
    let k2 = realm.new_object().unwrap();
    let v_cycle = realm.new_object().unwrap();
    realm
        .put(v_cycle, PropKey::named("back"), JsValue::Object(k1))
        .unwrap();

    realm
        .weak_map_set(wm1, JsValue::Object(k1), JsValue::Object(k2))
        .unwrap();
    realm
        .weak_map_set(wm2, JsValue::Object(k2), JsValue::Object(v_cycle))
        .unwrap();

    let rk1 = realm.root_object(k1, RootKind::Host);
    let rep1 = realm.collect_garbage().unwrap();
    assert_eq!(rep1.reclaimed_objects, 0);
    assert!(realm.heap().contains(k2));
    assert!(realm.heap().contains(v_cycle));

    // Drop k1 root: even though v_cycle -> k1 and wm1/wm2 are rooted, the cycle is collected!
    realm.remove_root(rk1).unwrap();
    let rep2 = realm.collect_garbage().unwrap();
    assert_eq!(rep2.reclaimed_objects, 3);
    assert_eq!(rep2.live_objects, intrinsics + 2);
}

#[test]
fn cyclic_map_and_set_graphs_reclaim_when_unreachable() {
    let mut realm = Realm::new();
    let intrinsics = realm.stats().live_objects;

    let m = realm.new_map().unwrap();
    realm
        .map_set(m, JsValue::Object(m), JsValue::Object(m))
        .unwrap();

    let s = realm.new_set().unwrap();
    realm.set_add(s, JsValue::Object(s)).unwrap();

    let report = realm.collect_garbage().unwrap();
    assert_eq!(report.reclaimed_objects, 2);
    assert_eq!(report.live_objects, intrinsics);
}

#[test]
fn active_iterator_keeps_collection_alive_and_swept_iterator_reclaims() {
    let mut realm = Realm::new();
    let intrinsics = realm.stats().live_objects;

    let m = realm.new_map().unwrap();
    realm
        .map_set(m, JsValue::string("a"), JsValue::Number(1.0))
        .unwrap();
    realm
        .map_set(m, JsValue::string("b"), JsValue::Number(2.0))
        .unwrap();
    let it = realm.map_keys(m).unwrap();
    let rit = realm.root_object(it, RootKind::Host);

    // Drop nothing else — `m` is NOT rooted directly, only `it` is rooted!
    let (v0, done0) = realm.iterator_next(it).unwrap();
    assert!(!done0);
    assert_eq!(v0.to_string_primitive().unwrap().to_string_lossy(), "a");

    let r1 = realm.collect_garbage().unwrap();
    assert_eq!(r1.reclaimed_objects, 0);
    assert!(
        realm.heap().contains(m),
        "unexhausted iterator keeps target Map alive"
    );

    // Exhaust iterator; next GC may reclaim `m` while `it` stays rooted as exhausted!
    let (v1, done1) = realm.iterator_next(it).unwrap();
    assert!(!done1);
    assert_eq!(v1.to_string_primitive().unwrap().to_string_lossy(), "b");
    let (_, done2) = realm.iterator_next(it).unwrap();
    assert!(done2);

    let r2 = realm.collect_garbage().unwrap();
    assert_eq!(r2.reclaimed_objects, 1);
    assert!(!realm.heap().contains(m));

    realm.remove_root(rit).unwrap();
    let r3 = realm.collect_garbage().unwrap();
    assert_eq!(r3.reclaimed_objects, 1);
    assert_eq!(r3.live_objects, intrinsics);
}

#[test]
fn repeated_collection_create_delete_and_limit_recovery_stays_bounded() {
    let intrinsics = Realm::new().stats().live_objects;
    let mut realm = Realm::with_config(RealmConfig {
        limits: Limits {
            max_objects: intrinsics + 1500,
            max_bytes: 2 * 1024 * 1024,
        },
        gc: GcConfig {
            auto_collect: true,
            initial_object_threshold: 400,
            initial_byte_threshold: 256 * 1024,
            ..Default::default()
        },
        ..Default::default()
    });

    for cycle in 0..20 {
        let m = realm.new_map().unwrap();
        let rm = realm.root_object(m, RootKind::Host);
        for i in 0..100 {
            let obj = realm.new_object().unwrap();
            realm
                .map_set(
                    m,
                    JsValue::Object(obj),
                    JsValue::Number(f64::from(cycle * 100 + i)),
                )
                .unwrap();
        }
        assert_eq!(realm.map_size(m).unwrap(), 100);
        realm.map_clear(m).unwrap();
        assert_eq!(realm.map_size(m).unwrap(), 0);
        realm.remove_root(rm).unwrap();
        realm.safepoint().unwrap();
    }

    let final_rep = realm.collect_garbage().unwrap();
    assert_eq!(final_rep.live_objects, intrinsics);

    // Exhaust max_objects cleanly when rooted, leaving heap valid.
    let mut scope = realm.root_scope();
    let m = scope.realm().new_map().unwrap();
    scope.root_object(m);
    let mut hit = false;
    for _ in 0..2000 {
        match scope.realm().new_object() {
            Ok(o) => {
                scope.root_object(o);
            }
            Err(Abrupt::MemoryLimit(ml)) => {
                assert_eq!(ml.kind, LimitKind::Objects);
                hit = true;
                break;
            }
            Err(other) => panic!("unexpected {other:?}"),
        }
    }
    assert!(hit);
}
