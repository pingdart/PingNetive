//! M3 garbage collection, pause-time, and heap accounting benchmarks.
//!
//! Run in release mode:
//!   cargo run --release -p pingnative-js-runtime --example measure_gc

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use pingnative_js_runtime::*;

struct Counting;
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK_BYTES: AtomicUsize = AtomicUsize::new(0);

fn bump_peak(cur: usize) {
    let mut prev = PEAK_BYTES.load(Ordering::Relaxed);
    while cur > prev {
        match PEAK_BYTES.compare_exchange_weak(prev, cur, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(actual) => prev = actual,
        }
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let cur = LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        bump_peak(cur);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if new_size >= layout.size() {
            let diff = new_size - layout.size();
            let cur = LIVE_BYTES.fetch_add(diff, Ordering::Relaxed) + diff;
            bump_peak(cur);
        } else {
            LIVE_BYTES.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn percentile(sorted: &[u64], pct: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() - 1) as f64 * pct / 100.0).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn bench_scale(n: usize, samples: usize) {
    let key = PropKey::named("next");
    let mut pause_samples = Vec::with_capacity(samples);
    let mut last_mark_ns = 0u64;
    let mut last_sweep_ns = 0u64;
    let mut last_alloc_ns = 0u64;
    let mut last_live = 0usize;
    let mut last_reclaimed = 0usize;
    let mut est_bytes = 0usize;
    let mut real_bytes = 0usize;
    let mut peak_bytes = 0usize;

    for s in 0..samples {
        let base_live = LIVE_BYTES.load(Ordering::Relaxed);
        PEAK_BYTES.store(base_live, Ordering::Relaxed);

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

        let t_alloc = Instant::now();
        // Half live linked list, half unreachable garbage.
        let live_n = n / 2;
        let dead_n = n - live_n;
        let mut head = realm.new_object().unwrap();
        for _ in 1..live_n {
            let node = realm.new_object().unwrap();
            realm.put(node, key.clone(), JsValue::Object(head)).unwrap();
            head = node;
        }
        let _root = realm.root_object(head, RootKind::Host);
        for _ in 0..dead_n {
            let node = realm.new_object().unwrap();
            realm.put(node, key.clone(), JsValue::Number(1.0)).unwrap();
        }
        last_alloc_ns = t_alloc.elapsed().as_nanos() as u64;

        if s == 0 {
            est_bytes = realm.stats().bytes_in_use;
            real_bytes = LIVE_BYTES.load(Ordering::Relaxed).saturating_sub(base_live);
        }

        let report = realm.collect_garbage().unwrap();
        pause_samples.push(report.total_ns);
        last_mark_ns = report.mark_ns;
        last_sweep_ns = report.sweep_ns;
        last_live = report.live_objects;
        last_reclaimed = report.reclaimed_objects;
        peak_bytes = peak_bytes.max(PEAK_BYTES.load(Ordering::Relaxed).saturating_sub(base_live));
    }

    pause_samples.sort_unstable();
    let p50 = percentile(&pause_samples, 50.0);
    let p95 = percentile(&pause_samples, 95.0);
    let p99 = percentile(&pause_samples, 99.0);
    let max = *pause_samples.last().unwrap_or(&0);
    let throughput = (n as f64) / (last_alloc_ns as f64 / 1e9);
    let acc_pct = if real_bytes > 0 {
        (est_bytes as f64 / real_bytes as f64) * 100.0
    } else {
        100.0
    };

    println!(
        "{n:>9} objs | alloc {:>6.2} M/s | mark {:>7.3} ms | sweep {:>7.3} ms | p50 {:>7.3} ms | p95 {:>7.3} ms | p99 {:>7.3} ms | max {:>7.3} ms | live {:>7} | recl {:>7} | est {:>7.2} MiB vs real {:>7.2} MiB ({:>5.1}%) | peak {:>7.2} MiB",
        throughput / 1e6,
        last_mark_ns as f64 / 1e6,
        last_sweep_ns as f64 / 1e6,
        p50 as f64 / 1e6,
        p95 as f64 / 1e6,
        p99 as f64 / 1e6,
        max as f64 / 1e6,
        last_live,
        last_reclaimed,
        est_bytes as f64 / (1024.0 * 1024.0),
        real_bytes as f64 / (1024.0 * 1024.0),
        acc_pct,
        peak_bytes as f64 / (1024.0 * 1024.0),
    );
}

fn bench_repeated_cycles() {
    let base_live = LIVE_BYTES.load(Ordering::Relaxed);
    let mut realm = Realm::with_config(RealmConfig {
        gc: GcConfig {
            auto_collect: false,
            ..Default::default()
        },
        ..Default::default()
    });
    let anchor = realm.new_object().unwrap();
    let _root = realm.root_object(anchor, RootKind::Module);
    let k_idx = PropKey::named("i");

    println!("\n== repeated cycles (20 cycles x 25,000 objects) ==");
    for cycle in 0..20 {
        for i in 0..25_000 {
            let o = realm.new_object().unwrap();
            realm
                .put(o, k_idx.clone(), JsValue::Number(f64::from(i)))
                .unwrap();
        }
        let report = realm.collect_garbage().unwrap();
        if cycle == 0 || cycle == 9 || cycle == 19 {
            let real_live = LIVE_BYTES.load(Ordering::Relaxed).saturating_sub(base_live);
            println!(
                "cycle {:>2}: reclaimed={:>5} live={:>2} total_pause={:.3} ms est={} B real={} B",
                cycle + 1,
                report.reclaimed_objects,
                report.live_objects,
                report.total_ns as f64 / 1e6,
                report.live_bytes,
                real_live
            );
        }
    }
}

fn main() {
    println!("== M3 GC scale & accounting benchmarks (release, Counting GlobalAlloc) ==");
    bench_scale(1_000, 20);
    bench_scale(10_000, 15);
    bench_scale(100_000, 10);
    bench_scale(1_000_000, 3);
    bench_repeated_cycles();
}
