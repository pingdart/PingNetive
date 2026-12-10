// Phase 13.9B baseline cases for production AOT binaries.
//
// kind "probe": `body` is a JS function body returning a string. The expected value is computed
//   live by Node (`new Function(body)()`); the same body is compiled by PingNative into a
//   standalone binary and its rendered text is compared.
// kind "page": a full TSX page with `actions`; `expected` is the value React/JS specifies.
//   Marked expectedSource "spec" because Node cannot run React interactions without a DOM.
//
// `milestone` is the approved roadmap milestone (M1 values/strings/numbers/equality, M2 heap and
// references, M3 GC, M4 collections, M5 generated-AOT integration, M6 React) at which the
// *runtime crate* provides the semantics. A production binary can only pass after M5 integration
// (M6 for React ref behaviour); `productionMilestone()` below encodes that. Whether a case is
// currently expected to fail is recorded in xfail.json so progress and regressions are explicit.

export const productionMilestone = (c) => (c.area === "react-ref" ? "M6" : "M5");

export const cases = [
  // ---- object identity and aliasing
  { id: "I1_alias_mutation", area: "identity", milestone: "M2", kind: "probe",
    body: `const a = { id: 1 }; const alias = a; alias.id = 5; return String(a.id);` },
  { id: "I2_strict_equality_objects", area: "identity", milestone: "M2", kind: "probe",
    body: `const a = { id: 1 }; const b = { id: 1 }; const alias = a; alias.id = 5; return (a === alias) + "/" + (a === b);` },
  { id: "I2b_object_is_alias", area: "identity", milestone: "M2", kind: "probe",
    body: `const a = { id: 1 }; const alias = a; return String(Object.is(a, alias));` },
  { id: "I5_array_alias_push", area: "identity", milestone: "M2", kind: "probe",
    body: `const arr = [1]; const arr2 = arr; arr2.push(2); return String(arr.length);` },
  { id: "I5b_nested_alias_push", area: "identity", milestone: "M2", kind: "probe",
    body: `const s = { list: [1] }; const o = s; o.list.push(2); return String(s.list.length);` },
  { id: "I6_circular_reference", area: "identity", milestone: "M2", kind: "probe",
    body: `const a = { name: "n" }; a.self = a; return String(a.self.self.name) + "/" + String(a.self === a);` },

  // ---- equality and primitives
  { id: "I3a_nan_strict_equality", area: "equality", milestone: "M1", kind: "probe",
    body: `return String(NaN === NaN);` },
  { id: "I3b_int_float_equal", area: "equality", milestone: "M1", kind: "probe",
    body: `return String(1 === 1.0);` },
  { id: "I4_undefined_vs_null", area: "equality", milestone: "M1", kind: "probe",
    body: `const u = undefined; return (u === null) + "/" + (typeof u) + "/" + (typeof null);` },

  // ---- property ordering
  { id: "I8_key_order", area: "order", milestone: "M2", kind: "probe",
    body: `const o = { b: 1, a: 2, 10: "x", 2: "y" }; return Object.keys(o).join(",");` },

  // ---- functions and closures
  { id: "I7a_closure_factory", area: "closures", milestone: "M2", kind: "probe",
    body: `const mk = () => { let n = 0; return () => ++n; }; const c = mk(); c(); c(); return String(c());` },
  { id: "I7b_closure_mutates_object", area: "closures", milestone: "M2", kind: "probe",
    body: `const h = { n: 0 }; const bump = () => { h.n += 1; }; bump(); bump(); return String(h.n);` },
  { id: "I7c_function_identity", area: "closures", milestone: "M2", kind: "probe",
    body: `const f = function () {}; const g = f; return (f === g) + "/" + (f === function () {});` },

  // ---- collections
  { id: "C1_map_object_keys", area: "collections", milestone: "M4", kind: "probe",
    body: `const a = { id: 1 }; const b = { id: 1 }; const m = new Map(); m.set(a, "first"); m.set(b, "second"); return String(m.size);` },
  { id: "C2_set_object_values", area: "collections", milestone: "M4", kind: "probe",
    body: `const a = { id: 1 }; const b = { id: 1 }; const s = new Set(); s.add(a); s.add(b); return String(s.size);` },
  { id: "C3_map_key_types", area: "collections", milestone: "M4", kind: "probe",
    body: `const m = new Map(); m.set(1, "n"); m.set("1", "s"); m.set(NaN, "nan"); return m.size + "/" + m.get(NaN);` },
  { id: "C4_set_same_value_zero", area: "collections", milestone: "M4", kind: "probe",
    body: `return String(new Set([NaN, NaN, 0, -0]).size);` },

  // ---- strings (UTF-16 code unit semantics)
  { id: "S1_utf16_length", area: "strings", milestone: "M1", kind: "probe",
    body: `return "😀".length + "/" + "héllo".length + "/" + "తెలుగు".length;` },
  { id: "S2_char_code_and_code_point", area: "strings", milestone: "M1", kind: "probe",
    body: `const s = "😀"; return s.charCodeAt(0) + "/" + s.codePointAt(0);` },
  { id: "S3_code_unit_ordering", area: "strings", milestone: "M1", kind: "probe",
    body: `return String("\\uFFFF" < "😀");` },
  { id: "S4_slice_by_code_unit", area: "strings", milestone: "M1", kind: "probe",
    body: `return "a😀b".slice(1, 3).length + "/" + "a😀b".indexOf("b");` },

  // ---- Number formatting
  { id: "N1_number_to_string", area: "numbers", milestone: "M1", kind: "probe",
    body: `return [String(1e21), String(0.000001), String(1 / 3), String(123.456), String(-0), String(1e-7), String(2 ** 53)].join("|");` },
  { id: "N2_string_to_number", area: "numbers", milestone: "M1", kind: "probe",
    body: `return [Number(""), Number("  12  "), Number("0x10"), Number("1e3"), Number("12px"), Number(".5")].join("|");` },

  // ---- errors and unsupported operations
  { id: "E1_unknown_method_throws", area: "errors", milestone: "M5", kind: "probe",
    body: `try { ({}).foo(); return "no-throw"; } catch (e) { return "throw"; }` },
  { id: "E2_recursion_depth", area: "errors", milestone: "M5", kind: "probe",
    body: `function f(n) { return n === 0 ? 0 : 1 + f(n - 1); } return String(f(200));` },

  // ---- React useRef persistence (TSX pages)
  { id: "R1_ref_primitive_persists", area: "react-ref", milestone: "M6", kind: "page", expectedSource: "spec",
    actions: "click:Inc,click:Inc", expected: "ref:2|n:2",
    tsx: `import { useRef, useState } from "react";
export default function P() {
  const r = useRef(0);
  const [n, setN] = useState(0);
  return (<div>
    <button onClick={() => { r.current = r.current + 1; setN(n + 1); }}>Inc</button>
    <text>ref:{r.current}|n:{n}</text>
  </div>);
}` },
  { id: "R2_ref_survives_rerender", area: "react-ref", milestone: "M6", kind: "page", expectedSource: "spec",
    actions: "click:Bump,click:Bump,click:Render", expected: "ref:2|n:1",
    tsx: `import { useRef, useState } from "react";
export default function P() {
  const r = useRef(0);
  const [n, setN] = useState(0);
  return (<div>
    <button onClick={() => { r.current = r.current + 1; }}>Bump</button>
    <button onClick={() => { setN(n + 1); }}>Render</button>
    <text>ref:{r.current}|n:{n}</text>
  </div>);
}` },
  { id: "R3_ref_object_alias_write", area: "react-ref", milestone: "M6", kind: "page", expectedSource: "spec",
    actions: "click:Inc", expected: "ref:7|n:1",
    tsx: `import { useRef, useState } from "react";
export default function P() {
  const r = useRef(0);
  const [n, setN] = useState(0);
  return (<div>
    <button onClick={() => { const a = r; a.current = 7; setN(n + 1); }}>Inc</button>
    <text>ref:{r.current}|n:{n}</text>
  </div>);
}` },
  { id: "R4_ref_object_member_write", area: "react-ref", milestone: "M6", kind: "page", expectedSource: "spec",
    actions: "click:Inc,click:Inc", expected: "ref:2|n:2",
    tsx: `import { useRef, useState } from "react";
export default function P() {
  const r = useRef({ v: 0 });
  const [n, setN] = useState(0);
  return (<div>
    <button onClick={() => { r.current.v += 1; setN(n + 1); }}>Inc</button>
    <text>ref:{r.current.v}|n:{n}</text>
  </div>);
}` },
];
