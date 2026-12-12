//! Memory and performance measurements for the M2 object heap.
//!
//! Run in release mode:
//!   cargo run --release -p pingnative-js-runtime --example measure_heap
//!
//! Allocation figures come from a counting global allocator (requested bytes and call counts, not
//! estimates). Timings are the best of several runs of a tight loop. These are microbenchmarks of
//! this crate; the `StateValue` rows are the *current* runtime's value model, shown for contrast,
//! and are not application benchmarks. The heap is not connected to generated code yet.

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeMap;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use pingnative_js_runtime::*;
use pingnative_runtime::StateValue;

struct Counting;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(new_size, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn snapshot() -> (usize, usize) {
    (
        ALLOCS.load(Ordering::Relaxed),
        BYTES.load(Ordering::Relaxed),
    )
}

fn bench<F: FnMut()>(iters: u32, mut f: F) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..5 {
        let t = Instant::now();
        for _ in 0..iters {
            f();
        }
        best = best.min(t.elapsed().as_secs_f64() * 1e9 / f64::from(iters));
    }
    best
}

fn key(s: &str) -> PropKey {
    PropKey::named(s)
}

/// Allocation calls and requested bytes to build `count` values, per value.
fn footprint<T>(count: usize, mut build: impl FnMut() -> T) -> (f64, f64, f64) {
    let mut keep = Vec::with_capacity(count);
    let before = snapshot();
    for _ in 0..count {
        keep.push(build());
    }
    let after = snapshot();
    black_box(&keep);
    let n = count as f64;
    (
        (after.0 - before.0) as f64 / n,
        (after.1 - before.1) as f64 / n,
        0.0,
    )
}

fn main() {
    println!("== sizes (bytes) ==");
    println!(
        "JsValue {}   ObjectId {}   PropKey {}   Property {}",
        std::mem::size_of::<JsValue>(),
        std::mem::size_of::<ObjectId>(),
        std::mem::size_of::<PropKey>(),
        std::mem::size_of::<Property>()
    );
    println!(
        "HeapObject {}   StateValue (current runtime) {}",
        std::mem::size_of::<HeapObject>(),
        std::mem::size_of::<StateValue>()
    );

    println!("\n== per-object footprint (counting allocator, 20,000 objects each) ==");
    println!(
        "{:<34} {:>8} {:>10} {:>16}",
        "object", "allocs", "bytes", "heap estimate"
    );
    let n = 20_000;
    let report = |label: &str, allocs: f64, bytes: f64, estimate: f64| {
        println!("{label:<34} {allocs:>8.1} {bytes:>10.1} {estimate:>16.0}");
    };
    {
        let mut realm = Realm::new();
        let (a, b, _) = footprint(n, || realm.new_object().unwrap());
        report(
            "empty object",
            a,
            b,
            realm
                .heap()
                .get(realm.heap().live_ids().last().unwrap())
                .unwrap()
                .accounted_bytes() as f64,
        );
    }
    for props in [1usize, 3, 10] {
        let mut realm = Realm::new();
        // Keys are built once, outside the measured region, so only heap structures are counted.
        let keys: Vec<PropKey> = (0..props).map(|i| key(&format!("p{i}"))).collect();
        let (a, b, _) = footprint(n, || {
            let o = realm.new_object().unwrap();
            for (i, k) in keys.iter().enumerate() {
                realm.put(o, k.clone(), JsValue::Number(i as f64)).unwrap();
            }
            o
        });
        let est = realm
            .heap()
            .get(realm.heap().live_ids().last().unwrap())
            .unwrap()
            .accounted_bytes() as f64;
        report(
            &format!(
                "object with {props} propert{}",
                if props == 1 { "y" } else { "ies" }
            ),
            a,
            b,
            est,
        );
    }
    {
        let mut realm = Realm::new();
        let (a, b, _) = footprint(n, || realm.new_array().unwrap());
        report(
            "empty array",
            a,
            b,
            realm
                .heap()
                .get(realm.heap().live_ids().last().unwrap())
                .unwrap()
                .accounted_bytes() as f64,
        );
        let (a, b, _) = footprint(n, || {
            realm
                .new_array_from((0..10).map(f64::from).map(JsValue::Number).collect())
                .unwrap()
        });
        report(
            "array of 10 numbers",
            a - 1.0,
            b,
            realm
                .heap()
                .get(realm.heap().live_ids().last().unwrap())
                .unwrap()
                .accounted_bytes() as f64,
        );
        let (a, b, _) = footprint(2000, || {
            realm
                .new_array_from((0..1000).map(f64::from).map(JsValue::Number).collect())
                .unwrap()
        });
        report(
            "array of 1000 numbers",
            a - 1.0,
            b,
            realm
                .heap()
                .get(realm.heap().live_ids().last().unwrap())
                .unwrap()
                .accounted_bytes() as f64,
        );
        let (a, b, _) = footprint(n, || {
            realm
                .new_function(FunctionSpec {
                    code: CodeId(0),
                    env: None,
                    name: JsString::new("f"),
                    length: 1,
                    kind: FunctionKind::Arrow,
                })
                .unwrap()
        });
        report(
            "function (length + name)",
            a,
            b,
            realm
                .heap()
                .get(realm.heap().live_ids().last().unwrap())
                .unwrap()
                .accounted_bytes() as f64,
        );
        let (a, b, _) = footprint(n, || realm.new_scope(None, 4).unwrap());
        report(
            "scope with 4 bindings",
            a,
            b,
            realm
                .heap()
                .get(realm.heap().live_ids().last().unwrap())
                .unwrap()
                .accounted_bytes() as f64,
        );
    }
    for props in [3usize, 10] {
        let (a, b, _) = footprint(n, || {
            let mut m = BTreeMap::new();
            for i in 0..props {
                m.insert(format!("p{i}"), StateValue::Int(i as i64));
            }
            StateValue::Object(m)
        });
        println!(
            "{:<34} {:>8.1} {:>10.1} {:>16}",
            format!("StateValue object, {props} props"),
            a,
            b,
            "(contrast)"
        );
    }
    println!(
        "(estimate = the heap's own accounting for that object; \"allocs\"/\"bytes\" are measured)"
    );

    println!("\n== timings (ns/op, best of 5, release) ==");
    let mut realm = Realm::new();
    let o3 = realm.new_object().unwrap();
    for k in ["a", "b", "c"] {
        realm.put(o3, key(k), JsValue::Number(1.0)).unwrap();
    }
    let o100 = realm.new_object().unwrap();
    for i in 0..100 {
        realm
            .put(o100, key(&format!("k{i}")), JsValue::Number(1.0))
            .unwrap();
    }
    let proto3 = {
        let a = realm.new_object().unwrap();
        realm.put(a, key("deep"), JsValue::Number(1.0)).unwrap();
        let b = realm.new_object_with_prototype(Some(a)).unwrap();
        let c = realm.new_object_with_prototype(Some(b)).unwrap();
        realm.new_object_with_prototype(Some(c)).unwrap()
    };
    let (ka, kmid, kmiss, kdeep) = (key("a"), key("k50"), key("absent"), key("deep"));

    let mut rows: Vec<(String, f64)> = Vec::new();
    let mut add = |label: &str, ns: f64| rows.push((label.to_string(), ns));

    add("heap.get(id) (handle lookup)", {
        let id = o3;
        let heap_ref = realm.heap();
        bench(5_000_000, || {
            black_box(heap_ref.get(black_box(id)).is_ok());
        })
    });
    add(
        "get own property (3-property object)",
        bench(2_000_000, || {
            black_box(realm.get(o3, black_box(&ka)).unwrap());
        }),
    );
    add(
        "get own property (100-property object)",
        bench(2_000_000, || {
            black_box(realm.get(o100, black_box(&kmid)).unwrap());
        }),
    );
    add(
        "get missing property (miss through 4-deep chain)",
        bench(1_000_000, || {
            black_box(realm.get(proto3, black_box(&kmiss)).unwrap());
        }),
    );
    add(
        "get inherited property (3 levels up)",
        bench(1_000_000, || {
            black_box(realm.get(proto3, black_box(&kdeep)).unwrap());
        }),
    );
    add(
        "put existing property",
        bench(2_000_000, || {
            realm
                .put(o3, ka.clone(), black_box(JsValue::Number(2.0)))
                .unwrap();
        }),
    );
    add(
        "put existing property (100-property object)",
        bench(1_000_000, || {
            realm
                .put(o100, kmid.clone(), black_box(JsValue::Number(2.0)))
                .unwrap();
        }),
    );
    add("StateValue get_prop (3 props, contrast)", {
        let mut m = BTreeMap::new();
        for k in ["a", "b", "c"] {
            m.insert(k.to_string(), StateValue::Int(1));
        }
        let v = StateValue::Object(m);
        bench(5_000_000, || {
            black_box(black_box(&v).get_prop("a"));
        })
    });
    add("StateValue clone (3 props, contrast: copy semantics)", {
        let mut m = BTreeMap::new();
        for k in ["a", "b", "c"] {
            m.insert(k.to_string(), StateValue::Int(1));
        }
        let v = StateValue::Object(m);
        bench(1_000_000, || {
            black_box(black_box(&v).clone());
        })
    });

    let mut fresh = Realm::new();
    add(
        "new_object",
        bench(200_000, || {
            black_box(fresh.new_object().unwrap());
        }),
    );
    let mut fresh = Realm::new();
    add("new_object + 3 puts", {
        let (a, b, c) = (key("a"), key("b"), key("c"));
        bench(100_000, || {
            let o = fresh.new_object().unwrap();
            fresh.put(o, a.clone(), JsValue::Number(1.0)).unwrap();
            fresh.put(o, b.clone(), JsValue::Number(2.0)).unwrap();
            fresh.put(o, c.clone(), JsValue::Number(3.0)).unwrap();
        })
    });
    let mut fresh = Realm::new();
    add(
        "allocate + free (slot reuse)",
        bench(1_000_000, || {
            let o = fresh.new_object().unwrap();
            fresh.free_object(black_box(o)).unwrap();
        }),
    );
    add("new_array", {
        let mut cfg = pingnative_js_runtime::RealmConfig::default();
        cfg.limits.max_bytes = 1024 * 1024 * 1024;
        let mut r = Realm::with_config(cfg);
        bench(200_000, || {
            black_box(r.new_array().unwrap());
        })
    });

    let arr = realm
        .new_array_from((0..1000).map(f64::from).map(JsValue::Number).collect())
        .unwrap();
    add(
        "array_element (dense, 1000)",
        bench(5_000_000, || {
            black_box(realm.array_element(arr, black_box(500)).unwrap());
        }),
    );
    add("put array index (existing)", {
        let k = PropKey::Index(500);
        bench(2_000_000, || {
            realm
                .put(arr, k.clone(), black_box(JsValue::Number(1.0)))
                .unwrap();
        })
    });
    add("array_push (amortized, 1M pushes)", {
        let mut cfg = pingnative_js_runtime::RealmConfig::default();
        cfg.limits.max_bytes = 1024 * 1024 * 1024;
        let mut r = Realm::with_config(cfg);
        let a = r.new_array().unwrap();
        bench(200_000, || {
            r.array_push(a, &[black_box(JsValue::Number(1.0))]).unwrap();
        })
    });
    add("push + pop pair", {
        let mut cfg = pingnative_js_runtime::RealmConfig::default();
        cfg.limits.max_bytes = 1024 * 1024 * 1024;
        let mut r = Realm::with_config(cfg);
        let a = r.new_array().unwrap();
        bench(1_000_000, || {
            r.array_push(a, &[JsValue::Number(1.0)]).unwrap();
            black_box(r.array_pop(a).unwrap());
        })
    });
    add("shift + push pair (100-element array, O(n))", {
        let mut cfg = pingnative_js_runtime::RealmConfig::default();
        cfg.limits.max_bytes = 1024 * 1024 * 1024;
        let mut r = Realm::with_config(cfg);
        let a = r
            .new_array_from((0..100).map(f64::from).map(JsValue::Number).collect())
            .unwrap();
        bench(200_000, || {
            let v = r.array_shift(a).unwrap();
            r.array_push(a, &[v]).unwrap();
        })
    });
    add("unshift + pop pair (100-element array, O(n))", {
        let mut cfg = pingnative_js_runtime::RealmConfig::default();
        cfg.limits.max_bytes = 1024 * 1024 * 1024;
        let mut r = Realm::with_config(cfg);
        let a = r
            .new_array_from((0..100).map(f64::from).map(JsValue::Number).collect())
            .unwrap();
        bench(200_000, || {
            r.array_unshift(a, &[JsValue::Number(1.0)]).unwrap();
            black_box(r.array_pop(a).unwrap());
        })
    });
    add("sparse write at a new index", {
        let mut cfg = pingnative_js_runtime::RealmConfig::default();
        cfg.limits.max_bytes = 1024 * 1024 * 1024;
        let mut r = Realm::with_config(cfg);
        let a = r.new_array().unwrap();
        r.put(a, PropKey::Index(5_000_000), JsValue::Number(1.0))
            .unwrap();
        let mut i = 0u32;
        bench(200_000, || {
            i += 7;
            r.put(a, PropKey::Index(5_000_000 + i), JsValue::Number(1.0))
                .unwrap();
        })
    });
    for (label, ns) in rows {
        println!("{label:<56} {ns:>9.1}");
    }

    println!("\n== large object graphs ==");
    for (label, count) in [
        ("linked list", 1_000_000usize),
        ("binary tree (depth 19)", 1 << 19),
    ] {
        let mut cfg = pingnative_js_runtime::RealmConfig::default();
        cfg.limits.max_bytes = 1024 * 1024 * 1024;
        let mut r = Realm::with_config(cfg);
        let (k_next, k_v, k_left, k_right) = (key("next"), key("v"), key("left"), key("right"));
        let before = snapshot();
        let t = Instant::now();
        let ids: Vec<ObjectId> = if label == "linked list" {
            let mut head = r.new_object().unwrap();
            let head_root =
                r.add_root(JsValue::Object(head), pingnative_js_runtime::RootKind::Host);
            let mut all = vec![head];
            for i in 1..count {
                let node = r.new_object().unwrap();
                let tmp = r.add_root(JsValue::Object(node), pingnative_js_runtime::RootKind::Host);
                r.put(node, k_next.clone(), JsValue::Object(head)).unwrap();
                r.put(node, k_v.clone(), JsValue::Number(i as f64)).unwrap();
                r.update_root(head_root, JsValue::Object(node)).unwrap();
                r.remove_root(tmp).unwrap();
                head = node;
                all.push(node);
            }
            all
        } else {
            let mut all: Vec<ObjectId> = Vec::with_capacity(count);
            let mut tree_root = None;
            for i in 0..count {
                let node = r.new_object().unwrap();
                if i == 0 {
                    tree_root = Some(
                        r.add_root(JsValue::Object(node), pingnative_js_runtime::RootKind::Host),
                    );
                } else {
                    let tmp =
                        r.add_root(JsValue::Object(node), pingnative_js_runtime::RootKind::Host);
                    let parent = all[(i - 1) / 2];
                    let side = if i % 2 == 1 { &k_left } else { &k_right };
                    r.put(parent, side.clone(), JsValue::Object(node)).unwrap();
                    r.remove_root(tmp).unwrap();
                }
                r.put(node, k_v.clone(), JsValue::Number(i as f64)).unwrap();
                all.push(node);
            }
            let _ = tree_root;
            all
        };
        let build = t.elapsed();
        let after = snapshot();
        let stats = r.stats();

        let t = Instant::now();
        let mut edges = 0usize;
        for id in r.heap().live_ids() {
            r.heap().get(id).unwrap().trace(&mut |_| edges += 1);
        }
        let trace = t.elapsed();
        black_box(&ids);
        println!(
            "{label}: {} objects  build {:.0} ms ({:.0} ns/object)  real bytes {:.1} MiB ({:.0} B/object)  heap estimate {:.1} MiB  trace-all {:.0} ms ({:.0} ns/object, {edges} edges)",
            stats.live_objects,
            build.as_secs_f64() * 1e3,
            build.as_secs_f64() * 1e9 / count as f64,
            (after.1 - before.1) as f64 / (1024.0 * 1024.0),
            (after.1 - before.1) as f64 / count as f64,
            stats.bytes_in_use as f64 / (1024.0 * 1024.0),
            trace.as_secs_f64() * 1e3,
            trace.as_secs_f64() * 1e9 / stats.live_objects as f64,
        );
    }
}
