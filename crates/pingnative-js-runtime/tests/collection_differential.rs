//! M4-007: Differential tests comparing `Realm` Map and Set semantics against live Node.js.
//!
//! WeakMap and WeakSet GC reachability is tested deterministically in `collection_gc.rs`
//! without assuming when Node runs garbage collection.

use std::io::Write;
use std::process::{Command, Stdio};

use pingnative_js_runtime::{
    Abrupt, CallContext, CodeId, FunctionKind, FunctionSpec, JsResult, JsString, JsValue, PropKey,
    Realm, RootKind,
};

fn run_node_script(script: &str) -> String {
    let child = Command::new("node")
        .arg("-e")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("node must be available to run differential tests");
    let out = child.wait_with_output().expect("wait node");
    assert!(
        out.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn fmt_val(realm: &mut Realm, v: &JsValue) -> String {
    match v {
        JsValue::Undefined => "U".into(),
        JsValue::Null => "N".into(),
        JsValue::Bool(b) => format!("B:{b}"),
        JsValue::Number(n) => {
            if n.is_nan() {
                "Num:NaN".into()
            } else if *n == 0.0 && n.is_sign_negative() {
                "Num:-0".into()
            } else {
                format!(
                    "Num:{}",
                    pingnative_js_runtime::number::number_to_string(*n)
                )
            }
        }
        JsValue::String(s) => format!("S:{}", s.to_string_lossy()),
        JsValue::BigInt(n) => format!("BigInt:{n}"),
        JsValue::Symbol(_) => "Sym".into(),
        JsValue::Object(id) => {
            if let Ok(JsValue::String(tag)) = realm.get(*id, &PropKey::named("__tag")) {
                format!("Obj:{}", tag.to_string_lossy())
            } else if realm.heap().get(*id).is_ok_and(|o| o.is_callable()) {
                "Fn".into()
            } else if realm.heap().get(*id).is_ok_and(|o| o.is_array()) {
                let len = realm.array_length(*id).unwrap_or(0);
                let mut parts = Vec::with_capacity(len as usize);
                for i in 0..len {
                    let elem = realm
                        .get(*id, &PropKey::Index(i))
                        .unwrap_or(JsValue::Undefined);
                    parts.push(fmt_val(realm, &elem));
                }
                format!("Arr:[{}]", parts.join(","))
            } else {
                "Obj".into()
            }
        }
    }
}

fn dump_map(realm: &mut Realm, map_id: pingnative_js_runtime::ObjectId) -> String {
    let sz = realm.map_size(map_id).unwrap();
    let it = realm.map_entries(map_id).unwrap();
    let mut items = Vec::new();
    loop {
        let (v, done) = realm.iterator_next(it).unwrap();
        if done {
            break;
        }
        let JsValue::Object(pair) = v else { panic!() };
        let k = realm.get(pair, &PropKey::Index(0)).unwrap();
        let val = realm.get(pair, &PropKey::Index(1)).unwrap();
        items.push(format!("{}={}", fmt_val(realm, &k), fmt_val(realm, &val)));
    }
    format!("sz={sz}:[{}]", items.join(";"))
}

fn dump_set(realm: &mut Realm, set_id: pingnative_js_runtime::ObjectId) -> String {
    let sz = realm.set_size(set_id).unwrap();
    let it = realm.set_values(set_id).unwrap();
    let mut items = Vec::new();
    loop {
        let (v, done) = realm.iterator_next(it).unwrap();
        if done {
            break;
        }
        items.push(fmt_val(realm, &v));
    }
    format!("sz={sz}:[{}]", items.join(";"))
}

#[test]
fn scripted_map_and_set_scenarios_match_node() {
    let node_js = r#"
function fmt(v) {
  if (v === undefined) return "U";
  if (v === null) return "N";
  if (typeof v === "boolean") return "B:" + v;
  if (typeof v === "number") {
    if (Number.isNaN(v)) return "Num:NaN";
    if (Object.is(v, -0)) return "Num:-0";
    return "Num:" + String(v);
  }
  if (typeof v === "string") return "S:" + v;
  if (typeof v === "function") return "Fn";
  if (Array.isArray(v)) return "Arr:[" + v.map(fmt).join(",") + "]";
  if (v && typeof v === "object" && v.__tag) return "Obj:" + v.__tag;
  return "Obj";
}
function dumpMap(m) {
  const out = [];
  for (const [k, v] of m.entries()) out.push(fmt(k) + "=" + fmt(v));
  return "sz=" + m.size + ":[" + out.join(";") + "]";
}
function dumpSet(s) {
  const out = [];
  for (const v of s.values()) out.push(fmt(v));
  return "sz=" + s.size + ":[" + out.join(";") + "]";
}
const log = [];
// 1. Distinct objects with identical content, aliases, circular keys, function keys, NaN, +-0, str vs num
const a = { id: 1, __tag: "a" };
const b = { id: 1, __tag: "b" };
const aAlias = a;
const circ = { __tag: "circ" }; circ.self = circ;
const fnKey = function kfn() {};
const m = new Map();
m.set(a, "CRM").set(b, "HRM").set(aAlias, "CRM2").set(circ, 10).set(fnKey, 20)
 .set(NaN, "nan1").set(0/0, "nan2").set(-0, "zero").set("1", "str1").set(1, "num1");
log.push(dumpMap(m));
log.push(fmt(m.get(a)) + "|" + fmt(m.get(b)) + "|" + fmt(m.get(+0)) + "|" + m.has(NaN) + "|" + m.has("[object Object]"));

// 2. Delete + reinsert moves to end; update preserves order
m.set("1", "str1b");
m.delete(b);
m.set(b, "HRM2");
log.push(dumpMap(m));

// 3. Live iteration during mutation
const m2 = new Map([["x", 1], ["y", 2], ["z", 3]]);
const it = m2.entries();
const seen = [];
seen.push(fmt(it.next().value));
m2.delete("y");
m2.set("w", 4);
for (const e of it) seen.push(fmt(e));
log.push(seen.join(","));

// 4. forEach mutation & thisArg
const fe = [];
const m3 = new Map([["p", 10], ["q", 20]]);
m3.forEach(function(v, k) {
  fe.push(this.__tag + ":" + fmt(k) + "=" + fmt(v));
  if (k === "p") { m3.delete("q"); m3.set("r", 30); }
}, { __tag: "ctx" });
log.push(fe.join("|"));

// 5. Set semantics, string code-point iterable, duplicate elimination
const s = new Set("a\u{1F600}a");
s.add(a).add(b).add(aAlias).add(-0).add(+0).add(NaN).add(NaN).add("1").add(1);
log.push(dumpSet(s));

// 6. Constructor errors
let errCount = 0;
for (const bad of [() => new Map(123), () => new Map([1]), () => new Set(456)]) {
  try { bad(); } catch (e) { if (e instanceof TypeError) errCount++; }
}
log.push("errs=" + errCount);
console.log(log.join("\n"));
"#;
    let expected = run_node_script(node_js);

    let mut realm = Realm::new();
    let a = realm.new_object().unwrap();
    realm
        .put(a, PropKey::named("id"), JsValue::Number(1.0))
        .unwrap();
    realm
        .put(a, PropKey::named("__tag"), JsValue::string("a"))
        .unwrap();
    let b = realm.new_object().unwrap();
    realm
        .put(b, PropKey::named("id"), JsValue::Number(1.0))
        .unwrap();
    realm
        .put(b, PropKey::named("__tag"), JsValue::string("b"))
        .unwrap();
    let circ = realm.new_object().unwrap();
    realm
        .put(circ, PropKey::named("__tag"), JsValue::string("circ"))
        .unwrap();
    realm
        .put(circ, PropKey::named("self"), JsValue::Object(circ))
        .unwrap();
    let fn_key = realm
        .new_function(FunctionSpec {
            code: CodeId(1),
            env: None,
            name: JsString::new("kfn"),
            length: 0,
            kind: FunctionKind::Normal,
        })
        .unwrap();

    let mut log = Vec::new();
    let m = realm.new_map().unwrap();
    realm
        .map_set(m, JsValue::Object(a), JsValue::string("CRM"))
        .unwrap();
    realm
        .map_set(m, JsValue::Object(b), JsValue::string("HRM"))
        .unwrap();
    realm
        .map_set(m, JsValue::Object(a), JsValue::string("CRM2"))
        .unwrap();
    realm
        .map_set(m, JsValue::Object(circ), JsValue::Number(10.0))
        .unwrap();
    realm
        .map_set(m, JsValue::Object(fn_key), JsValue::Number(20.0))
        .unwrap();
    realm
        .map_set(m, JsValue::Number(f64::NAN), JsValue::string("nan1"))
        .unwrap();
    realm
        .map_set(
            m,
            JsValue::Number(f64::from_bits(0x7ff8_0000_0000_0001)),
            JsValue::string("nan2"),
        )
        .unwrap();
    realm
        .map_set(m, JsValue::Number(-0.0), JsValue::string("zero"))
        .unwrap();
    realm
        .map_set(m, JsValue::string("1"), JsValue::string("str1"))
        .unwrap();
    realm
        .map_set(m, JsValue::Number(1.0), JsValue::string("num1"))
        .unwrap();
    log.push(dump_map(&mut realm, m));

    let g_a = realm.map_get(m, &JsValue::Object(a)).unwrap();
    let g_b = realm.map_get(m, &JsValue::Object(b)).unwrap();
    let g_z = realm.map_get(m, &JsValue::Number(0.0)).unwrap();
    let h_nan = realm.map_has(m, &JsValue::Number(f64::NAN)).unwrap();
    let h_str_obj = realm
        .map_has(m, &JsValue::string("[object Object]"))
        .unwrap();
    log.push(format!(
        "{}|{}|{}|{}|{}",
        fmt_val(&mut realm, &g_a),
        fmt_val(&mut realm, &g_b),
        fmt_val(&mut realm, &g_z),
        h_nan,
        h_str_obj
    ));

    // 2. Delete + reinsert moves to end; update preserves order
    realm
        .map_set(m, JsValue::string("1"), JsValue::string("str1b"))
        .unwrap();
    realm.map_delete(m, &JsValue::Object(b)).unwrap();
    realm
        .map_set(m, JsValue::Object(b), JsValue::string("HRM2"))
        .unwrap();
    log.push(dump_map(&mut realm, m));

    // 3. Live iteration during mutation
    let p1 = realm
        .new_array_from(vec![JsValue::string("x"), JsValue::Number(1.0)])
        .unwrap();
    let p2 = realm
        .new_array_from(vec![JsValue::string("y"), JsValue::Number(2.0)])
        .unwrap();
    let p3 = realm
        .new_array_from(vec![JsValue::string("z"), JsValue::Number(3.0)])
        .unwrap();
    let init_arr = realm
        .new_array_from(vec![
            JsValue::Object(p1),
            JsValue::Object(p2),
            JsValue::Object(p3),
        ])
        .unwrap();
    let m2 = realm
        .new_map_from_iterable(&JsValue::Object(init_arr))
        .unwrap();
    let it = realm.map_entries(m2).unwrap();
    let mut seen = Vec::new();
    let (v0, _) = realm.iterator_next(it).unwrap();
    seen.push(fmt_val(&mut realm, &v0));
    realm.map_delete(m2, &JsValue::string("y")).unwrap();
    realm
        .map_set(m2, JsValue::string("w"), JsValue::Number(4.0))
        .unwrap();
    loop {
        let (v, done) = realm.iterator_next(it).unwrap();
        if done {
            break;
        }
        seen.push(fmt_val(&mut realm, &v));
    }
    log.push(seen.join(","));

    // 4. forEach mutation & thisArg
    let fe_log = realm.new_array().unwrap();
    let fe_root = realm.root_object(fe_log, RootKind::Host);
    let q1 = realm
        .new_array_from(vec![JsValue::string("p"), JsValue::Number(10.0)])
        .unwrap();
    let q2 = realm
        .new_array_from(vec![JsValue::string("q"), JsValue::Number(20.0)])
        .unwrap();
    let m3_init = realm
        .new_array_from(vec![JsValue::Object(q1), JsValue::Object(q2)])
        .unwrap();
    let m3 = realm
        .new_map_from_iterable(&JsValue::Object(m3_init))
        .unwrap();
    let ctx = realm.new_object().unwrap();
    realm
        .put(ctx, PropKey::named("__tag"), JsValue::string("ctx"))
        .unwrap();

    fn on_entry(realm: &mut Realm, call: &CallContext<'_>) -> JsResult<JsValue> {
        let JsValue::Object(this_id) = *call.this else {
            unreachable!()
        };
        let tag = realm
            .get(this_id, &PropKey::named("__tag"))?
            .to_string_primitive()
            .unwrap()
            .to_string_lossy();
        let val = &call.args[0];
        let key = &call.args[1];
        let JsValue::Object(map_id) = call.args[2] else {
            unreachable!()
        };
        let line = format!("{tag}:{}={}", fmt_val(realm, key), fmt_val(realm, val));
        // Append to fe_log stored on `this.__log`.
        let JsValue::Object(arr_id) = realm.get(this_id, &PropKey::named("__log"))? else {
            unreachable!()
        };
        realm.array_push(arr_id, &[JsValue::string(&line)])?;
        if let JsValue::String(ks) = key {
            if ks.to_string_lossy() == "p" {
                realm.map_delete(map_id, &JsValue::string("q"))?;
                realm.map_set(map_id, JsValue::string("r"), JsValue::Number(30.0))?;
            }
        }
        Ok(JsValue::Undefined)
    }
    realm
        .put(ctx, PropKey::named("__log"), JsValue::Object(fe_log))
        .unwrap();
    realm.set_dispatcher(on_entry);
    let cb = realm
        .new_function(FunctionSpec {
            code: CodeId(1),
            env: None,
            name: JsString::new("on_entry"),
            length: 2,
            kind: FunctionKind::Normal,
        })
        .unwrap();
    realm
        .map_for_each(m3, &JsValue::Object(cb), JsValue::Object(ctx))
        .unwrap();
    let fe_len = realm.array_length(fe_log).unwrap();
    let fe_items: Vec<String> = (0..fe_len)
        .map(|i| {
            realm
                .get(fe_log, &PropKey::Index(i))
                .unwrap()
                .to_string_primitive()
                .unwrap()
                .to_string_lossy()
        })
        .collect();
    log.push(fe_items.join("|"));
    realm.remove_root(fe_root).unwrap();

    // 5. Set semantics
    let s = realm
        .new_set_from_iterable(&JsValue::string("a\u{1F600}a"))
        .unwrap();
    realm.set_add(s, JsValue::Object(a)).unwrap();
    realm.set_add(s, JsValue::Object(b)).unwrap();
    realm.set_add(s, JsValue::Object(a)).unwrap();
    realm.set_add(s, JsValue::Number(-0.0)).unwrap();
    realm.set_add(s, JsValue::Number(0.0)).unwrap();
    realm.set_add(s, JsValue::Number(f64::NAN)).unwrap();
    realm.set_add(s, JsValue::Number(f64::NAN)).unwrap();
    realm.set_add(s, JsValue::string("1")).unwrap();
    realm.set_add(s, JsValue::Number(1.0)).unwrap();
    log.push(dump_set(&mut realm, s));

    // 6. Constructor errors
    let mut err_count = 0;
    if matches!(
        realm.new_map_from_iterable(&JsValue::Number(123.0)),
        Err(Abrupt::Throw(_))
    ) {
        err_count += 1;
    }
    let bad_arr = realm.new_array_from(vec![JsValue::Number(1.0)]).unwrap();
    if matches!(
        realm.new_map_from_iterable(&JsValue::Object(bad_arr)),
        Err(Abrupt::Throw(_))
    ) {
        err_count += 1;
    }
    if matches!(
        realm.new_set_from_iterable(&JsValue::Number(456.0)),
        Err(Abrupt::Throw(_))
    ) {
        err_count += 1;
    }
    log.push(format!("errs={err_count}"));

    assert_eq!(log.join("\n"), expected);
}

#[test]
fn deterministic_random_map_and_set_sequences_match_node() {
    let mut seed: u64 = 0x139B_0004_CAFE_BABEu64;
    let mut next_u64 = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };

    // Generate 40 deterministic sequences x 120 ops = 4,800+ observations.
    let mut script = String::from(
        r#"
function fmt(v) {
  if (v === undefined) return "U";
  if (v === null) return "N";
  if (typeof v === "boolean") return "B:" + v;
  if (typeof v === "number") {
    if (Number.isNaN(v)) return "Num:NaN";
    if (Object.is(v, -0)) return "Num:-0";
    return "Num:" + String(v);
  }
  if (typeof v === "string") return "S:" + v;
  if (v && v.__tag) return "Obj:" + v.__tag;
  return "Obj";
}
function snap(m, s) {
  const me = []; for (const [k, v] of m) me.push(fmt(k)+"="+fmt(v));
  const se = []; for (const v of s) se.push(fmt(v));
  return m.size + ":" + me.join(",") + "|" + s.size + ":" + se.join(",");
}
const out = [];
"#,
    );

    let mut realm = Realm::new();
    let o0 = realm.new_object().unwrap();
    realm
        .put(o0, PropKey::named("__tag"), JsValue::string("o0"))
        .unwrap();
    let o1 = realm.new_object().unwrap();
    realm
        .put(o1, PropKey::named("__tag"), JsValue::string("o1"))
        .unwrap();
    let _r0 = realm.root_object(o0, RootKind::Host);
    let _r1 = realm.root_object(o1, RootKind::Host);

    let key_pool = [
        JsValue::Number(1.0),
        JsValue::string("1"),
        JsValue::Number(f64::NAN),
        JsValue::Number(-0.0),
        JsValue::Number(0.0),
        JsValue::Object(o0),
        JsValue::Object(o1),
        JsValue::Undefined,
        JsValue::Null,
        JsValue::Bool(true),
    ];
    let js_pool = [
        "1",
        "\"1\"",
        "NaN",
        "-0",
        "0",
        "o0",
        "o1",
        "undefined",
        "null",
        "true",
    ];

    let mut rust_out = Vec::new();
    for _seq in 0..40 {
        let m = realm.new_map().unwrap();
        let s = realm.new_set().unwrap();
        let rm = realm.root_object(m, RootKind::Host);
        let rs = realm.root_object(s, RootKind::Host);
        script.push_str("{ const o0={__tag:'o0'}, o1={__tag:'o1'}, m=new Map(), s=new Set();\n");
        for step in 0..120 {
            let op = next_u64() % 7;
            let ki = (next_u64() as usize) % key_pool.len();
            let vi = (next_u64() as usize) % key_pool.len();
            match op {
                0 | 1 => {
                    realm
                        .map_set(m, key_pool[ki].clone(), key_pool[vi].clone())
                        .unwrap();
                    script.push_str(&format!("m.set({}, {});\n", js_pool[ki], js_pool[vi]));
                }
                2 => {
                    let g = realm.map_get(m, &key_pool[ki]).unwrap();
                    rust_out.push(fmt_val(&mut realm, &g));
                    script.push_str(&format!("out.push(fmt(m.get({})));\n", js_pool[ki]));
                }
                3 => {
                    let d = realm.map_delete(m, &key_pool[ki]).unwrap();
                    rust_out.push(d.to_string());
                    script.push_str(&format!("out.push(String(m.delete({})));\n", js_pool[ki]));
                }
                4 | 5 => {
                    realm.set_add(s, key_pool[ki].clone()).unwrap();
                    script.push_str(&format!("s.add({});\n", js_pool[ki]));
                }
                _ => {
                    let d = realm.set_delete(s, &key_pool[ki]).unwrap();
                    rust_out.push(d.to_string());
                    script.push_str(&format!("out.push(String(s.delete({})));\n", js_pool[ki]));
                }
            }
            if step % 30 == 29 {
                let mut me = Vec::new();
                let mi = realm.map_entries(m).unwrap();
                loop {
                    let (v, done) = realm.iterator_next(mi).unwrap();
                    if done {
                        break;
                    }
                    let JsValue::Object(pid) = v else {
                        unreachable!()
                    };
                    let k = realm.get(pid, &PropKey::Index(0)).unwrap();
                    let val = realm.get(pid, &PropKey::Index(1)).unwrap();
                    me.push(format!(
                        "{}={}",
                        fmt_val(&mut realm, &k),
                        fmt_val(&mut realm, &val)
                    ));
                }
                let mut se = Vec::new();
                let si = realm.set_values(s).unwrap();
                loop {
                    let (v, done) = realm.iterator_next(si).unwrap();
                    if done {
                        break;
                    }
                    se.push(fmt_val(&mut realm, &v));
                }
                rust_out.push(format!(
                    "{}:{}|{}:{}",
                    realm.map_size(m).unwrap(),
                    me.join(","),
                    realm.set_size(s).unwrap(),
                    se.join(",")
                ));
                script.push_str("out.push(snap(m, s));\n");
            }
        }
        realm.remove_root(rm).unwrap();
        realm.remove_root(rs).unwrap();
        script.push_str("}\n");
    }
    script.push_str("process.stdout.write(out.join('\\n'));\n");

    let mut child = Command::new("node")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn node");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let node_out = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert_eq!(rust_out.join("\n"), node_out);
}
