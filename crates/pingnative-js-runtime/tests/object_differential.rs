//! Differential tests of the object heap against live Node.js.
//!
//! The same operation sequences are executed by this crate (`Realm`) and by Node, and the
//! printed observations are compared line by line. Sequences are either scripted (named
//! scenarios from the M2 requirements) or deterministic pseudo-random. Node is the only source
//! of expected values.
//!
//! The Node side is a tiny harness that applies each operation to real JavaScript objects in
//! strict mode; it is test tooling and not part of PingNative.
//!
//! If `node` is missing the test passes with a notice unless `PN_REQUIRE_NODE=1` is set.
//!
//! Deliberately excluded (documented limits, see `objects.rs`/`arrays.rs`):
//! accessors (need native function bodies; covered in `realm_semantics.rs`), array elements with
//! non-default attributes, `setPrototypeOf` on arrays, and array mutators on non-extensible
//! arrays with holes.

use std::io::Write;
use std::process::{Command, Stdio};

use pingnative_js_runtime::number::number_to_string;
use pingnative_js_runtime::*;

const VARS: usize = 6;

// ---- shared tables -------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum KeySpec {
    Str(&'static str),
    Sym(usize),
}

const KEYS: [KeySpec; 16] = [
    KeySpec::Str("a"),
    KeySpec::Str("b"),
    KeySpec::Str("c"),
    KeySpec::Str("0"),
    KeySpec::Str("1"),
    KeySpec::Str("2"),
    KeySpec::Str("10"),
    KeySpec::Str("x"),
    KeySpec::Str("length"),
    KeySpec::Str("01"),
    KeySpec::Str("-1"),
    KeySpec::Str("1.5"),
    KeySpec::Str("4294967294"),
    KeySpec::Str("4294967295"),
    KeySpec::Sym(0),
    KeySpec::Sym(1),
];

fn key_index(text: &str) -> usize {
    KEYS.iter()
        .position(|k| matches!(k, KeySpec::Str(s) if *s == text))
        .unwrap_or_else(|| panic!("key {text:?} is not in the table"))
}

const STRS: [&str; 6] = ["", "a", "hello", "ünï", "x y", "3"];
const NUMS: [f64; 20] = [
    0.0,
    -0.0,
    1.0,
    2.0,
    3.0,
    10.0,
    -1.0,
    1.5,
    f64::NAN,
    f64::INFINITY,
    4294967295.0,
    4294967296.0,
    0.1,
    1e21,
    5.0,
    4.0,
    6.0,
    7.0,
    8.0,
    9.0,
];
const LENS: [f64; 14] = [
    0.0,
    1.0,
    2.0,
    3.0,
    5.0,
    10.0,
    100.0,
    1000.0,
    -1.0,
    1.5,
    4294967295.0,
    4294967296.0,
    f64::NAN,
    -0.0,
];

/// `push`/`pop`/`shift`/`unshift` are skipped (on both sides) beyond this length.
const MAX_MUTATOR_LENGTH: u32 = 100_000;

fn hex_num(x: f64) -> String {
    if x.is_nan() {
        "7ff8000000000000".to_string()
    } else {
        format!("{:016x}", x.to_bits())
    }
}

fn uhex_str(s: &str) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.is_empty() {
        "-".to_string()
    } else {
        units
            .iter()
            .map(|u| format!("{u:x}"))
            .collect::<Vec<_>>()
            .join(",")
    }
}

// ---- operations ----------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Val {
    Num(usize),
    Str(usize),
    Bool(bool),
    Undef,
    Null,
    Ref(usize),
}

#[derive(Clone, Debug)]
enum Op {
    New(usize),
    NewArr(usize),
    NewFn(usize),
    Alias(usize, usize),
    Set(usize, usize, Val),
    Get(usize, usize),
    Del(usize, usize),
    Has(usize, usize),
    HasOwn(usize, usize),
    Define(usize, usize, Val, u8),
    GetDesc(usize, usize),
    Keys(usize),
    OwnKeys(usize),
    Eq(usize, usize),
    SetProto(usize, Option<usize>),
    PreventExt(usize),
    Push(usize, Val),
    Pop(usize),
    Shift(usize),
    Unshift(usize, Val),
    SetLen(usize, usize),
    Dump(usize),
}

fn val_json(v: &Val) -> String {
    match v {
        Val::Num(i) => format!("[\"n\",\"{}\"]", hex_num(NUMS[*i])),
        Val::Str(i) => format!("[\"s\",{i}]"),
        Val::Bool(b) => format!("[\"b\",{}]", u8::from(*b)),
        Val::Undef => "[\"u\"]".to_string(),
        Val::Null => "[\"z\"]".to_string(),
        Val::Ref(i) => format!("[\"r\",{i}]"),
    }
}

fn op_json(op: &Op) -> String {
    match op {
        Op::New(v) => format!("[\"new\",{v}]"),
        Op::NewArr(v) => format!("[\"newarr\",{v}]"),
        Op::NewFn(v) => format!("[\"newfn\",{v}]"),
        Op::Alias(d, s) => format!("[\"alias\",{d},{s}]"),
        Op::Set(v, k, x) => format!("[\"set\",{v},{k},{}]", val_json(x)),
        Op::Get(v, k) => format!("[\"get\",{v},{k}]"),
        Op::Del(v, k) => format!("[\"del\",{v},{k}]"),
        Op::Has(v, k) => format!("[\"has\",{v},{k}]"),
        Op::HasOwn(v, k) => format!("[\"hasown\",{v},{k}]"),
        Op::Define(v, k, x, f) => format!("[\"define\",{v},{k},{},{f}]", val_json(x)),
        Op::GetDesc(v, k) => format!("[\"getdesc\",{v},{k}]"),
        Op::Keys(v) => format!("[\"keys\",{v}]"),
        Op::OwnKeys(v) => format!("[\"ownkeys\",{v}]"),
        Op::Eq(a, b) => format!("[\"eq\",{a},{b}]"),
        Op::SetProto(v, p) => match p {
            Some(p) => format!("[\"setproto\",{v},{p}]"),
            None => format!("[\"setproto\",{v},-1]"),
        },
        Op::PreventExt(v) => format!("[\"preventext\",{v}]"),
        Op::Push(v, x) => format!("[\"push\",{v},{}]", val_json(x)),
        Op::Pop(v) => format!("[\"pop\",{v}]"),
        Op::Shift(v) => format!("[\"shift\",{v}]"),
        Op::Unshift(v, x) => format!("[\"unshift\",{v},{}]", val_json(x)),
        Op::SetLen(v, n) => format!("[\"setlen\",{v},\"{}\"]", hex_num(LENS[*n])),
        Op::Dump(v) => format!("[\"dump\",{v}]"),
    }
}

// ---- the Rust executor ---------------------------------------------------------------------

struct Run {
    realm: Realm,
    vars: [Option<ObjectId>; VARS],
    heap: Vec<ObjectId>,
    syms: [SymbolId; 2],
    keys: Vec<PropKey>,
    keys_flags: Vec<(bool, bool)>,
}

fn dispatch(_: &mut Realm, _: &CallContext<'_>) -> JsResult<JsValue> {
    Ok(JsValue::Undefined)
}

impl Run {
    fn new() -> Run {
        let mut realm = Realm::new();
        realm.set_dispatcher(dispatch);
        let syms = [
            realm.new_symbol(Some(JsString::new("s0"))),
            realm.new_symbol(Some(JsString::new("s1"))),
        ];
        let keys: Vec<PropKey> = KEYS
            .iter()
            .map(|k| match k {
                KeySpec::Str(s) => PropKey::named(s),
                KeySpec::Sym(i) => PropKey::Symbol(syms[*i]),
            })
            .collect();
        let keys_flags = keys
            .iter()
            .map(|k| (matches!(k, PropKey::Index(_)), k.is_length()))
            .collect();
        Run {
            realm,
            vars: [None; VARS],
            heap: Vec::new(),
            syms,
            keys,
            keys_flags,
        }
    }

    fn val(&self, v: &Val) -> JsValue {
        match v {
            Val::Num(i) => JsValue::Number(NUMS[*i]),
            Val::Str(i) => JsValue::string(STRS[*i]),
            Val::Bool(b) => JsValue::Bool(*b),
            Val::Undef => JsValue::Undefined,
            Val::Null => JsValue::Null,
            Val::Ref(i) => self.vars[*i].map_or(JsValue::Undefined, JsValue::Object),
        }
    }

    fn pv(&self, v: &JsValue) -> String {
        match v {
            JsValue::Number(x) => {
                if *x == 0.0 && x.is_sign_negative() {
                    "-0".to_string()
                } else {
                    number_to_string(*x)
                }
            }
            JsValue::String(s) => format!(
                "s:{}",
                if s.is_empty() {
                    "-".to_string()
                } else {
                    s.code_units()
                        .map(|u| format!("{u:x}"))
                        .collect::<Vec<_>>()
                        .join(",")
                }
            ),
            JsValue::Bool(b) => b.to_string(),
            JsValue::Undefined => "undef".to_string(),
            JsValue::Null => "null".to_string(),
            JsValue::Object(id) => self
                .heap
                .iter()
                .position(|h| h == id)
                .map_or("foreign".to_string(), |i| format!("#{i}")),
            JsValue::BigInt(n) => format!("{n}n"),
            JsValue::Symbol(_) => "symbol".to_string(),
        }
    }

    fn pk(&self, k: &PropKey) -> String {
        match k {
            PropKey::Symbol(s) => format!("@{}", self.syms.iter().position(|x| x == s).unwrap()),
            other => format!("s:{}", uhex_str(&other.display())),
        }
    }

    fn error_name(&mut self, e: &Abrupt) -> String {
        match e {
            Abrupt::Throw(JsValue::Object(id)) => {
                match self.realm.get(*id, &PropKey::named("name")) {
                    Ok(JsValue::String(s)) => s.to_string_lossy(),
                    _ => "?".to_string(),
                }
            }
            other => format!("ENGINE:{other}"),
        }
    }

    fn obj(&self, v: usize) -> Option<ObjectId> {
        self.vars[v]
    }

    fn is_array(&self, id: ObjectId) -> bool {
        self.realm.is_array(id).unwrap_or(false)
    }

    fn array_len(&self, id: ObjectId) -> u32 {
        self.realm.array_length(id).unwrap_or(0)
    }

    fn execute(&mut self, op: &Op) -> String {
        match self.try_execute(op) {
            Ok(line) => line,
            Err(e) => self.error_name(&e),
        }
    }

    fn try_execute(&mut self, op: &Op) -> JsResult<String> {
        let skip = || Ok("skip".to_string());
        match op {
            Op::New(v) => {
                let id = self.realm.new_object()?;
                self.heap.push(id);
                self.vars[*v] = Some(id);
                Ok(format!("new {v} #{}", self.heap.len() - 1))
            }
            Op::NewArr(v) => {
                let id = self.realm.new_array()?;
                self.heap.push(id);
                self.vars[*v] = Some(id);
                Ok(format!("newarr {v} #{}", self.heap.len() - 1))
            }
            Op::NewFn(v) => {
                let id = self.realm.new_function(FunctionSpec {
                    code: CodeId(0),
                    env: None,
                    name: JsString::empty(),
                    length: 0,
                    kind: FunctionKind::Arrow,
                })?;
                self.heap.push(id);
                self.vars[*v] = Some(id);
                Ok(format!("newfn {v} #{}", self.heap.len() - 1))
            }
            Op::Alias(d, s) => {
                self.vars[*d] = self.vars[*s];
                Ok("alias".to_string())
            }
            Op::Set(v, k, x) => {
                let Some(o) = self.obj(*v) else { return skip() };
                if self.is_array(o) && self.keys_flags[*k].1 && matches!(x, Val::Ref(_)) {
                    return skip();
                }
                let value = self.val(x);
                self.realm.put(o, self.keys[*k].clone(), value)?;
                Ok("set ok".to_string())
            }
            Op::Get(v, k) => {
                let Some(o) = self.obj(*v) else { return skip() };
                let got = self.realm.get(o, &self.keys[*k].clone())?;
                Ok(format!("get {}", self.pv(&got)))
            }
            Op::Del(v, k) => {
                let Some(o) = self.obj(*v) else { return skip() };
                let r = self.realm.delete_strict(o, &self.keys[*k].clone())?;
                Ok(format!("del {r}"))
            }
            Op::Has(v, k) => {
                let Some(o) = self.obj(*v) else { return skip() };
                Ok(format!(
                    "has {}",
                    self.realm.has_property(o, &self.keys[*k])?
                ))
            }
            Op::HasOwn(v, k) => {
                let Some(o) = self.obj(*v) else { return skip() };
                Ok(format!(
                    "hasown {}",
                    self.realm.has_own_property(o, &self.keys[*k])?
                ))
            }
            Op::Define(v, k, x, flags) => {
                let Some(o) = self.obj(*v) else { return skip() };
                let (is_index, is_length) = self.keys_flags[*k];
                if self.is_array(o) && (is_index || is_length) {
                    return skip();
                }
                let desc = PropertyDescriptor {
                    value: Some(self.val(x)),
                    writable: Some(flags & 1 != 0),
                    enumerable: Some(flags & 2 != 0),
                    configurable: Some(flags & 4 != 0),
                    ..Default::default()
                };
                self.realm
                    .define_property_strict(o, self.keys[*k].clone(), desc)?;
                Ok("define ok".to_string())
            }
            Op::GetDesc(v, k) => {
                let Some(o) = self.obj(*v) else { return skip() };
                Ok(match self.realm.get_own_descriptor(o, &self.keys[*k])? {
                    None => "desc none".to_string(),
                    Some(d) => format!(
                        "desc v={} w={} e={} c={}",
                        self.pv(d.value.as_ref().expect("data property")),
                        u8::from(d.writable.unwrap()),
                        u8::from(d.enumerable.unwrap()),
                        u8::from(d.configurable.unwrap())
                    ),
                })
            }
            Op::Keys(v) => {
                let Some(o) = self.obj(*v) else { return skip() };
                let keys = self.realm.enumerable_own_keys(o)?;
                Ok(format!(
                    "keys {}",
                    keys.iter()
                        .map(|k| self.pk(k))
                        .collect::<Vec<_>>()
                        .join(",")
                ))
            }
            Op::OwnKeys(v) => {
                let Some(o) = self.obj(*v) else { return skip() };
                let keys = self.realm.own_keys(o)?;
                Ok(format!(
                    "ownkeys {}",
                    keys.iter()
                        .map(|k| self.pk(k))
                        .collect::<Vec<_>>()
                        .join(",")
                ))
            }
            Op::Eq(a, b) => {
                let (x, y) = (self.val(&Val::Ref(*a)), self.val(&Val::Ref(*b)));
                Ok(format!("eq {}", strict_equals(&x, &y)))
            }
            Op::SetProto(v, p) => {
                let Some(o) = self.obj(*v) else { return skip() };
                if self.is_array(o) {
                    return skip();
                }
                let proto = match p {
                    Some(w) => match self.obj(*w) {
                        Some(id) => Some(id),
                        None => return skip(),
                    },
                    None => None,
                };
                if self.realm.set_prototype_of(o, proto)? {
                    Ok("setproto ok".to_string())
                } else {
                    Err(self.realm.throw_type_error("cannot set prototype"))
                }
            }
            Op::PreventExt(v) => {
                let Some(o) = self.obj(*v) else { return skip() };
                self.realm.prevent_extensions(o)?;
                Ok("preventext".to_string())
            }
            Op::Push(v, x) => {
                let Some(o) = self.obj(*v) else { return skip() };
                if !self.is_array(o) || self.array_len(o) > MAX_MUTATOR_LENGTH {
                    return skip();
                }
                let value = self.val(x);
                Ok(format!(
                    "push {}",
                    number_to_string(self.realm.array_push(o, &[value])?)
                ))
            }
            Op::Pop(v) => {
                let Some(o) = self.obj(*v) else { return skip() };
                if !self.is_array(o) || self.array_len(o) > MAX_MUTATOR_LENGTH {
                    return skip();
                }
                let got = self.realm.array_pop(o)?;
                Ok(format!("pop {}", self.pv(&got)))
            }
            Op::Shift(v) => {
                let Some(o) = self.obj(*v) else { return skip() };
                if !self.is_array(o) || self.array_len(o) > MAX_MUTATOR_LENGTH {
                    return skip();
                }
                let got = self.realm.array_shift(o)?;
                Ok(format!("shift {}", self.pv(&got)))
            }
            Op::Unshift(v, x) => {
                let Some(o) = self.obj(*v) else { return skip() };
                if !self.is_array(o)
                    || self.array_len(o) > MAX_MUTATOR_LENGTH
                    || !self.realm.is_extensible(o)?
                {
                    return skip();
                }
                let value = self.val(x);
                Ok(format!(
                    "unshift {}",
                    number_to_string(self.realm.array_unshift(o, &[value])?)
                ))
            }
            Op::SetLen(v, n) => {
                let Some(o) = self.obj(*v) else { return skip() };
                if !self.is_array(o) {
                    return skip();
                }
                self.realm
                    .put(o, PropKey::named("length"), JsValue::Number(LENS[*n]))?;
                Ok("setlen ok".to_string())
            }
            Op::Dump(v) => {
                let Some(o) = self.obj(*v) else { return skip() };
                let kind = if self.is_array(o) {
                    "array"
                } else if self.realm.is_callable(&JsValue::Object(o))? {
                    "function"
                } else {
                    "object"
                };
                let proto = match self.realm.get_prototype_of(o)? {
                    None => "null".to_string(),
                    Some(p) => self
                        .heap
                        .iter()
                        .position(|h| *h == p)
                        .map_or("builtin".to_string(), |i| format!("#{i}")),
                };
                let ext = u8::from(self.realm.is_extensible(o)?);
                let keys = self.realm.enumerable_own_keys(o)?;
                let mut vals = Vec::new();
                for k in &keys {
                    let got = self.realm.get(o, k)?;
                    vals.push(self.pv(&got));
                }
                let own = self.realm.own_keys(o)?.len();
                let len = if self.is_array(o) {
                    self.array_len(o).to_string()
                } else {
                    "-".to_string()
                };
                Ok(format!(
                    "dump {kind} ext={ext} proto={proto} len={len} own={own} keys={} vals={}",
                    keys.iter()
                        .map(|k| self.pk(k))
                        .collect::<Vec<_>>()
                        .join(","),
                    vals.join(",")
                ))
            }
        }
    }
}

// ---- sequences -----------------------------------------------------------------------------

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn random_val(rng: &mut Rng) -> Val {
    match rng.below(20) {
        0..=5 => Val::Num(rng.below(NUMS.len())),
        6..=8 => Val::Str(rng.below(STRS.len())),
        9 | 10 => Val::Bool(rng.below(2) == 0),
        11 | 12 => Val::Undef,
        13 => Val::Null,
        _ => Val::Ref(rng.below(VARS)),
    }
}

fn random_sequence(seed: u64, length: usize) -> Vec<Op> {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut ops = vec![
        Op::New(0),
        Op::New(1),
        Op::NewArr(2),
        Op::NewArr(3),
        Op::NewFn(4),
        Op::New(5),
    ];
    while ops.len() < length {
        let v = rng.below(VARS);
        let k = rng.below(KEYS.len());
        let op = match rng.below(100) {
            0..=2 => Op::New(v),
            3..=5 => Op::NewArr(v),
            6..=7 => Op::NewFn(v),
            8..=12 => Op::Alias(v, rng.below(VARS)),
            13..=30 => Op::Set(v, k, random_val(&mut rng)),
            31..=38 => Op::Get(v, k),
            39..=43 => Op::Del(v, k),
            44..=46 => Op::Has(v, k),
            47..=49 => Op::HasOwn(v, k),
            50..=54 => Op::Define(v, k, random_val(&mut rng), rng.below(8) as u8),
            55..=57 => Op::GetDesc(v, k),
            58..=60 => Op::Keys(v),
            61..=63 => Op::OwnKeys(v),
            64..=66 => Op::Eq(v, rng.below(VARS)),
            67..=69 => Op::SetProto(
                v,
                if rng.below(4) == 0 {
                    None
                } else {
                    Some(rng.below(VARS))
                },
            ),
            70 => Op::PreventExt(v),
            71..=75 => Op::Push(v, random_val(&mut rng)),
            76..=78 => Op::Pop(v),
            79..=81 => Op::Shift(v),
            82..=84 => Op::Unshift(v, random_val(&mut rng)),
            85..=89 => Op::SetLen(v, rng.below(LENS.len())),
            _ => Op::Dump(v),
        };
        ops.push(op);
    }
    ops.push(Op::Dump(0));
    ops.push(Op::Dump(1));
    ops.push(Op::Dump(2));
    ops.push(Op::Dump(3));
    ops.push(Op::Dump(4));
    ops.push(Op::Dump(5));
    ops
}

/// Named scenarios from the M2 requirements.
fn scripted_sequences() -> Vec<(&'static str, Vec<Op>)> {
    let k = key_index;
    let n = |x: f64| {
        Val::Num(
            NUMS.iter()
                .position(|y| y.to_bits() == x.to_bits())
                .expect("number in table"),
        )
    };
    vec![
        (
            "alias mutation and identity",
            vec![
                Op::New(0),
                Op::Set(0, k("a"), n(1.0)),
                Op::Alias(1, 0),
                Op::Set(1, k("a"), n(10.0)),
                Op::Get(0, k("a")),
                Op::Eq(0, 1),
                Op::New(2),
                Op::Set(2, k("a"), n(10.0)),
                Op::Eq(0, 2),
                Op::Dump(0),
                Op::Dump(2),
            ],
        ),
        (
            "circular references",
            vec![
                Op::New(0),
                Op::New(1),
                Op::Set(0, k("a"), Val::Ref(0)),
                Op::Set(0, k("b"), Val::Ref(1)),
                Op::Set(1, k("a"), Val::Ref(0)),
                Op::Get(0, k("a")),
                Op::Eq(0, 0),
                Op::Dump(0),
                Op::Dump(1),
            ],
        ),
        (
            "key ordering, deletion and reinsertion",
            vec![
                Op::New(0),
                Op::Set(0, k("b"), n(1.0)),
                Op::Set(0, k("a"), n(2.0)),
                Op::Set(0, k("10"), n(3.0)),
                Op::Set(0, k("2"), n(4.0)),
                Op::Set(0, k("01"), n(5.0)),
                Op::Set(0, KEYS.len() - 2, n(6.0)),
                Op::Keys(0),
                Op::OwnKeys(0),
                Op::Del(0, k("b")),
                Op::Set(0, k("b"), n(7.0)),
                Op::Keys(0),
                Op::Set(0, k("a"), n(8.0)),
                Op::Keys(0),
                Op::Del(0, k("2")),
                Op::Set(0, k("1"), n(9.0)),
                Op::OwnKeys(0),
                Op::Dump(0),
            ],
        ),
        (
            "holes versus undefined",
            vec![
                Op::NewArr(0),
                Op::Set(0, k("0"), Val::Undef),
                Op::Set(0, k("2"), n(1.0)),
                Op::HasOwn(0, k("0")),
                Op::HasOwn(0, k("1")),
                Op::Get(0, k("0")),
                Op::Get(0, k("1")),
                Op::Keys(0),
                Op::Dump(0),
                Op::Del(0, k("0")),
                Op::Dump(0),
                Op::SetLen(0, 2),
                Op::Dump(0),
                Op::SetLen(0, 3),
                Op::Dump(0),
            ],
        ),
        (
            "sparse arrays",
            vec![
                Op::NewArr(0),
                Op::Set(0, k("1"), n(1.0)),
                Op::Set(0, k("4294967294"), n(2.0)),
                Op::Dump(0),
                Op::Keys(0),
                Op::SetLen(0, 5),
                Op::Dump(0),
                Op::Push(0, n(3.0)),
                Op::Dump(0),
                Op::Shift(0),
                Op::Dump(0),
                Op::Unshift(0, n(4.0)),
                Op::Dump(0),
                Op::Pop(0),
                Op::Dump(0),
            ],
        ),
        (
            "array aliases and nested references",
            vec![
                Op::NewArr(0),
                Op::NewArr(1),
                Op::Alias(2, 0),
                Op::Push(0, n(1.0)),
                Op::Push(2, n(2.0)),
                Op::Push(1, Val::Ref(0)),
                Op::Dump(0),
                Op::Dump(1),
                Op::Eq(0, 2),
                Op::Eq(0, 1),
                Op::Set(1, k("0"), Val::Ref(1)),
                Op::Dump(1),
                Op::Pop(2),
                Op::Dump(0),
            ],
        ),
        (
            "function identity and properties",
            vec![
                Op::NewFn(0),
                Op::NewFn(1),
                Op::Alias(2, 0),
                Op::Eq(0, 2),
                Op::Eq(0, 1),
                Op::Set(0, k("a"), n(1.0)),
                Op::Get(2, k("a")),
                Op::Get(1, k("a")),
                Op::Dump(0),
                Op::OwnKeys(0),
                Op::Set(0, k("length"), n(5.0)),
                Op::GetDesc(0, k("length")),
                Op::GetDesc(0, k("x")),
                Op::Del(0, k("length")),
                Op::Get(0, k("length")),
                Op::OwnKeys(0),
                Op::Define(0, k("x"), n(2.0), 7),
                Op::Dump(0),
            ],
        ),
        (
            "descriptors and extensibility",
            vec![
                Op::New(0),
                Op::Define(0, k("a"), n(1.0), 0),
                Op::Set(0, k("a"), n(2.0)),
                Op::Del(0, k("a")),
                Op::Define(0, k("a"), n(1.0), 7),
                Op::Define(0, k("a"), n(3.0), 0),
                Op::GetDesc(0, k("a")),
                Op::Define(0, k("b"), n(1.0), 3),
                Op::Del(0, k("b")),
                Op::Define(0, k("b"), n(2.0), 3),
                Op::Keys(0),
                Op::PreventExt(0),
                Op::Set(0, k("c"), n(1.0)),
                Op::Set(0, k("b"), n(5.0)),
                Op::Define(0, k("c"), n(1.0), 7),
                Op::Dump(0),
            ],
        ),
        (
            "prototype chains",
            vec![
                Op::New(0),
                Op::New(1),
                Op::Set(0, k("a"), n(1.0)),
                Op::SetProto(1, Some(0)),
                Op::Get(1, k("a")),
                Op::Has(1, k("a")),
                Op::HasOwn(1, k("a")),
                Op::Set(1, k("a"), n(2.0)),
                Op::Get(0, k("a")),
                Op::SetProto(0, Some(1)),
                Op::SetProto(0, Some(0)),
                Op::Define(0, k("b"), n(1.0), 6),
                Op::SetProto(1, Some(0)),
                Op::Set(1, k("b"), n(3.0)),
                Op::HasOwn(1, k("b")),
                Op::Dump(1),
                Op::Dump(0),
            ],
        ),
    ]
}

const JS_TEMPLATE: &str = r##"
"use strict";
const dv = new DataView(new ArrayBuffer(8));
const fromHex = h => { dv.setBigUint64(0, BigInt("0x" + h)); return dv.getFloat64(0); };
const str = u => { let s = ""; for (const c of u) s += String.fromCharCode(c); return s; };
const uhex = s => s.length === 0 ? "-" : Array.from({ length: s.length }, (_, i) => s.charCodeAt(i).toString(16)).join(",");
const KEYS = __KEYS__;
const STRS = __STRS__;
const MAXLEN = __MAXLEN__;
const SEQS = __SEQS__;
const out = [];
for (let si = 0; si < SEQS.length; si++) {
  const SYMS = [Symbol("s0"), Symbol("s1")];
  const key = i => KEYS[i][0] === "s" ? KEYS[i][1] : SYMS[KEYS[i][1]];
  const isIndex = i => KEYS[i][2] === 1, isLength = i => KEYS[i][3] === 1;
  const vars = new Array(__VARS__).fill(undefined);
  const heap = [];
  const reg = o => { heap.push(o); return o; };
  const val = v => { switch (v[0]) { case "n": return fromHex(v[1]); case "s": return str(STRS[v[1]]); case "b": return v[1] === 1; case "u": return undefined; case "z": return null; default: return vars[v[1]]; } };
  const pv = x => {
    if (typeof x === "number") return Object.is(x, -0) ? "-0" : String(x);
    if (typeof x === "string") return "s:" + uhex(x);
    if (typeof x === "boolean") return String(x);
    if (x === undefined) return "undef";
    if (x === null) return "null";
    const i = heap.indexOf(x); return i >= 0 ? "#" + i : "foreign";
  };
  const pk = k => typeof k === "symbol" ? "@" + SYMS.indexOf(k) : "s:" + uhex(k);
  const isArr = o => Array.isArray(o);
  const isObj = o => o !== null && (typeof o === "object" || typeof o === "function");
  const line = (op) => {
    const name = op[0];
    switch (name) {
      case "new": { vars[op[1]] = reg({}); return `new ${op[1]} #${heap.length - 1}`; }
      case "newarr": { vars[op[1]] = reg([]); return `newarr ${op[1]} #${heap.length - 1}`; }
      case "newfn": { vars[op[1]] = reg(() => {}); return `newfn ${op[1]} #${heap.length - 1}`; }
      case "alias": { vars[op[1]] = vars[op[2]]; return "alias"; }
      case "eq": return `eq ${vars[op[1]] === vars[op[2]]}`;
    }
    const o = vars[op[1]];
    if (!isObj(o)) return "skip";
    switch (name) {
      case "set": { if (isArr(o) && isLength(op[2]) && op[3][0] === "r") return "skip"; o[key(op[2])] = val(op[3]); return "set ok"; }
      case "get": return `get ${pv(o[key(op[2])])}`;
      case "del": return `del ${delete o[key(op[2])]}`;
      case "has": return `has ${key(op[2]) in o}`;
      case "hasown": return `hasown ${Object.hasOwn(o, key(op[2]))}`;
      case "define": {
        if (isArr(o) && (isIndex(op[2]) || isLength(op[2]))) return "skip";
        const f = op[4];
        Object.defineProperty(o, key(op[2]), { value: val(op[3]), writable: (f & 1) !== 0, enumerable: (f & 2) !== 0, configurable: (f & 4) !== 0 });
        return "define ok";
      }
      case "getdesc": {
        const d = Object.getOwnPropertyDescriptor(o, key(op[2]));
        return d === undefined ? "desc none" : `desc v=${pv(d.value)} w=${d.writable ? 1 : 0} e=${d.enumerable ? 1 : 0} c=${d.configurable ? 1 : 0}`;
      }
      case "keys": return `keys ${Object.keys(o).map(pk).join(",")}`;
      case "ownkeys": return `ownkeys ${Reflect.ownKeys(o).map(pk).join(",")}`;
      case "setproto": {
        if (isArr(o)) return "skip";
        let p = null;
        if (op[2] >= 0) { p = vars[op[2]]; if (!isObj(p)) return "skip"; }
        Object.setPrototypeOf(o, p); return "setproto ok";
      }
      case "preventext": { Object.preventExtensions(o); return "preventext"; }
      case "push": { if (!isArr(o) || o.length > MAXLEN) return "skip"; return `push ${o.push(val(op[2]))}`; }
      case "pop": { if (!isArr(o) || o.length > MAXLEN) return "skip"; return `pop ${pv(o.pop())}`; }
      case "shift": { if (!isArr(o) || o.length > MAXLEN) return "skip"; return `shift ${pv(o.shift())}`; }
      case "unshift": { if (!isArr(o) || o.length > MAXLEN || !Object.isExtensible(o)) return "skip"; return `unshift ${o.unshift(val(op[2]))}`; }
      case "setlen": { if (!isArr(o)) return "skip"; o.length = fromHex(op[2]); return "setlen ok"; }
      case "dump": {
        const kind = isArr(o) ? "array" : typeof o === "function" ? "function" : "object";
        const p = Object.getPrototypeOf(o);
        const proto = p === null ? "null" : (heap.indexOf(p) >= 0 ? "#" + heap.indexOf(p) : "builtin");
        const ext = Object.isExtensible(o) ? 1 : 0;
        const keys = Object.keys(o);
        const len = isArr(o) ? o.length : "-";
        return `dump ${kind} ext=${ext} proto=${proto} len=${len} own=${Reflect.ownKeys(o).length} keys=${keys.map(pk).join(",")} vals=${keys.map(k => pv(o[k])).join(",")}`;
      }
    }
    return "unknown-op";
  };
  SEQS[si].forEach((op, i) => {
    let text;
    try { text = line(op); } catch (e) { text = e.constructor.name; }
    out.push(`S${si} ${i} ${text}`);
  });
}
process.stdout.write(out.join("\n") + "\n");
"##;

fn node_available() -> bool {
    Command::new("node")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn run_against_node(sequences: &[(String, Vec<Op>)]) -> (Vec<String>, Vec<String>) {
    let keys_js = format!(
        "[{}]",
        KEYS.iter()
            .enumerate()
            .map(|(i, k)| {
                let (is_index, is_length) = match k {
                    KeySpec::Str(s) => {
                        let pk = PropKey::named(s);
                        (matches!(pk, PropKey::Index(_)), pk.is_length())
                    }
                    KeySpec::Sym(_) => (false, false),
                };
                let _ = i;
                match k {
                    KeySpec::Str(s) => format!(
                        "[\"s\",\"{s}\",{},{}]",
                        u8::from(is_index),
                        u8::from(is_length)
                    ),
                    KeySpec::Sym(n) => format!("[\"y\",{n},0,0]"),
                }
            })
            .collect::<Vec<_>>()
            .join(",")
    );
    let strs_js = format!(
        "[{}]",
        STRS.iter()
            .map(|s| format!(
                "[{}]",
                s.encode_utf16()
                    .map(|u| u.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ))
            .collect::<Vec<_>>()
            .join(",")
    );
    let seqs_js = format!(
        "[{}]",
        sequences
            .iter()
            .map(|(_, ops)| format!(
                "[{}]",
                ops.iter().map(op_json).collect::<Vec<_>>().join(",")
            ))
            .collect::<Vec<_>>()
            .join(",")
    );
    let script = JS_TEMPLATE
        .replace("__KEYS__", &keys_js)
        .replace("__STRS__", &strs_js)
        .replace("__MAXLEN__", &MAX_MUTATOR_LENGTH.to_string())
        .replace("__VARS__", &VARS.to_string())
        .replace("__SEQS__", &seqs_js);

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
    let node_lines: Vec<String> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();

    let mut ours = Vec::new();
    for (si, (_, ops)) in sequences.iter().enumerate() {
        let mut run = Run::new();
        for (i, op) in ops.iter().enumerate() {
            let text = run.execute(op);
            ours.push(format!("S{si} {i} {text}"));
        }
    }
    (ours, node_lines)
}

fn compare(label: &str, sequences: &[(String, Vec<Op>)]) -> usize {
    let (ours, node) = run_against_node(sequences);
    assert_eq!(
        ours.len(),
        node.len(),
        "{label}: observation count differs from Node"
    );
    let mismatches: Vec<String> = ours
        .iter()
        .zip(&node)
        .filter(|(a, b)| a != b)
        .take(15)
        .map(|(a, b)| {
            let seq: usize = a.split(' ').next().unwrap()[1..].parse().unwrap();
            let idx: usize = a.split(' ').nth(1).unwrap().parse().unwrap();
            format!(
                "  sequence {:?}\n  op: {:?}\n  ours: {a}\n  node: {b}",
                sequences[seq].0, sequences[seq].1[idx]
            )
        })
        .collect();
    assert!(
        mismatches.is_empty(),
        "{label}: first mismatches against Node:\n{}",
        mismatches.join("\n\n")
    );
    ours.len()
}

fn skip_without_node() -> bool {
    if node_available() {
        return false;
    }
    assert!(
        std::env::var("PN_REQUIRE_NODE").is_err(),
        "PN_REQUIRE_NODE is set but `node` is not available"
    );
    eprintln!("SKIPPED: node not found (set PN_REQUIRE_NODE=1 to make this a failure)");
    true
}

#[test]
fn scripted_scenarios_match_node() {
    if skip_without_node() {
        return;
    }
    let sequences: Vec<(String, Vec<Op>)> = scripted_sequences()
        .into_iter()
        .map(|(name, ops)| (name.to_string(), ops))
        .collect();
    let n = compare("scripted", &sequences);
    println!(
        "scripted scenarios: {} sequences, {n} observations identical to Node",
        sequences.len()
    );
}

#[test]
fn deterministic_random_sequences_match_node() {
    if skip_without_node() {
        return;
    }
    // `PN_DIFF_SEEDS=5000` runs a much larger search; the default keeps CI fast.
    let seeds: u64 = std::env::var("PN_DIFF_SEEDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(120);
    let sequences: Vec<(String, Vec<Op>)> = (1..=seeds)
        .map(|seed| (format!("random seed {seed}"), random_sequence(seed, 220)))
        .collect();
    let n = compare("random", &sequences);
    println!(
        "random sequences: {} sequences, {n} observations identical to Node",
        sequences.len()
    );
}
