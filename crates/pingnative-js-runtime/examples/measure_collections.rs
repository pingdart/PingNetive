//! M4-009: Performance and memory measurements for Map, Set, WeakMap, WeakSet, and iteration.
//!
//! Run in release mode:
//!   cargo run --release -p pingnative-js-runtime --example measure_collections

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use pingnative_js_runtime::*;

struct Counting;
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if new_size >= layout.size() {
            LIVE_BYTES.fetch_add(new_size - layout.size(), Ordering::Relaxed);
        } else {
            LIVE_BYTES.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn pct(sorted: &[u64], p: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() - 1) as f64 * p / 100.0).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn bench_map_primitive(n: usize, samples: usize) {
    let mut gc_pauses = Vec::with_capacity(samples);
    let mut ins_ns = 0f64;
    let mut get_ns = 0f64;
    let mut iter_ns = 0f64;
    let mut del_ns = 0f64;
    let mut bytes_per_entry = 0f64;
    let mut est_bytes = 0usize;
    let mut last_mark = 0u64;
    let mut last_sweep = 0u64;

    for s in 0..samples {
        let base = LIVE_BYTES.load(Ordering::Relaxed);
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
        let m = realm.new_map().unwrap();
        let rm = realm.root_object(m, RootKind::Host);

        let t0 = Instant::now();
        for i in 0..n {
            realm
                .map_set(
                    m,
                    JsValue::Number(i as f64),
                    JsValue::Number((i * 2) as f64),
                )
                .unwrap();
        }
        ins_ns = t0.elapsed().as_nanos() as f64 / n as f64;

        if s == 0 {
            let real = LIVE_BYTES.load(Ordering::Relaxed).saturating_sub(base);
            bytes_per_entry = real as f64 / n as f64;
            est_bytes = realm.stats().bytes_in_use;
        }

        let t1 = Instant::now();
        for i in 0..n {
            let _ = realm.map_get(m, &JsValue::Number(i as f64)).unwrap();
        }
        get_ns = t1.elapsed().as_nanos() as f64 / n as f64;

        let t2 = Instant::now();
        let it = realm.map_keys(m).unwrap();
        loop {
            let (_, done) = realm.iterator_next(it).unwrap();
            if done {
                break;
            }
        }
        iter_ns = t2.elapsed().as_nanos() as f64 / n as f64;

        let rep = realm.collect_garbage().unwrap();
        gc_pauses.push(rep.total_ns);
        last_mark = rep.mark_ns;
        last_sweep = rep.sweep_ns;

        let t3 = Instant::now();
        for i in 0..n {
            let _ = realm.map_delete(m, &JsValue::Number(i as f64)).unwrap();
        }
        del_ns = t3.elapsed().as_nanos() as f64 / n as f64;
        realm.remove_root(rm).unwrap();
    }

    gc_pauses.sort_unstable();
    println!(
        "Map(prim)  {n:>7} | ins {:>5.1}ns get {:>5.1}ns iter {:>5.1}ns del {:>5.1}ns | {:>5.1} B/entry (est {:.2} MiB) | GC(n={samples}) mark {:.3}ms sweep {:.3}ms p50 {:.3}ms p95 {:.3}ms p99 {:.3}ms max {:.3}ms",
        ins_ns,
        get_ns,
        iter_ns,
        del_ns,
        bytes_per_entry,
        est_bytes as f64 / (1024.0 * 1024.0),
        last_mark as f64 / 1e6,
        last_sweep as f64 / 1e6,
        pct(&gc_pauses, 50.0) as f64 / 1e6,
        pct(&gc_pauses, 95.0) as f64 / 1e6,
        pct(&gc_pauses, 99.0) as f64 / 1e6,
        *gc_pauses.last().unwrap_or(&0) as f64 / 1e6,
    );
}

fn bench_map_object(n: usize, samples: usize) {
    let mut gc_pauses = Vec::with_capacity(samples);
    let mut ins_ns = 0f64;
    let mut get_ns = 0f64;
    let mut last_mark = 0u64;
    let mut last_sweep = 0u64;

    for _ in 0..samples {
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
        let m = realm.new_map().unwrap();
        let _rm = realm.root_object(m, RootKind::Host);
        let mut keys = Vec::with_capacity(n);
        for _ in 0..n {
            keys.push(realm.new_object().unwrap());
        }
        let t0 = Instant::now();
        for (i, &k) in keys.iter().enumerate() {
            realm
                .map_set(m, JsValue::Object(k), JsValue::Number(i as f64))
                .unwrap();
        }
        ins_ns = t0.elapsed().as_nanos() as f64 / n as f64;
        let t1 = Instant::now();
        for &k in &keys {
            let _ = realm.map_get(m, &JsValue::Object(k)).unwrap();
        }
        get_ns = t1.elapsed().as_nanos() as f64 / n as f64;
        let rep = realm.collect_garbage().unwrap();
        gc_pauses.push(rep.total_ns);
        last_mark = rep.mark_ns;
        last_sweep = rep.sweep_ns;
    }
    gc_pauses.sort_unstable();
    println!(
        "Map(obj)   {n:>7} | ins {:>5.1}ns get {:>5.1}ns | GC(n={samples}) mark {:.3}ms sweep {:.3}ms p50 {:.3}ms p95 {:.3}ms p99 {:.3}ms max {:.3}ms",
        ins_ns,
        get_ns,
        last_mark as f64 / 1e6,
        last_sweep as f64 / 1e6,
        pct(&gc_pauses, 50.0) as f64 / 1e6,
        pct(&gc_pauses, 95.0) as f64 / 1e6,
        pct(&gc_pauses, 99.0) as f64 / 1e6,
        *gc_pauses.last().unwrap_or(&0) as f64 / 1e6,
    );
}

fn bench_set_and_weakmap(n: usize, samples: usize) {
    let mut set_pauses = Vec::with_capacity(samples);
    let mut wm_pauses = Vec::with_capacity(samples);
    let mut set_add_ns = 0f64;
    let mut set_has_ns = 0f64;
    let mut wm_set_ns = 0f64;
    let mut wm_get_ns = 0f64;

    for _ in 0..samples {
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
        let s = realm.new_set().unwrap();
        let _rs = realm.root_object(s, RootKind::Host);
        let t0 = Instant::now();
        for i in 0..n {
            realm.set_add(s, JsValue::Number(i as f64)).unwrap();
        }
        set_add_ns = t0.elapsed().as_nanos() as f64 / n as f64;
        let t1 = Instant::now();
        for i in 0..n {
            let _ = realm.set_has(s, &JsValue::Number(i as f64)).unwrap();
        }
        set_has_ns = t1.elapsed().as_nanos() as f64 / n as f64;
        set_pauses.push(realm.collect_garbage().unwrap().total_ns);

        // WeakMap: half rooted keys, half unrooted keys (ephemeron + weak sweep).
        let wm = realm.new_weak_map().unwrap();
        let _rwm = realm.root_object(wm, RootKind::Host);
        let mut keys = Vec::with_capacity(n);
        for i in 0..n {
            let k = realm.new_object().unwrap();
            if i % 2 == 0 {
                realm.root_object(k, RootKind::Host);
            }
            keys.push(k);
        }
        let t2 = Instant::now();
        for (i, &k) in keys.iter().enumerate() {
            realm
                .weak_map_set(wm, JsValue::Object(k), JsValue::Number(i as f64))
                .unwrap();
        }
        wm_set_ns = t2.elapsed().as_nanos() as f64 / n as f64;
        let t3 = Instant::now();
        for &k in &keys {
            let _ = realm.weak_map_get(wm, &JsValue::Object(k)).unwrap();
        }
        wm_get_ns = t3.elapsed().as_nanos() as f64 / n as f64;
        wm_pauses.push(realm.collect_garbage().unwrap().total_ns);
    }

    set_pauses.sort_unstable();
    wm_pauses.sort_unstable();
    println!(
        "Set(prim)  {n:>7} | add {:>5.1}ns has {:>5.1}ns | GC(n={samples}) p50 {:.3}ms p95 {:.3}ms max {:.3}ms",
        set_add_ns,
        set_has_ns,
        pct(&set_pauses, 50.0) as f64 / 1e6,
        pct(&set_pauses, 95.0) as f64 / 1e6,
        *set_pauses.last().unwrap_or(&0) as f64 / 1e6,
    );
    println!(
        "WeakMap    {n:>7} | set {:>5.1}ns get {:>5.1}ns | Ephemeron+Sweep GC(n={samples}) p50 {:.3}ms p95 {:.3}ms max {:.3}ms",
        wm_set_ns,
        wm_get_ns,
        pct(&wm_pauses, 50.0) as f64 / 1e6,
        pct(&wm_pauses, 95.0) as f64 / 1e6,
        *wm_pauses.last().unwrap_or(&0) as f64 / 1e6,
    );
}

fn main() {
    println!("== M4 collection & ephemeron GC benchmarks (release, Counting GlobalAlloc) ==");
    bench_map_primitive(1_000, 15);
    bench_map_primitive(10_000, 10);
    bench_map_primitive(100_000, 5);
    bench_map_primitive(1_000_000, 3);
    bench_map_object(1_000, 10);
    bench_map_object(10_000, 5);
    bench_map_object(100_000, 3);
    bench_set_and_weakmap(1_000, 10);
    bench_set_and_weakmap(10_000, 5);
    bench_set_and_weakmap(100_000, 3);
}
