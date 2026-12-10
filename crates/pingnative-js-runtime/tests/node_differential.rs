//! Differential tests against live Node.js.
//!
//! The same case set is evaluated by this crate and by Node, and the outputs are compared line by
//! line. The cases are built here (deterministically) and passed to Node on stdin, so Node is the
//! reference for every expected value; nothing is hand-copied.
//!
//! If `node` is not installed the test prints a notice and passes, unless `PN_REQUIRE_NODE=1` is
//! set, in which case a missing `node` fails the test (use that in CI).

use std::io::Write;
use std::process::{Command, Stdio};

use pingnative_js_runtime::number::{number_to_string, string_to_number, to_int32, to_uint32};
use pingnative_js_runtime::{
    loose_equals, same_value, same_value_zero, strict_equals, JsString, JsValue, ObjectCoercion,
    ObjectId, PrimitiveHint,
};

fn hex_num(x: f64) -> String {
    if x.is_nan() {
        "7ff8000000000000".to_string()
    } else {
        format!("{:016x}", x.to_bits())
    }
}

fn unit_list(units: &[u16]) -> String {
    format!(
        "[{}]",
        units
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn uhex(s: &JsString) -> String {
    if s.is_empty() {
        "-".to_string()
    } else {
        s.code_units()
            .map(|u| format!("{u:x}"))
            .collect::<Vec<_>>()
            .join(",")
    }
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

struct NoObjects;
impl ObjectCoercion for NoObjects {
    type Error = ();
    fn to_primitive(&mut self, _: ObjectId, _: PrimitiveHint) -> Result<JsValue, ()> {
        Err(())
    }
}

/// Deterministic xorshift64* generator so the case set is identical on every run.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

fn number_cases() -> Vec<f64> {
    let mut v: Vec<f64> = vec![
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.5,
        0.1,
        0.2,
        0.1 + 0.2,
        1.0 / 3.0,
        123.456,
        1e21,
        1e20,
        1e-7,
        1e-6,
        1.5e-7,
        5e-324,
        f64::MAX,
        f64::MIN_POSITIVE,
        9007199254740992.0,
        9007199254740994.0,
        4294967295.0,
        4294967296.0,
        2147483648.0,
        -2147483649.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        1e23,
        123456789012345680000.0,
        1e100,
        100.0,
        1_000_000.0,
        12345678901234567890.0,
        0.000123,
        2.5,
        -2.5,
        1.7976931348623157e308,
        4.35,
        0.3,
        1e300 * 10.0,
    ];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..1500 {
        v.push(f64::from_bits(rng.next()));
    }
    for _ in 0..800 {
        let r = rng.next();
        let scale = 10f64.powi((rng.next() % 14) as i32);
        v.push(((r % 100_000_000) as f64) / scale);
    }
    for _ in 0..400 {
        v.push((rng.next() % (1 << 53)) as f64);
        v.push(-((rng.next() % (1 << 40)) as f64) / 7.0);
    }
    v
}

fn parse_cases() -> Vec<Vec<u16>> {
    let mut v: Vec<Vec<u16>> = [
        "",
        " ",
        "  12  ",
        "12",
        "-12",
        "+12",
        "1.5",
        ".5",
        "5.",
        "1e3",
        "1E3",
        "1e+3",
        "1e-3",
        "e3",
        "1e",
        "0x10",
        "0X1f",
        "0x",
        "0o17",
        "0b101",
        "0b2",
        "-0x10",
        "+0x10",
        "Infinity",
        "-Infinity",
        "+Infinity",
        "infinity",
        "inf",
        "NaN",
        "nan",
        "1_000",
        "12px",
        "1 2",
        "0.0000001",
        "123456789012345678901234567890",
        "1e400",
        "-1e400",
        "-0",
        "0",
        "00012",
        "\t\n12\r\n",
        "\u{A0}12\u{A0}",
        "0x1fffffffffffff",
        "0xFFFFFFFFFFFFFFFFFF",
        "1.7976931348623157e308",
        "5e-324",
        "2e-324",
        ".",
        "+",
        "-",
        "--1",
        "1..2",
        "0e0",
        ".e1",
        "\u{663}",
        "\u{FEFF}7",
        "7\u{2028}",
        "\u{200B}7",
        "1e5.5",
        "0.1e1",
        "+.5e-1",
        "9".repeat(400).as_str(),
    ]
    .iter()
    .map(|s| utf16(s))
    .collect();
    v.push(vec![0xD83D]);
    v
}

fn string_cases() -> Vec<Vec<u16>> {
    let mut v: Vec<Vec<u16>> = [
        "",
        "a",
        "abc",
        "héllo",
        "😀",
        "a😀b",
        "తెలుగు",
        "abcabc",
        "😀😀",
        "a\u{0}b",
    ]
    .iter()
    .map(|s| utf16(s))
    .collect();
    v.push(vec![0xD83D]); // lone high surrogate
    v.push(vec![0xDE00]); // lone low surrogate
    v.push(vec![0x61, 0x62, 0xD83D]);
    v.push(vec![0xDE00, 0xD83D]); // reversed pair
    v.push(vec![0xFFFF]);
    v.push(vec![0x20, 0x61, 0x20]);
    v.push(vec![0x09, 0x0A, 0xA0, 0x78, 0x3000, 0x2028, 0xFEFF]);
    v
}

fn value_cases() -> Vec<(String, JsValue)> {
    let mut v: Vec<(String, JsValue)> = vec![
        ("[\"u\"]".into(), JsValue::Undefined),
        ("[\"n\"]".into(), JsValue::Null),
        ("[\"b\",1]".into(), JsValue::Bool(true)),
        ("[\"b\",0]".into(), JsValue::Bool(false)),
    ];
    for x in [
        0.0,
        -0.0,
        f64::NAN,
        1.0,
        2.0,
        -1.0,
        f64::INFINITY,
        f64::NEG_INFINITY,
        0.5,
    ] {
        v.push((format!("[\"x\",\"{}\"]", hex_num(x)), JsValue::Number(x)));
    }
    for s in [
        "",
        "0",
        "1",
        "a",
        " ",
        "1.0",
        "NaN",
        "Infinity",
        "-0",
        "0x1",
        "\t1\n",
        "true",
        "null",
        "undefined",
    ] {
        v.push((
            format!("[\"s\",{}]", unit_list(&utf16(s))),
            JsValue::string(s),
        ));
    }
    v
}

const ARGS: [f64; 8] = [-3.0, -1.0, 0.0, 1.0, 2.0, 5.0, f64::INFINITY, f64::NAN];
const FROMS: [f64; 5] = [0.0, 1.0, -1.0, f64::NAN, 100.0];

fn js_num_list(xs: &[f64]) -> String {
    xs.iter()
        .map(|x| {
            if x.is_nan() {
                "NaN".to_string()
            } else if x.is_infinite() {
                "Infinity".to_string()
            } else {
                x.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn fmt_num(x: f64) -> String {
    if x.is_nan() {
        "NaN".to_string()
    } else if x.is_infinite() {
        if x < 0.0 { "-Infinity" } else { "Infinity" }.to_string()
    } else {
        format!("{x}")
    }
}

fn rust_lines(
    nums: &[f64],
    parse: &[Vec<u16>],
    strs: &[Vec<u16>],
    vals: &[(String, JsValue)],
) -> Vec<String> {
    let mut out = Vec::new();
    for x in nums {
        out.push(format!(
            "A {} {} {} {}",
            hex_num(*x),
            number_to_string(*x),
            to_int32(*x),
            to_uint32(*x)
        ));
    }
    for p in parse {
        let s = JsString::from_code_units(p);
        out.push(format!("B {} {}", uhex(&s), hex_num(string_to_number(&s))));
    }
    for (i, (_, a)) in vals.iter().enumerate() {
        for (j, (_, b)) in vals.iter().enumerate() {
            out.push(format!(
                "D {i} {j} {} {} {} {}",
                strict_equals(a, b),
                same_value(a, b),
                same_value_zero(a, b),
                loose_equals(&mut NoObjects, a, b).expect("primitives need no coercion")
            ));
        }
    }
    let jstrs: Vec<JsString> = strs.iter().map(|u| JsString::from_code_units(u)).collect();
    for (si, s) in jstrs.iter().enumerate() {
        out.push(format!("E len {si} {}", s.len()));
        out.push(format!("E wf {si} {}", s.is_well_formed()));
        for i in -1..=(s.len() as i64 + 1) {
            out.push(format!(
                "E cca {si} {i} {}",
                fmt_num(s.char_code_at(i as f64))
            ));
            out.push(format!(
                "E cpa {si} {i} {}",
                s.code_point_at(i as f64)
                    .map_or("undef".to_string(), |c| c.to_string())
            ));
        }
        for a in ARGS {
            out.push(format!(
                "E slice1 {si} {} {}",
                fmt_num(a),
                uhex(&s.slice(a, None))
            ));
            out.push(format!(
                "E sub1 {si} {} {}",
                fmt_num(a),
                uhex(&s.substring(a, None))
            ));
            for b in ARGS {
                out.push(format!(
                    "E slice2 {si} {} {} {}",
                    fmt_num(a),
                    fmt_num(b),
                    uhex(&s.slice(a, Some(b)))
                ));
                out.push(format!(
                    "E sub2 {si} {} {} {}",
                    fmt_num(a),
                    fmt_num(b),
                    uhex(&s.substring(a, Some(b)))
                ));
            }
        }
        out.push(format!("E trim {si} {}", uhex(&s.trim())));
        out.push(format!("E trimS {si} {}", uhex(&s.trim_start())));
        out.push(format!("E trimE {si} {}", uhex(&s.trim_end())));
        for (sj, t) in jstrs.iter().enumerate() {
            out.push(format!("E lt {si} {sj} {}", s < t));
            out.push(format!("E concat {si} {sj} {}", uhex(&s.concat(t))));
            for f in FROMS {
                let idx = |o: Option<usize>| o.map_or("-1".to_string(), |v| v.to_string());
                out.push(format!(
                    "E idx {si} {sj} {} {}",
                    fmt_num(f),
                    idx(s.index_of(t, f))
                ));
                out.push(format!(
                    "E lidx {si} {sj} {} {}",
                    fmt_num(f),
                    idx(s.last_index_of(t, f))
                ));
                out.push(format!(
                    "E inc {si} {sj} {} {}",
                    fmt_num(f),
                    s.includes(t, f)
                ));
                out.push(format!(
                    "E sw {si} {sj} {} {}",
                    fmt_num(f),
                    s.starts_with(t, f)
                ));
                out.push(format!(
                    "E ew {si} {sj} {} {}",
                    fmt_num(f),
                    s.ends_with(t, Some(f))
                ));
            }
        }
    }
    out
}

const JS_TEMPLATE: &str = r#"
const dv = new DataView(new ArrayBuffer(8));
const fromHex = h => { dv.setBigUint64(0, BigInt("0x" + h)); return dv.getFloat64(0); };
const toHex = x => { if (Number.isNaN(x)) return "7ff8000000000000"; dv.setFloat64(0, x); return dv.getBigUint64(0).toString(16).padStart(16, "0"); };
const str = u => { let s = ""; for (const c of u) s += String.fromCharCode(c); return s; };
const uhex = s => s.length === 0 ? "-" : Array.from({ length: s.length }, (_, i) => s.charCodeAt(i).toString(16)).join(",");
const out = [];
const NUMS = __NUMS__;
for (const h of NUMS) { const x = fromHex(h); out.push(`A ${h} ${String(x)} ${x | 0} ${x >>> 0}`); }
const PARSE = __PARSE__;
for (const u of PARSE) { const s = str(u); out.push(`B ${uhex(s)} ${toHex(Number(s))}`); }
const V = __VALS__;
const dec = v => v[0] === "u" ? undefined : v[0] === "n" ? null : v[0] === "b" ? !!v[1] : v[0] === "x" ? fromHex(v[1]) : str(v[1]);
for (let i = 0; i < V.length; i++) for (let j = 0; j < V.length; j++) {
  const a = dec(V[i]), b = dec(V[j]);
  out.push(`D ${i} ${j} ${a === b} ${Object.is(a, b)} ${[a].includes(b)} ${a == b}`);
}
const STRS = __STRS__;
const ARGS = [__ARGS__];
const FROMS = [__FROMS__];
const S = STRS.map(str);
const pr = x => String(x);
for (let si = 0; si < S.length; si++) {
  const s = S[si];
  out.push(`E len ${si} ${s.length}`);
  out.push(`E wf ${si} ${s.isWellFormed()}`);
  for (let i = -1; i <= s.length + 1; i++) {
    out.push(`E cca ${si} ${i} ${pr(s.charCodeAt(i))}`);
    const cp = s.codePointAt(i);
    out.push(`E cpa ${si} ${i} ${cp === undefined ? "undef" : cp}`);
  }
  for (const a of ARGS) {
    out.push(`E slice1 ${si} ${pr(a)} ${uhex(s.slice(a))}`);
    out.push(`E sub1 ${si} ${pr(a)} ${uhex(s.substring(a))}`);
    for (const b of ARGS) {
      out.push(`E slice2 ${si} ${pr(a)} ${pr(b)} ${uhex(s.slice(a, b))}`);
      out.push(`E sub2 ${si} ${pr(a)} ${pr(b)} ${uhex(s.substring(a, b))}`);
    }
  }
  out.push(`E trim ${si} ${uhex(s.trim())}`);
  out.push(`E trimS ${si} ${uhex(s.trimStart())}`);
  out.push(`E trimE ${si} ${uhex(s.trimEnd())}`);
  for (let sj = 0; sj < S.length; sj++) {
    const t = S[sj];
    out.push(`E lt ${si} ${sj} ${s < t}`);
    out.push(`E concat ${si} ${sj} ${uhex(s + t)}`);
    for (const f of FROMS) {
      out.push(`E idx ${si} ${sj} ${pr(f)} ${s.indexOf(t, f)}`);
      out.push(`E lidx ${si} ${sj} ${pr(f)} ${s.lastIndexOf(t, f)}`);
      out.push(`E inc ${si} ${sj} ${pr(f)} ${s.includes(t, f)}`);
      out.push(`E sw ${si} ${sj} ${pr(f)} ${s.startsWith(t, f)}`);
      out.push(`E ew ${si} ${sj} ${pr(f)} ${s.endsWith(t, f)}`);
    }
  }
}
process.stdout.write(out.join("\n") + "\n");
"#;

fn node_available() -> bool {
    Command::new("node")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[test]
fn matches_node_for_numbers_strings_and_equality() {
    if !node_available() {
        assert!(
            std::env::var("PN_REQUIRE_NODE").is_err(),
            "PN_REQUIRE_NODE is set but `node` is not available"
        );
        eprintln!("SKIPPED: node not found (set PN_REQUIRE_NODE=1 to make this a failure)");
        return;
    }

    let nums = number_cases();
    let parse = parse_cases();
    let strs = string_cases();
    let vals = value_cases();

    let script = JS_TEMPLATE
        .replace(
            "__NUMS__",
            &format!(
                "[{}]",
                nums.iter()
                    .map(|x| format!("\"{}\"", hex_num(*x)))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        )
        .replace(
            "__PARSE__",
            &format!(
                "[{}]",
                parse
                    .iter()
                    .map(|u| unit_list(u))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        )
        .replace(
            "__VALS__",
            &format!(
                "[{}]",
                vals.iter()
                    .map(|(j, _)| j.clone())
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        )
        .replace(
            "__STRS__",
            &format!(
                "[{}]",
                strs.iter()
                    .map(|u| unit_list(u))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        )
        .replace("__ARGS__", &js_num_list(&ARGS))
        .replace("__FROMS__", &js_num_list(&FROMS));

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
    let output = child.wait_with_output().expect("node output");
    assert!(
        output.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let node_text = String::from_utf8(output.stdout).expect("node stdout is utf-8");
    let node_lines: Vec<&str> = node_text.lines().collect();
    let ours = rust_lines(&nums, &parse, &strs, &vals);

    assert_eq!(ours.len(), node_lines.len(), "case count differs from Node");
    let mismatches: Vec<String> = ours
        .iter()
        .zip(&node_lines)
        .filter(|(a, b)| a.as_str() != **b)
        .take(20)
        .map(|(a, b)| format!("  ours: {a}\n  node: {b}"))
        .collect();
    println!(
        "compared {} lines against Node {}",
        ours.len(),
        node_version()
    );
    assert!(
        mismatches.is_empty(),
        "{} of the first mismatches vs Node:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

fn node_version() -> String {
    Command::new("node")
        .arg("--version")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}
