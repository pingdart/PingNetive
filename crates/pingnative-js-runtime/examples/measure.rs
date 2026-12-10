//! Memory and performance measurements for the M1 primitives.
//!
//! Run in release mode:
//!   cargo run --release -p pingnative-js-runtime --example measure
//!
//! Allocation figures come from a counting global allocator (real requested bytes and call
//! counts, not estimates). Timings are the best of several runs of a tight loop; they are
//! microbenchmarks of this crate against plain `std` equivalents, not application benchmarks, and
//! are not comparable to the existing PingNative runtime (which has no equivalent operations).

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use pingnative_js_runtime::number::{number_to_string, string_to_number};
use pingnative_js_runtime::{strict_equals, JsString, JsValue, ObjectId};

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
}

#[global_allocator]
static A: Counting = Counting;

fn alloc_snapshot() -> (usize, usize) {
    (
        ALLOCS.load(Ordering::Relaxed),
        BYTES.load(Ordering::Relaxed),
    )
}

/// A benchmark row: label, measured ns/op, and an optional `std` reference point.
type Row = (&'static str, f64, Option<(&'static str, f64)>);

fn bench<F: FnMut()>(iters: u32, mut f: F) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..7 {
        let t = Instant::now();
        for _ in 0..iters {
            f();
        }
        best = best.min(t.elapsed().as_secs_f64() * 1e9 / f64::from(iters));
    }
    best
}

fn main() {
    println!("== sizes (bytes) ==");
    println!("JsValue            {}", std::mem::size_of::<JsValue>());
    println!("JsString (handle)  {}", std::mem::size_of::<JsString>());
    println!("ObjectId          {}", std::mem::size_of::<ObjectId>());
    println!(
        "StateValue (current runtime, for contrast)  {}",
        std::mem::size_of::<pingnative_runtime::StateValue>()
    );

    println!("\n== allocation per string (counting allocator, 100,000 strings) ==");
    for (label, text) in [
        ("ASCII 16 chars", "abcdefghijklmnop".to_string()),
        (
            "Telugu 16 units",
            "తెలుగుతెలుగుతెలుగు".chars().take(16).collect(),
        ),
    ] {
        let before = alloc_snapshot();
        let mut keep = Vec::with_capacity(100_000);
        let base = alloc_snapshot();
        for _ in 0..100_000 {
            keep.push(JsString::new(&text));
        }
        let after = alloc_snapshot();
        let calls = (after.0 - base.0) as f64 / 100_000.0;
        let bytes = (after.1 - base.1) as f64 / 100_000.0;
        println!("{label:<16} {calls:.1} allocations, {bytes:.1} bytes requested per string (vec setup {} B)", base.1 - before.1);
        black_box(&keep);
    }
    println!("(String::from for the same 16 ASCII chars: 1 allocation, 16 bytes)");

    println!("\n== timings (ns/op, best of 7, release) ==");
    let a = JsString::new("abcdefghijklmnop");
    let b = JsString::new("abcdefghijklmnop");
    let (sa, sb) = (
        String::from("abcdefghijklmnop"),
        String::from("abcdefghijklmnop"),
    );
    let (va, vb) = (JsValue::Number(1.5), JsValue::Number(1.5));
    let wide = JsString::new("a😀b😀 తెలుగు hello world");
    let needle = JsString::new("world");

    let rows: Vec<Row> = vec![
        (
            "strict_equals(Number,Number)",
            bench(5_000_000, || {
                black_box(strict_equals(black_box(&va), black_box(&vb)));
            }),
            None,
        ),
        (
            "JsString == (16 ASCII)",
            bench(5_000_000, || {
                black_box(black_box(&a) == black_box(&b));
            }),
            Some((
                "String ==",
                bench(5_000_000, || {
                    black_box(black_box(&sa) == black_box(&sb));
                }),
            )),
        ),
        (
            "JsString::new (16 ASCII)",
            bench(1_000_000, || {
                black_box(JsString::new(black_box("abcdefghijklmnop")));
            }),
            Some((
                "String::from",
                bench(1_000_000, || {
                    black_box(String::from(black_box("abcdefghijklmnop")));
                }),
            )),
        ),
        (
            "slice(2, 10) ASCII",
            bench(2_000_000, || {
                black_box(a.slice(black_box(2.0), Some(10.0)));
            }),
            Some((
                "&str[2..10].to_string()",
                bench(2_000_000, || {
                    black_box(black_box(&sa)[2..10].to_string());
                }),
            )),
        ),
        (
            "slice(1, 12) wide",
            bench(1_000_000, || {
                black_box(wide.slice(black_box(1.0), Some(12.0)));
            }),
            None,
        ),
        (
            "concat ASCII+ASCII",
            bench(1_000_000, || {
                black_box(a.concat(black_box(&b)));
            }),
            Some((
                "String + &str",
                bench(1_000_000, || {
                    black_box(format!("{}{}", black_box(&sa), black_box(&sb)));
                }),
            )),
        ),
        (
            "index_of (wide, 5-unit needle)",
            bench(1_000_000, || {
                black_box(wide.index_of(black_box(&needle), 0.0));
            }),
            None,
        ),
        (
            "number_to_string(123.456)",
            bench(1_000_000, || {
                black_box(number_to_string(black_box(123.456)));
            }),
            Some((
                "f64 Display",
                bench(1_000_000, || {
                    black_box(format!("{}", black_box(123.456f64)));
                }),
            )),
        ),
        (
            "number_to_string(1e21)",
            bench(1_000_000, || {
                black_box(number_to_string(black_box(1e21)));
            }),
            None,
        ),
        (
            "string_to_number(\"123.456\")",
            {
                let s = JsString::new("123.456");
                bench(1_000_000, || {
                    black_box(string_to_number(black_box(&s)));
                })
            },
            Some((
                "str::parse::<f64>",
                bench(1_000_000, || {
                    black_box(black_box("123.456").parse::<f64>().ok());
                }),
            )),
        ),
    ];
    for (label, ns, reference) in rows {
        match reference {
            Some((rl, rns)) => println!("{label:<34} {ns:>9.1}   reference {rl:<26} {rns:>8.1}"),
            None => println!("{label:<34} {ns:>9.1}"),
        }
    }
}
