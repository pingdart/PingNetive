# PingNative Compatibility & Semantic Parity Matrix

> **Rule**: Never claim full ECMAScript conformance or cross-platform verification based on a subset corpus or a single host OS. Every status distinguishes verified native execution on `darwin-arm64` from unverified targets.

## 1. Platform Verification Matrix

| Platform | Differential Pass (`211`) | Fail | Unverified | Conformance (`25` discovered / `24` selected) | Notes |
| --- | --- | --- | --- | --- | --- |
| **macOS (`darwin-arm64`)** | **211** | **0** | **0** | **24 PASS, 0 FAIL, 1 UNSUPPORTED_FEATURE (`eval`)** | Verified via `pingnative test --suite differential` & `--suite conformance` (`tests/conformance/report_macos.json`); upstream `tc39/test262@a0d14da` `types/number` (`21/21 PASS`, `report_upstream_sample.json`) & 1,145-test sample (`430 PASS, 696 FAIL, 19 UNSUPPORTED_FEATURE`, `report_upstream_1000.json`). |
| **Windows (`x64`)** | 0 | 0 | 211 | `UNVERIFIED_ON_HOST` | Requires `windows-latest` CI runner in `.github/workflows/native-parity.yml` (`gh` CLI unavailable locally). |
| **Linux (`x64`)** | 0 | 0 | 211 | `UNVERIFIED_ON_HOST` | Requires `ubuntu-latest` CI runner in `.github/workflows/native-parity.yml` (`gh` CLI unavailable locally). |
| **Android (`arm64-v8a` / `x86_64`)** | 0 | 0 | 211 | `UNVERIFIED_ON_HOST` | `aarch64-linux-android` Rust target not installed on this host. |
| **iOS (Simulator / Device)** | 0 | 0 | 211 | `UNVERIFIED_ON_HOST` (7/7 `PingNativeIosTests` XCTest passed on `iPhone Duo`) | `xcodebuild test` (`iOS 27.1` Simulator) passed `7/7`; full 211-case iOS differential harness pending. |
| **Web Reference** | **211** | **0** | **0** | — | Verified via `pingnative test --suite differential --platform web` (`node v26.13.1`). |

## 2. M1–M11 Semantic Parity Status

| Milestone | Scope | Status (`darwin-arm64`) | Remaining / Deferred Scope |
| --- | --- | --- | --- |
| **M1** | Variables, primitives, `BigInt` (`JsBigInt` arbitrary-precision), `Symbol` + `Symbol.for`/`keyFor`, UTF-16 strings | Verified (`22` M1 + `crit_m1_bigint`) | Temporal dead zone (TDZ) edge cases |
| **M2** | Arithmetic, comparisons, logical short-circuit, 32-bit bitwise, `M2.9` object coercion (`Symbol.toPrimitive`/`valueOf`/`toString`), `M2.10` optional chaining (`fn?.()`, `obj.m?.()`, `a?.b.c`, `(a?.b).c`), logical assignments | Verified (`26` M2 + `crit_m2_logical_assign`) | Exotic host object coercion edge cases |
| **M3** | `if`/`else`, `for`, `while`, `do-while`, `break`/`continue`, `switch` strict matching + fallthrough + `default` placement, `for-of` (Unicode code points), `for-in` (own + prototype enumerable keys), labeled jumps | Verified (`21` M3 + `crit_m3_switch_inherited`) | `try`/`finally` interaction with `break`/`continue` labels |
| **M4** | Functions, curried/nested closures, default params, destructuring params, rest params, `call`, `apply`, `bind`, `this`, `new Fn(...)` | Verified (`24` M4 + `crit_m4_functions_closures`) | `new.target`, `arguments` edge cases |
| **M5** | `filter`, `map` (sparse-preserving), `reduce`, `sort`, `find`, `findIndex`, `some`, `every`, `reverse`, `splice`, `in` on sparse holes | Verified (`19` M5 + `crit_m5_arrays`) | `reduceRight`, `findLast`, `flat`, `flatMap`, `fill`, `Array.of` |
| **M6** | `Object.create`, `Object.keys`/`values`/`entries`/`assign`, `class`/`extends`/`super()`/`super.method()`/field initializers/`instanceof`, `Map`/`Set` (`SameValueZero`) | Verified (`24` M6 + `crit_m6_classes`) | Static/private class fields, `Proxy`, `Reflect`, `Object.freeze`/`seal` |
| **M7** | `JSON.parse`/`stringify` (`BigInt` `TypeError`, `SyntaxError`), `String` methods, UTF-16 vs `Array.from`, `RegExp.test`, `Date`, `Uint8Array` | Verified (`24` M7 + `crit_m7_stdlib`) | `JSON` revivers/replacer, `Intl`, `ArrayBuffer`/`DataView`, generators |
| **M8** | `async`/`await`, `Promise.resolve`/`reject`/`all`, `.then`/`.catch`, FIFO microtask queue | Verified (`15` M8 + `crit_m8_async`) | `Promise.allSettled`/`race`/`any`, `for-await-of`, multi-`await` loops |
| **M9** | `try`/`catch`/`finally`, `throw`, `Error`/`TypeError`/`RangeError`/`ReferenceError`/`SyntaxError`, `M9.1` multi-file ES modules (`import * as ns`, named/default/re-export) | Verified (`15` M9 + `crit_m9_error_handling`) | Dynamic `import()`, top-level `await`, cyclic live-binding mutations |
| **M10** | 100K closures + 100K cyclic objects stress test, `gc_semantics` (`13/13`), `collection_gc` (`6/6`) | Verified (`10` M10 + `crit_m10_memory_stress`) | Production automatic GC scheduling (`M5.5`) |
| **M11** | Cross-platform CI (`macos`, `linux`, `windows`) & TC39 Test262 (`tests/conformance/`) | macOS verified (`207/207` diff, `22/22` selected conformance, `3` explicit unsupported) | Live Windows, Linux, Android, iOS CI observation (`gh` CLI not installed locally) |
