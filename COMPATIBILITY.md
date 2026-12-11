# PingNative Compatibility & Semantic Parity Matrix

> **Rule**: Never claim full ECMAScript conformance or cross-platform verification based on a subset corpus or a single host OS. Every status distinguishes verified native execution on `darwin-arm64` from unverified targets.

## 1. Platform Verification Matrix

| Platform | Corpus Pass | Fail | Unsupported | Unverified | Notes |
| --- | --- | --- | --- | --- | --- |
| **macOS (`darwin-arm64`)** | **38** | **0** | **0** | **0** | Verified via `target/debug/pingnative test --suite differential --platform macos --native-only` against Node.js. |
| **Windows (`x64`)** | 0 | 0 | 0 | 38 | `UNVERIFIED_ON_HOST` (requires `windows-latest` CI runner in `.github/workflows/native-parity.yml`). |
| **Linux (`x64`)** | 0 | 0 | 0 | 38 | `UNVERIFIED_ON_HOST` (requires `ubuntu-latest` CI runner in `.github/workflows/native-parity.yml`). |
| **Android (`arm64-v8a` / `x86_64`)** | 0 | 0 | 0 | 38 | `UNVERIFIED_ON_HOST` (requires Android NDK/emulator runner). |
| **iOS (Simulator / Device)** | 0 | 0 | 0 | 38 | `UNVERIFIED_ON_HOST` (requires iOS Simulator / physical device runner). |
| **Web Reference** | — | — | — | — | Reference execution via Node.js (`tests/differential/corpus.json`). |

## 2. M1–M11 Semantic Parity Status

| Milestone | Scope | Status (`darwin-arm64`) | Remaining / Deferred Scope |
| --- | --- | --- | --- |
| **M1** | Variables, primitives, `BigInt` (`JsBigInt` arbitrary-precision), `Symbol` + `Symbol.for`/`keyFor`, UTF-16 strings | Verified (tested corpus + `crit_m1_bigint`) | Temporal dead zone (TDZ) edge cases, `Symbol.keyFor` edge corpus |
| **M2** | Arithmetic, comparisons, logical short-circuit, 32-bit bitwise, optional chaining `?.` / `?.[`, logical assignments (`??=`, `\|\|=`, `&&=`) on vars/props/indexes, `[] == 0` | Verified (tested corpus + `crit_m2_logical_assign`) | `M2.9` custom `valueOf`/`toString`/`Symbol.toPrimitive`; `M2.10` `fn?.()` and continuous `a?.b.c` short-circuiting |
| **M3** | `if`/`else`, `for`, `while`, `do-while`, `break`/`continue`, `switch` strict matching + fallthrough + `default` placement, `for-of` (Unicode code points), `for-in` (own + prototype enumerable keys), labeled jumps | Verified (tested corpus + `crit_m3_switch_inherited`) | `try`/`finally` interaction with `break`/`continue` labels |
| **M4** | Functions, closures, default params, rest params, `call`, `apply`, `bind`, `this`, recursion | Verified (`crit_m4_functions_closures`, closures) | `new.target`, mutual recursion stress, `arguments` edge cases |
| **M5** | `filter`, `map` (sparse-preserving), `reduce`, `sort`, `find`, `findIndex`, `some`, `every`, `reverse`, `splice`, `in` on sparse holes | Verified (`crit_m5_arrays`, `ts_array_hof_pipeline`) | `reduceRight`, `findLast`, `flat`, `flatMap`, `fill`, `Array.of` |
| **M6** | `Object.create`, `Object.keys`/`values`/`entries`/`assign`, `class`/`extends`/`super()`/`super` getters/`instanceof`, `Map`/`Set` (`SameValueZero`) | Verified (`crit_m6_classes`, `ts_collections_map_set_groupby`) | Static/private class fields, `Proxy`, `Reflect`, `Object.freeze`/`seal` |
| **M7** | `JSON.parse`/`stringify` (`SyntaxError`), `String.includes`/slice/case, UTF-16 vs `Array.from` code points, `RegExp.test`, `Date.getUTCFullYear`, `Uint8Array` | Verified (`crit_m7_stdlib`) | `JSON` revivers/replacer, `Intl`, `ArrayBuffer`/`DataView`, generators |
| **M8** | `async`/`await`, `Promise.resolve`/`reject`/`all`, `.then`/`.catch`, FIFO microtask queue | Verified (`crit_m8_async`) | `Promise.allSettled`/`race`/`any`, `for-await-of`, multi-`await` loops |
| **M9** | `try`/`catch`/`finally`, `throw`, `Error`/`TypeError`/`RangeError`/`ReferenceError`/`SyntaxError`, `finally` return override | Verified (`crit_m9_error_handling`) | Multi-file ES module live bindings & cyclic import differential suite |
| **M10** | 100K closures + 100K cyclic objects stress test | Verified (`crit_m10_memory_stress`) | Leak/RSS telemetry & sanitizer automation |
| **M11** | Cross-platform CI (`macos`, `linux`, `windows`) | CI workflow added (`.github/workflows/native-parity.yml`) | Live Windows, Linux, Android, iOS runs + TC39 Test262 harness integration |
