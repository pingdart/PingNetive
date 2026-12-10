//! Tests for the approved ownership model (M0 audit section 1.2):
//!
//! * a realm is `Send` but not `Sync` — it may move between threads, never be shared;
//! * access is exclusive: mutation needs `&mut Realm`, so sharing requires a `Mutex`;
//! * handles carry no pointers and are validated on every use, including across realms;
//! * native callbacks receive the realm exclusively.

use std::sync::{Arc, Mutex};
use std::thread;

use pingnative_js_runtime::*;

fn key(s: &str) -> PropKey {
    PropKey::named(s)
}

fn assert_send<T: Send>() {}
fn assert_send_sync<T: Send + Sync>() {}

// Compiles only if `T` is NOT `Sync` (the ambiguity trick used by `static_assertions`).
trait AmbiguousIfSync<A> {
    fn some_item() {}
}
impl<T: ?Sized> AmbiguousIfSync<()> for T {}
impl<T: ?Sized + Sync> AmbiguousIfSync<u8> for T {}

#[test]
fn a_realm_is_send_but_deliberately_not_sync() {
    assert_send::<Realm>();
    <Realm as AmbiguousIfSync<_>>::some_item();

    // Everything that crosses the boundary is plain data.
    assert_send_sync::<JsValue>();
    assert_send_sync::<JsString>();
    assert_send_sync::<ObjectId>();
    assert_send_sync::<PropKey>();
    assert_send::<Abrupt>();
}

#[test]
fn a_realm_can_move_between_threads_and_its_handles_stay_valid() {
    // Created on one thread (as the Android engine is)…
    let (mut realm, original) = thread::spawn(|| {
        let mut realm = Realm::new();
        let o = realm.new_object().unwrap();
        realm
            .put(o, key("created_on"), JsValue::string("thread A"))
            .unwrap();
        (realm, o)
    })
    .join()
    .unwrap();

    // …used on another…
    realm
        .put(original, key("used_on"), JsValue::string("main"))
        .unwrap();
    let list = realm
        .new_array_from(vec![JsValue::Object(original)])
        .unwrap();

    // …moved again, and the same handles still resolve to the same objects.
    let realm = thread::spawn(move || {
        let mut realm = realm;
        assert!(matches!(
            realm.get(original, &key("created_on")).unwrap(),
            JsValue::String(_)
        ));
        realm
            .array_push(list, &[JsValue::Object(original)])
            .unwrap();
        realm
    })
    .join()
    .unwrap();

    assert_eq!(realm.array_length(list).unwrap(), 2);
    let first = realm.array_element(list, 0).unwrap().unwrap();
    let second = realm.array_element(list, 1).unwrap().unwrap();
    assert!(
        strict_equals(&first, &second),
        "both elements are the same object"
    );
    assert!(strict_equals(&first, &JsValue::Object(original)));
}

#[test]
fn sharing_a_realm_requires_a_lock_and_stays_consistent_under_contention() {
    let mut realm = Realm::new();
    let counter = realm.new_object().unwrap();
    realm.put(counter, key("n"), JsValue::Number(0.0)).unwrap();
    let shared = Arc::new(Mutex::new(realm));

    let workers: Vec<_> = (0..8)
        .map(|_| {
            let shared = Arc::clone(&shared);
            thread::spawn(move || {
                for _ in 0..500 {
                    let mut realm = shared.lock().unwrap();
                    let n = match realm.get(counter, &key("n")).unwrap() {
                        JsValue::Number(n) => n,
                        other => panic!("{other:?}"),
                    };
                    realm
                        .put(counter, key("n"), JsValue::Number(n + 1.0))
                        .unwrap();
                }
            })
        })
        .collect();
    for w in workers {
        w.join().unwrap();
    }

    let mut realm = shared.lock().unwrap();
    assert_eq!(
        realm.get(counter, &key("n")).unwrap().to_number_primitive(),
        Ok(4000.0)
    );
}

#[test]
fn a_handle_from_another_realm_is_rejected_even_with_matching_index_and_generation() {
    let mut a = Realm::new();
    let mut b = Realm::new();
    assert_ne!(a.id(), b.id());
    let in_a = a.new_object().unwrap();
    let in_b = b.new_object().unwrap();
    assert_eq!(
        (in_a.index(), in_a.generation()),
        (in_b.index(), in_b.generation()),
        "the test needs colliding index and generation"
    );

    a.put(in_a, key("secret"), JsValue::string("a's data"))
        .unwrap();
    for result in [b.get(in_a, &key("secret")), a.get(in_b, &key("secret"))] {
        match result {
            Err(Abrupt::InvalidHandle(HeapError::Foreign { .. })) => {}
            other => panic!("expected a foreign-handle error, got {other:?}"),
        }
    }
    assert!(matches!(
        b.put(in_a, key("x"), JsValue::Null),
        Err(Abrupt::InvalidHandle(_))
    ));
    assert!(matches!(b.free_object(in_a), Err(Abrupt::InvalidHandle(_))));
    assert!(
        matches!(a.get(in_a, &key("secret")).unwrap(), JsValue::String(_)),
        "a foreign attempt did not disturb the owner"
    );

    // A foreign handle is also refused when stored into this realm's objects.
    assert!(
        b.new_array_from(vec![JsValue::Object(in_a)]).is_ok(),
        "storing is allowed (it is just data)…"
    );
    let holder = b.new_array_from(vec![JsValue::Object(in_a)]).unwrap();
    let stored = b.array_element(holder, 0).unwrap().unwrap();
    let JsValue::Object(stored) = stored else {
        panic!()
    };
    assert!(
        b.get(stored, &key("secret")).is_err(),
        "…but dereferencing it fails"
    );
}

#[test]
fn realms_created_on_different_threads_get_distinct_ids() {
    let ids: Vec<RealmId> = (0..16)
        .map(|_| thread::spawn(|| Realm::new().id()))
        .collect::<Vec<_>>()
        .into_iter()
        .map(|h| h.join().unwrap())
        .collect();
    let mut sorted: Vec<u64> = ids.iter().map(|i| i.raw()).collect();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 16);
}

fn allocate_and_mutate(realm: &mut Realm, call: &CallContext<'_>) -> JsResult<JsValue> {
    // A native callback owns the realm exclusively for the duration of the call: it can allocate,
    // mutate and return new handles. Handles it receives are re-validated on use.
    let created = realm.new_object()?;
    if let Some(JsValue::Object(target)) = call.args.first() {
        realm.put(
            *target,
            PropKey::named("touched_by_callback"),
            JsValue::Bool(true),
        )?;
        realm.put(created, PropKey::named("target"), JsValue::Object(*target))?;
    }
    Ok(JsValue::Object(created))
}

#[test]
fn a_native_callback_receives_the_realm_exclusively_and_may_allocate_and_mutate() {
    let mut realm = Realm::new();
    realm.set_dispatcher(allocate_and_mutate);
    let target = realm.new_object().unwrap();
    let f = realm
        .new_function(FunctionSpec {
            code: CodeId(0),
            env: None,
            name: JsString::new("cb"),
            length: 1,
            kind: FunctionKind::Arrow,
        })
        .unwrap();

    let before = realm.stats().live_objects;
    let result = realm
        .call(
            &JsValue::Object(f),
            JsValue::Undefined,
            &[JsValue::Object(target)],
        )
        .unwrap();
    assert_eq!(realm.stats().live_objects, before + 1);
    assert!(matches!(
        realm.get(target, &key("touched_by_callback")).unwrap(),
        JsValue::Bool(true)
    ));
    let JsValue::Object(created) = result else {
        panic!()
    };
    assert!(strict_equals(
        &realm.get(created, &key("target")).unwrap(),
        &JsValue::Object(target)
    ));
}

#[test]
fn host_callback_queues_hold_plain_handles_and_run_on_the_realm_owner() {
    // A worker thread only produces plain data (here: which callback to run and its argument).
    let (tx, rx) = std::sync::mpsc::channel::<(u32, f64)>();
    let worker = thread::spawn(move || {
        for i in 0..5 {
            tx.send((i, f64::from(i) * 2.0)).unwrap();
        }
    });
    worker.join().unwrap();

    // The thread that owns the realm turns it into heap values and runs the callbacks.
    let mut realm = Realm::new();
    let log = realm.new_array().unwrap();
    for (id, payload) in rx.try_iter() {
        let event = realm.new_object().unwrap();
        realm
            .put(event, key("id"), JsValue::Number(f64::from(id)))
            .unwrap();
        realm
            .put(event, key("payload"), JsValue::Number(payload))
            .unwrap();
        realm.array_push(log, &[JsValue::Object(event)]).unwrap();
    }
    assert_eq!(realm.array_length(log).unwrap(), 5);
}

#[test]
fn more_than_65536_realm_creations_never_collide_or_revive_stale_handles() {
    let mut first_realm = Realm::try_new().unwrap();
    let first_id = first_realm.id();
    let stale_handle = first_realm.new_object().unwrap();
    drop(first_realm);

    let mut seen_ids = std::collections::HashSet::with_capacity(66_000);
    seen_ids.insert(first_id);

    // Create and destroy 66,000 realms (> 2^16 = 65,536). None may collide or accept `stale_handle`.
    for _ in 0..66_000 {
        let mut r = Realm::try_new().unwrap();
        assert!(
            seen_ids.insert(r.id()),
            "realm id {:?} collided after wrap boundary",
            r.id()
        );
        let probe = r.get(stale_handle, &key("x"));
        assert!(
            matches!(
                probe,
                Err(Abrupt::InvalidHandle(HeapError::Foreign { handle, .. })) if handle == stale_handle
            ),
            "recreated realm must reject stale handle from destroyed realm, got {probe:?}"
        );
    }
}
