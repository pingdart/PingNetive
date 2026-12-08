# Phase 13.4 — 100-Package Unmodified NPM Baseline Pilot & 120-Package Audit

> **Status**: Baseline Measurement Complete (`commit ef26c6a`, zero compiler edits made during measurement). **Phase 13.5 implementation is pending review of this report.**  
> **Host Scope**: Executed locally on **macOS `arm64`** (`Next.js 16.5.1`, `React 19.3.1`, `TypeScript 7.0.2`, `Node v26.13.1`). Windows, Linux, Android, and iOS Phase 13.4 re-runs have not been executed.

---

## 1. Methodology & Integrity Rules

1. Installed **100 additional unmodified NPM packages** (excluding the 20 packages from Phase 13.3) across **12 agreed categories** using `npm install --save-exact --legacy-peer-deps` with preserved `package.json` and `package-lock.json`.
2. Froze `crates/pingnative-compiler` and `crates/pingnative-runtime` at **`ef26c6a`** — **zero** package-specific adapters, replacement packages, source modifications, or compiler fixes were applied during measurement.
3. Evaluated each package across four independent gates:
   - **Dependency Resolution (`pingnative deps check`)**: Static lockfile/import/DOM/Proxy classification.
   - **TypeScript Validation (`tsc --noEmit`)**: Real TypeScript typecheck on the package usage harness.
   - **AOT Compilation (`pingnative_compiler::compile_project`)**: Real TSX -> IR -> JS AOT -> Rust lowering inside `aot_worker` (with an 8s per-package process timeout to catch crashes/hangs).
   - **Native Runtime vs Live `node` Parity**: Rendered output from compiled/interpreted native IR compared strictly against live `node` output on the identical expression.
4. **Compilation alone is never treated as runtime compatibility**: a package that compiled cleanly in `js_aot.rs` yet returned empty string `""`, `"0"`, `"object"`, or an incorrect value vs `node` is classified **`Partial`**, not `Supported`.

---

## 2. Executive Summary: Phase 13.4 (`100`) & Combined (`120`) Metrics

### Phase 13.4 Honest Runtime Classification (`n = 100`)

| Metric | Count / Ratio | Notes |
|---|---:|---|
| **Supported (Verified Runtime Match / Adapter)** | **2 / 100 (2.0%)** | `lucide-react`, `react-icons` via Existing SVG Extractor |
| **Partial (Compiles Clean, Runtime/Hook/Fetch Gap)** | **34 / 100 (34.0%)** | `29` JS output mismatches vs `node`, `3` unbridged React hook wrappers, `2` `typeof`-only HTTP `fetch` clients |
| **WebOnly (Browser DOM / Canvas / Portal / Observers)** | **30 / 100 (30.0%)** | Explicitly requires DOM, Canvas, KeyboardEvent, Portal, or Web Animation APIs |
| **ServerOnly** | **0 / 100 (0.0%)** | Targeted client-side NPM categories |
| **Unsupported (Compile Error / Crash / `Proxy`)** | **34 / 100 (34.0%)** | `33` `PING-E1000`/`E1006`/`E1301` diagnostics + `1` stack overflow (`semver`); note `@headlessui/react` (`WebOnly`) also hit a stack overflow (`2` total across `45` compile failures) |
| **TypeScript Valid (`tsc --noEmit`)** | **99 / 100 (99.0%)** | Only `rambda` failed TS check (`addProp` type signature) |
| **AOT Compilation Succeeded** | **55 / 100 (55.0%)** | Compile pass rate (**55.0%**) far exceeds verified runtime parity (**2.0%**) |
| **Direct AOT Success Rate** | **0 / 60 (0.0%)** | `31` of `60` Direct-AOT candidates compiled clean, `0` matched `node` end-to-end (`0.0%` of all 100) |
| **Existing Adapter Success Rate** | **2 / 2 (100.0%)** | Both `lucide-react` and `react-icons` extracted real SVGs from `node_modules` |
| **`pingnative deps check` Classification (all 107 installed / 100 pilot)** | `aot-compatible: 67`, `native-adapter: 2`, `web-only: 28`, `unsupported: 10` | Pilot subset (100): `64 aot-compatible`, `24 web-only`, `10 unsupported`, `2 native-adapter` (`multiVersionPackages: 10`) |

### Combined 120-Package Report (`20` Phase 13.3 + `100` Phase 13.4)

| Combined Classification (`n = 120`) | Phase 13.3 (`20`) | Phase 13.4 (`100`) | Combined (`120`) | Share |
|---|---:|---:|---:|---:|
| **Supported** | 11 | 2 | **13** | **10.8%** |
| **Partial** | 4 | 34 | **38** | **31.7%** |
| **WebOnly** | 4 | 30 | **34** | **28.3%** |
| **ServerOnly** | 0 | 0 | **0** | **0.0%** |
| **Unsupported** | 1 | 34 | **35** | **29.2%** |
| **Direct AOT Success (% of Candidates)** | 4 / 8 (50.0%) | 0 / 60 (0.0%) | **4 / 68** | **5.9%** (`3.3%` of 120) |
| **Existing Adapter Success** | 7 / 7 (100.0%) | 2 / 2 (100.0%) | **9 / 9** | **100%** |

---

## 3. Category Breakdown (Phase 13.4 — 100 Packages)

| Category | Total | Supported | Partial | WebOnly | Unsupported | AOT Compiled | TS Valid |
|---|---:|---:|---:|---:|---:|---:|---:|
| JS Utilities | 10 | 0 | 4 | 0 | 6 | 4 | 9 |
| Date & Time | 5 | 0 | 1 | 0 | 4 | 1 | 5 |
| Networking & HTTP | 10 | 0 | 4 | 3 | 3 | 6 | 10 |
| State Management | 10 | 0 | 5 | 0 | 5 | 5 | 10 |
| React Hooks | 10 | 0 | 1 | 8 | 1 | 2 | 10 |
| Forms & Validation | 10 | 0 | 3 | 1 | 6 | 4 | 10 |
| Animation | 5 | 0 | 0 | 5 | 0 | 5 | 5 |
| UI Components | 10 | 2 | 0 | 8 | 0 | 8 | 10 |
| Data Processing & Parsing | 10 | 0 | 4 | 3 | 3 | 6 | 10 |
| Node.js APIs | 10 | 0 | 6 | 0 | 4 | 6 | 10 |
| Internationalization | 5 | 0 | 4 | 0 | 1 | 4 | 5 |
| Data Visualization | 5 | 0 | 2 | 2 | 1 | 4 | 5 |
| **Total** | **100** | **2** | **34** | **30** | **34** | **55** | **99** |

---

## 4. Failure Classification & Empirical Root Causes

Every failure observed in the 100-package unmodified run falls into **five concrete technical clusters** rather than package-specific edge quirks:

1. **Recursive Stack Overflow Crashes in `js_aot.rs` (`2` packages)**:
   - Packages: `@headlessui/react`, `semver`.
   - Deeply cyclic ESM/CJS re-export graphs or nested AST chains exceed the OS main-thread stack during recursive compilation.
2. **TSX / Component Parser Syntax Coverage Gaps (`24` compile failures in `parser.rs`)**:
   - `const [x] = ...` single-element array destructuring (`PING-E1000: Expected token Comma`): `use-immer`, `ahooks`, `use-debounce`, `@uidotdev/usehooks`, `use-local-storage-state`, `@conform-to/react` (6 packages).
   - Component-body statement & hook destructuring (`PING-E1006: Unsupported statement Equal/RParen/Comma/useHotkeys inside component body`): `swr`, `usehooks-ts`, `react-intersection-observer`, `react-i18next`, `valtio`, `immer`, `valibot`, `joi`, `superstruct`, `react-hotkeys-hook` (10 packages).
   - TypeScript casts (`as any`), multi-line/complex expressions, and export header constraints (`PING-E1000` `Expected token RParen`/`RBrace`/`Expected expression`/`Expected export default`): `rambda`, `tailwind-merge`, `deepmerge`, `chrono-node`, `spacetime`, `arktype`, `papaparse`, `d3-array` (8 packages).
3. **UMD / CJS / Barrel Module Binding Misses (`18` `Unknown identifier` errors)**:
   - Compiler emits `Unknown identifier <name> in expression` when an imported ESM/CJS wrapper uses default/UMD factory exports, destructured multi-exports, or Node globals not pre-registered at component module scope: `nanoid`, `classnames`, `klona`, `dayjs`, `luxon`, `superagent`, `@tanstack/react-query`, `qs`, `effector`, `@mantine/hooks`, `class-validator`, `downshift`, `js-yaml`, `fast-xml-parser`, `cheerio`, `buffer`, `path-browserify`, `debug`.
4. **Pure-JS AOT Runtime Semantics Divergence (`29` `Partial` packages passing compilation)**:
   - Inspected compiled bundles (`clsx`, `mitt`, etc.) directly expose the core causes: assignment expressions embedded inside logical/conditional/object expressions (`(e=arguments[f])&&...`), `for...in` property iteration, closure `Map`/object mutation across returned arrow methods, `RegExp.exec` match groups (`ms`, `query-string`, `dotenv`, `intl-messageformat`), and CommonJS/class prototype method dispatch returning `""`, `"0"`, or `"object"` instead of the `node` result.
   - Packages affected (`29`): `remeda`, `es-toolkit`, `radash`, `clsx`, `ms`, `query-string`, `eventsource-parser`, `jotai`, `nanostores`, `xstate`, `redux`, `@tanstack/store`, `ajv`, `final-form`, `csv-parse`, `gray-matter`, `micromark`, `fuse.js`, `events`, `mitt`, `chalk`, `dotenv`, `lru-cache`, `p-limit`, `i18next`, `intl-messageformat`, `@lingui/core`, `d3-scale`, `d3-shape`.
5. **Browser Web APIs, `Proxy`, and Unbridged External React Hooks (`30` WebOnly + `6` non-Supported)**:
   - **`WebOnly` (`30`)**: DOM layout/observers, browser animation/RAF, portals/modals, toast containers, and Canvas/SVG chart renderers (`cross-fetch`, `isomorphic-fetch`, `swr`, `usehooks-ts`, `ahooks`, `@uidotdev/usehooks`, `react-intersection-observer`, `react-use-websocket`, `@mantine/hooks`, `react-hotkeys-hook`, `use-local-storage-state`, `formik`, `gsap`, `animejs`, `motion`, `@formkit/auto-animate`, `canvas-confetti`, `@headlessui/react`, `@radix-ui/react-tabs`, `@radix-ui/react-popover`, `cmdk`, `sonner`, `react-day-picker`, `react-hot-toast`, `downshift`, `papaparse`, `xlsx`, `dompurify`, `recharts`, `chart.js`). Note: `@headlessui/react` (`web-only`) also hit a Rust stack overflow during `aot_worker` compile.
   - **Runtime `new Proxy()` (`1`)**: `mobx` rejected with `PING-E1301` (alongside `@reduxjs/toolkit` from Phase 13.3; note `es-toolkit`, `radash`, `valtio`, `immer` were also flagged for Proxy hazards by `deps check`).
   - **Fetch/Streaming (`2`)**: `ofetch`, `wretch` (`typeof` passes, actual `fetch`/`Request`/`Response` streaming unbridged).
   - **External JS React Hooks (`3` pure-JS Partial)**: `react-error-boundary`, `react-final-form`, `react-intl` call React hooks inside `node_modules` JS that are not lowered into `ComponentIr` `StateStore` slots.

---

## 5. Prioritized Phase 13.5 Core Compiler Improvement Plan (Pending Review)

> **Important**: Phase 13.5 implementation has **not** started. The priorities below address the systematic engine failures measured in this baseline without adding single-package hacks.

| Priority | Target Module(s) | Systematic Compiler / Runtime Upgrade | Expected Impact on Failing Clusters |
|---|---|---|---|
| **P0-1** | `js_aot.rs` (Safety) | Replace unbounded recursion in module/AST compilation & evaluation with visited-module cycle guards and explicit depth/budget limits (no OS stack overflow crashes). | Eliminates crashes on `semver`, `@headlessui/react`, and cyclic graphs. |
| **P0-2** | `parser.rs` (TSX/TS Syntax) | Support single-element array destructuring `const [x] = ...`, arbitrary hook/call destructuring statements inside component bodies, and TypeScript `as Type` / `satisfies` / multi-line call parsing. | Fixes **24** TSX compile rejections across hooks, forms, state, and utility libs. |
| **P0-3** | `js_aot.rs` + `resolver.rs` (Module Bindings) | Complete ESM `export * from` barrel tracing, CommonJS `module.exports = fn` / UMD wrapper extraction, and named/default binding resolution. | Resolves **18** `Unknown identifier` errors (`dayjs`, `luxon`, `nanoid`, `classnames`, `qs`, `js-yaml`, `cheerio`, etc.). |
| **P0-4** | `js_aot.rs` + `interpreter.rs` + `web_apis.rs` (JS Semantics) | Add assignment-expression evaluation inside `&&`/`||`/ternary/call args, `for...in`, mutable captured `Map`/`Set`/object cells across sibling closures, full `RegExp.exec` match array + capture groups, and complete `Array`/`String`/`Object`/`JSON` prototype helpers. | Directly addresses the **29** pure-JS `Partial` runtime mismatches (`remeda`, `es-toolkit`, `clsx`, `ms`, `mitt`, `jotai`, `redux`, `xstate`, `ajv`, `d3-*`, etc.). |
| **P1-1** | `js_aot.rs` + `web_apis.rs` (Node Core Builtins) | Wire pure-Rust builtin shims for `Buffer`, `path`, `events`, and readable/writable stream primitives (`PING-E1306` boundary respected for fs/child_process/secrets). | Enables `events`, `buffer`, `path-browserify`, `readable-stream`, and downstream parsers (`gray-matter`, `csv-parse`). |
| **P1-2** | `crates/pingnative-compiler` (External React Hooks) | Lower standard `react` hook calls (`useState`, `useRef`, `useEffect`, `useMemo`, `useCallback`, `useContext`) inside imported `node_modules` hook modules onto `StateStore` slots. | Unlocks `use-debounce`, `use-immer`, `react-final-form`, `react-intl`, `@tanstack/react-table` `useTable()`, and React hook libraries. |
| **P1-3** | `web_apis.rs` + `crates/pingnative-runtime` (Fetch Standard) | Bridge standard Web `fetch`, `Request`, `Response`, `Headers`, and `AbortController` onto native HTTP transport (`NSURLSession` / WinHTTP / OpenSSL). | Upgrades `ky`, `ofetch`, `wretch`, and standard REST SDKs beyond `typeof`-only checks. |
| **P2** | `.github/workflows/ci.yml` + Cross-Platform Parity | Re-run Phase 13.3 + Phase 13.4 test suites across Windows, Linux, Android Emulator, and iOS Simulator after P0/P1 fixes land; evaluate constrained static `Proxy` patterns or document permanent `PING-E1301` exclusion. | Establishes six-platform parity instead of macOS-only baseline telemetry. |

---

## 6. Complete 100-Package Baseline Compatibility Matrix

> Abbreviations in columns: `DC` = `pingnative deps check` class (`aot` = `aot-compatible`, `adapter` = `native-adapter`, `web` = `web-only`, `unsup` = `unsupported`); `TS` = `tsc --noEmit`; `AOT` = `compile_project` status + compiled JS fn count + ms.

| # | Package (`pinned`) | Category | DC | TS | AOT Compile | Native Output | Reference (`node`) | Exec Path | Status | Observed Root Cause / Notes |
|---:|---|---|---|---|---|---|---|---|---|---|
| 1 | `remeda@2.62.4` | JS Utilities | aot | Pass | Pass (476 fns, 17.88ms) | `0` | `2` | Direct AOT | **Partial** | Runtime output mismatch: native="0" vs node="2" |
| 2 | `es-toolkit@1.53.2` | JS Utilities | unsup | Pass | Pass (301 fns, 19.24ms) | `0` | `2` | Unsupported | **Partial** | Runtime output mismatch: native="0" vs node="2" |
| 3 | `radash@12.1.1` | JS Utilities | unsup | Pass | Pass (21 fns, 0.59ms) | `hello_world` | `helloWorld` | Unsupported | **Partial** | Runtime output mismatch: native="hello_world" vs node="helloWorld" |
| 4 | `rambda@11.4.0` | JS Utilities | aot | Fail | Fail | — | `undefined` | Direct AOT | **Unsupported** | PING-E1000: Expected token RParen |
| 5 | `nanoid@6.0.2` | JS Utilities | aot | Pass | Fail | — | `10` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `nanoid` in expression |
| 6 | `clsx@2.1.1` | JS Utilities | aot | Pass | Pass (1 fns, 0.35ms) | `` | `a c` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="a c" |
| 7 | `classnames@2.5.1` | JS Utilities | aot | Pass | Fail | — | `a b` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `classNames` in expression |
| 8 | `tailwind-merge@3.7.3` | JS Utilities | aot | Pass | Fail | — | `px-4` | Direct AOT | **Unsupported** | PING-E1000: Expected token RBrace |
| 9 | `deepmerge@4.3.1` | JS Utilities | aot | Pass | Fail | — | `2` | Direct AOT | **Unsupported** | PING-E1000: Expected token RParen |
| 10 | `klona@2.0.6` | JS Utilities | aot | Pass | Fail | — | `9` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `klona` in expression |
| 11 | `dayjs@1.11.23` | Date & Time | aot | Pass | Fail | — | `2026-01-06` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `dayjs` in expression |
| 12 | `luxon@3.7.2` | Date & Time | aot | Pass | Fail | — | `2026-01-06` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `DateTime` in expression |
| 13 | `ms@2.1.3` | Date & Time | aot | Pass | Pass (5 fns, 0.49ms) | `` | `172800000` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="172800000" |
| 14 | `chrono-node@2.10.3` | Date & Time | aot | Pass | Fail | — | `2026` | Direct AOT | **Unsupported** | PING-E1000: Expected expression |
| 15 | `spacetime@7.19.0` | Date & Time | aot | Pass | Fail | — | `2026-01-06` | Direct AOT | **Unsupported** | PING-E1000: Expected token RBrace |
| 16 | `ofetch@1.5.1` | Networking & HTTP | aot | Pass | Pass (87 fns, 3.12ms) | `object` | `function` | Direct AOT | **Partial** | Compiles cleanly (`typeof` only); browser fetch/Request/Response network execution not wired |
| 17 | `superagent@10.4.2` | Networking & HTTP | unsup | Pass | Fail | — | `function` | Unsupported | **Unsupported** | PING-E1000: Unknown identifier `superagent` in expression |
| 18 | `cross-fetch@4.1.0` | Networking & HTTP | web | Pass | Pass (72 fns, 1.74ms) | `boolean` | `function` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 19 | `isomorphic-fetch@3.0.0` | Networking & HTTP | aot | Pass | Pass (0 fns, 0.19ms) | `ok` | `browser/node-fetch polyfi…` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 20 | `wretch@3.0.9` | Networking & HTTP | aot | Pass | Pass (47 fns, 2.09ms) | `function` | `function` | Direct AOT | **Partial** | Compiles cleanly (`typeof` only); browser fetch/Request/Response network execution not wired |
| 21 | `swr@2.5.1` | Networking & HTTP | web | Pass | Fail | — | `React hook: requires asyn…` | WebOnly | **WebOnly** | PING-E1006: Unsupported statement Equal inside component body |
| 22 | `@tanstack/react-query@5.108.6` | Networking & HTTP | aot | Pass | Fail | — | `function` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `qc` in expression |
| 23 | `qs@6.17.1` | Networking & HTTP | aot | Pass | Fail | — | `a=1&b=x` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `qs` in expression |
| 24 | `query-string@10.0.0` | Networking & HTTP | aot | Pass | Pass (57 fns, 1.88ms) | `` | `a=1&b=x` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="a=1&b=x" |
| 25 | `eventsource-parser@4.1.3` | Networking & HTTP | aot | Pass | Pass (17 fns, 1.13ms) | `` | `hello` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="hello" |
| 26 | `jotai@3.1.0` | State Management | aot | Pass | Pass (70 fns, 2.43ms) | `` | `5` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="5" |
| 27 | `valtio@2.3.2` | State Management | aot | Pass | Fail | — | `3` | Direct AOT | **Unsupported** | PING-E1006: Unsupported statement RParen inside component body |
| 28 | `mobx@7.1.8` | State Management | unsup | Pass | Fail | — | `4` | Unsupported | **Unsupported** | PING-E1301: Runtime `new Proxy()` meta-programming is unsupported in static Native AOT |
| 29 | `nanostores@1.5.5` | State Management | aot | Pass | Pass (13 fns, 0.79ms) | `` | `9` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="9" |
| 30 | `xstate@5.33.5` | State Management | aot | Pass | Pass (351 fns, 9.12ms) | `` | `done` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="done" |
| 31 | `immer@11.2.14` | State Management | aot | Pass | Fail | — | `3` | Direct AOT | **Unsupported** | PING-E1006: Unsupported statement Comma inside component body |
| 32 | `redux@5.0.1` | State Management | aot | Pass | Pass (44 fns, 1.28ms) | `` | `2` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="2" |
| 33 | `effector@23.5.2` | State Management | aot | Pass | Fail | — | `5` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `runEff` in expression |
| 34 | `use-immer@0.11.0` | State Management | aot | Pass | Fail | — | `React hook: requires useI…` | Direct AOT | **Unsupported** | PING-E1000: Expected token Comma |
| 35 | `@tanstack/store@0.11.3` | State Management | aot | Pass | Pass (19 fns, 1.33ms) | `` | `7` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="7" |
| 36 | `usehooks-ts@3.1.1` | React Hooks | web | Pass | Fail | — | `React hook library (count…` | WebOnly | **WebOnly** | PING-E1006: Unsupported statement Equal inside component body |
| 37 | `ahooks@3.11.0` | React Hooks | web | Pass | Fail | — | `React hook library (state…` | WebOnly | **WebOnly** | PING-E1000: Expected token Comma |
| 38 | `use-debounce@10.1.1` | React Hooks | aot | Pass | Fail | — | `React hook library (val=a…` | Direct AOT | **Unsupported** | PING-E1000: Expected token Comma |
| 39 | `@uidotdev/usehooks@2.4.1` | React Hooks | web | Pass | Fail | — | `React hook library (count…` | WebOnly | **WebOnly** | PING-E1000: Expected token Comma |
| 40 | `react-intersection-observer@11.0.1` | React Hooks | web | Pass | Fail | — | `Browser IntersectionObser…` | WebOnly | **WebOnly** | PING-E1006: Unsupported statement Equal inside component body |
| 41 | `react-use-websocket@4.13.0` | React Hooks | unsup | Pass | Pass (90 fns, 7.73ms) | `` | `React browser WebSocket h…` | WebOnly | **WebOnly** | Browser/DOM dependency (uses Proxy runtime reflection) |
| 42 | `@mantine/hooks@9.9.0` | React Hooks | web | Pass | Fail | — | `10` | WebOnly | **WebOnly** | PING-E1000: Unknown identifier `clamp` in expression |
| 43 | `react-error-boundary@6.1.7` | React Hooks | aot | Pass | Pass (18 fns, 1.08ms) | `ok` | `React class/hook ErrorBou…` | Direct AOT | **Partial** | External React hook in node_modules JS not lowered to native StateStore hooks |
| 44 | `react-hotkeys-hook@5.4.0` | React Hooks | web | Pass | Fail | — | `Browser KeyboardEvent DOM…` | WebOnly | **WebOnly** | PING-E1006: Unsupported statement `useHotkeys` inside component body |
| 45 | `use-local-storage-state@20.0.0` | React Hooks | web | Pass | Fail | — | `Browser localStorage DOM …` | WebOnly | **WebOnly** | PING-E1000: Expected token Comma |
| 46 | `formik@2.4.9` | Forms & Validation | web | Pass | Pass (298 fns, 34.98ms) | `form` | `React form context compon…` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 47 | `valibot@1.6.0` | Forms & Validation | aot | Pass | Fail | — | `true` | Direct AOT | **Unsupported** | PING-E1006: Unsupported statement RParen inside component body |
| 48 | `joi@18.3.2` | Forms & Validation | aot | Pass | Fail | — | `true` | Direct AOT | **Unsupported** | PING-E1006: Unsupported statement RParen inside component body |
| 49 | `ajv@8.20.0` | Forms & Validation | aot | Pass | Pass (476 fns, 21.56ms) | `` | `true` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="true" |
| 50 | `superstruct@2.0.2` | Forms & Validation | aot | Pass | Fail | — | `true` | Direct AOT | **Unsupported** | PING-E1006: Unsupported statement RParen inside component body |
| 51 | `arktype@3.0.5` | Forms & Validation | unsup | Pass | Fail | — | `true` | Unsupported | **Unsupported** | PING-E1000: Expected `export default function ComponentName()` |
| 52 | `class-validator@0.15.1` | Forms & Validation | aot | Pass | Fail | — | `true` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `isEmail` in expression |
| 53 | `@conform-to/react@1.21.4` | Forms & Validation | unsup | Pass | Fail | — | `Browser DOM form + Proxy …` | Unsupported | **Unsupported** | PING-E1000: Expected token Comma |
| 54 | `final-form@5.0.1` | Forms & Validation | aot | Pass | Pass (139 fns, 5.09ms) | `` | `3` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="3" |
| 55 | `react-final-form@7.0.1` | Forms & Validation | aot | Pass | Pass (205 fns, 7.48ms) | `` | `React form wrapper compon…` | Direct AOT | **Partial** | External React hook in node_modules JS not lowered to native StateStore hooks |
| 56 | `gsap@3.15.1` | Animation | aot | Pass | Pass (325 fns, 14.21ms) | `object` | `Browser DOM animation eng…` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 57 | `animejs@5.0.0` | Animation | aot | Pass | Pass (238 fns, 22.25ms) | `function` | `Browser DOM/SVG animation…` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 58 | `motion@15.0.1` | Animation | web | Pass | Pass (1769 fns, 154.17ms) | `hi` | `React DOM motion runtime` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 59 | `@formkit/auto-animate@0.11.0` | Animation | web | Pass | Pass (64 fns, 2.44ms) | `function` | `Browser MutationObserver …` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 60 | `canvas-confetti@1.9.4` | Animation | web | Pass | Pass (55 fns, 1.97ms) | `object` | `HTMLCanvasElement DOM con…` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 61 | `lucide-react@1.88.0` | UI Components | adapter | Pass | Pass (0 fns, 406.36ms) | `SVG×1` | `SVG vector icon adapter` | Existing Adapter | **Supported** | Matched runtime behavior |
| 62 | `react-icons@5.7.0` | UI Components | adapter | Pass | Pass (0 fns, 2.5ms) | `SVG×1` | `SVG vector icon adapter` | Existing Adapter | **Supported** | Matched runtime behavior |
| 63 | `@headlessui/react@2.2.10` | UI Components | web | Pass | Fail | — | `Browser DOM ARIA UI widget` | WebOnly | **WebOnly** | CRASH:  thread 'main' (1110657) has overflowed its stack fatal runtime error: stack overflow, aborting  |
| 64 | `@radix-ui/react-tabs@1.2.4` | UI Components | web | Pass | Pass (203 fns, 15.6ms) | `tab1` | `Browser DOM Radix Tabs wi…` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 65 | `@radix-ui/react-popover@1.3.4` | UI Components | web | Pass | Pass (592 fns, 35.18ms) | `pop` | `Browser DOM portal Popover` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 66 | `cmdk@1.1.1` | UI Components | web | Pass | Pass (490 fns, 20.23ms) | `cmd` | `Browser DOM Command palet…` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 67 | `sonner@2.0.8` | UI Components | web | Pass | Pass (85 fns, 3.46ms) | `` | `Browser DOM toast portal` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 68 | `react-day-picker@10.0.2` | UI Components | aot | Pass | Pass (422 fns, 83.07ms) | `` | `Browser DOM date picker` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 69 | `react-hot-toast@2.6.1` | UI Components | web | Pass | Pass (40 fns, 2.5ms) | `` | `Browser DOM toast compone…` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 70 | `downshift@9.5.0` | UI Components | web | Pass | Fail | — | `Browser DOM combobox/sele…` | WebOnly | **WebOnly** | PING-E1000: Unknown identifier `useSelect` in expression |
| 71 | `papaparse@5.7.1` | Data Processing & Parsing | web | Pass | Fail | — | `2` | WebOnly | **WebOnly** | PING-E1000: Expected token RParen |
| 72 | `js-yaml@5.5.1` | Data Processing & Parsing | aot | Pass | Fail | — | `42` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `doc` in expression |
| 73 | `csv-parse@7.0.3` | Data Processing & Parsing | aot | Pass | Pass (59 fns, 3.28ms) | `` | `3` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="3" |
| 74 | `fast-xml-parser@5.12.1` | Data Processing & Parsing | aot | Pass | Fail | — | `7` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `runXml` in expression |
| 75 | `xlsx@0.18.5` | Data Processing & Parsing | web | Pass | Pass (1032 fns, 221.62ms) | `` | `1` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 76 | `cheerio@1.2.0` | Data Processing & Parsing | aot | Pass | Fail | — | `hello` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `$` in expression |
| 77 | `gray-matter@4.0.3` | Data Processing & Parsing | unsup | Pass | Pass (45 fns, 2.47ms) | `` | `hi` | Unsupported | **Partial** | Runtime output mismatch: native="" vs node="hi" |
| 78 | `dompurify@3.5.1` | Data Processing & Parsing | web | Pass | Pass (106 fns, 6.39ms) | `object` | `Requires browser DOM/Wind…` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 79 | `micromark@4.0.3` | Data Processing & Parsing | aot | Pass | Pass (402 fns, 17.96ms) | `` | `"<h1>Hi</h1>"` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="\"<h1>Hi</h1>\"" |
| 80 | `fuse.js@7.5.0` | Data Processing & Parsing | aot | Pass | Pass (79 fns, 4.97ms) | `` | `Apple` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="Apple" |
| 81 | `events@3.3.0` | Node.js APIs | aot | Pass | Pass (36 fns, 1.93ms) | `0` | `6` | Direct AOT | **Partial** | Runtime output mismatch: native="0" vs node="6" |
| 82 | `buffer@6.0.3` | Node.js APIs | aot | Pass | Fail | — | `6869` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `Buffer` in expression |
| 83 | `path-browserify@1.0.1` | Node.js APIs | aot | Pass | Fail | — | `/a/c` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `path` in expression |
| 84 | `semver@7.8.6` | Node.js APIs | aot | Pass | Fail | — | `true` | Direct AOT | **Unsupported** | CRASH:  thread 'main' (1110869) has overflowed its stack fatal runtime error: stack overflow, aborting  |
| 85 | `mitt@3.0.1` | Node.js APIs | aot | Pass | Pass (7 fns, 0.57ms) | `0` | `4` | Direct AOT | **Partial** | Runtime output mismatch: native="0" vs node="4" |
| 86 | `debug@4.4.3` | Node.js APIs | aot | Pass | Fail | — | `function` | Direct AOT | **Unsupported** | PING-E1000: Unknown identifier `d` in expression |
| 87 | `chalk@6.0.1` | Node.js APIs | aot | Pass | Pass (40 fns, 4.1ms) | `0` | `2` | Direct AOT | **Partial** | Runtime output mismatch: native="0" vs node="2" |
| 88 | `dotenv@18.0.10` | Node.js APIs | aot | Pass | Pass (13 fns, 1.06ms) | `` | `8080` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="8080" |
| 89 | `lru-cache@11.5.4` | Node.js APIs | aot | Pass | Pass (23 fns, 2.49ms) | `` | `11` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="11" |
| 90 | `p-limit@7.3.3` | Node.js APIs | aot | Pass | Pass (18 fns, 0.9ms) | `object` | `function` | Direct AOT | **Partial** | Runtime output mismatch: native="object" vs node="function" |
| 91 | `i18next@27.2.11` | Internationalization | aot | Pass | Pass (242 fns, 6.76ms) | `object` | `function` | Direct AOT | **Partial** | Runtime output mismatch: native="object" vs node="function" |
| 92 | `react-i18next@18.0.3` | Internationalization | unsup | Pass | Fail | — | `React i18n context/hook w…` | Unsupported | **Unsupported** | PING-E1006: Unsupported statement Equal inside component body |
| 93 | `intl-messageformat@12.2.1` | Internationalization | aot | Pass | Pass (82 fns, 8.23ms) | `` | `Hi Ada` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="Hi Ada" |
| 94 | `react-intl@12.2.3` | Internationalization | aot | Pass | Pass (162 fns, 31.43ms) | `` | `React i18n context/compon…` | Direct AOT | **Partial** | External React hook in node_modules JS not lowered to native StateStore hooks |
| 95 | `@lingui/core@6.12.0` | Internationalization | aot | Pass | Pass (134 fns, 4.22ms) | `` | `Hello` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="Hello" |
| 96 | `recharts@3.11.3` | Data Visualization | web | Pass | Pass (2641 fns, 179.77ms) | `` | `Browser SVG React chartin…` | WebOnly | **WebOnly** | Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime |
| 97 | `chart.js@4.6.3` | Data Visualization | unsup | Pass | Pass (695 fns, 58.84ms) | `function` | `HTMLCanvasElement DOM cha…` | WebOnly | **WebOnly** | Browser/DOM dependency (uses Proxy runtime reflection) |
| 98 | `d3-scale@4.0.3` | Data Visualization | aot | Pass | Pass (487 fns, 11.57ms) | `` | `50` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="50" |
| 99 | `d3-array@3.2.5` | Data Visualization | aot | Pass | Fail | — | `9` | Direct AOT | **Unsupported** | PING-E1000: Expected token RBrace |
| 100 | `d3-shape@3.2.1` | Data Visualization | aot | Pass | Pass (228 fns, 5.9ms) | `` | `M0,0L10,10` | Direct AOT | **Partial** | Runtime output mismatch: native="" vs node="M0,0L10,10" |

---

## 7. Reproducibility & Saved Artifacts

All inputs, lockfiles, native AOT harness sources, and raw JSON telemetry are preserved in [benchmarks/phase13_4/](../benchmarks/phase13_4/):
- [benchmarks/phase13_4/package.json](../benchmarks/phase13_4/package.json) & [benchmarks/phase13_4/package-lock.json](../benchmarks/phase13_4/package-lock.json) — exact pinned dependency versions for all 100 pilot packages + runtime dependencies.
- [benchmarks/phase13_4/deps_check.json](../benchmarks/phase13_4/deps_check.json) — raw `pingnative deps check --json` classification dump.
- [benchmarks/phase13_4/aot_worker/](../benchmarks/phase13_4/aot_worker/src/main.rs) — standalone Rust harness calling unmodified `pingnative_compiler::compile_project` + `Interpreter` against commit `ef26c6a`.
- [benchmarks/phase13_4/run_baseline.mjs](../benchmarks/phase13_4/run_baseline.mjs) — automated `tsc`, `node`, and `aot_worker` differential evaluation runner.
- [benchmarks/phase13_4/phase13_4_results.json](../benchmarks/phase13_4/phase13_4_results.json) & [benchmarks/phase13_4/phase13_4_summary.json](../benchmarks/phase13_4/phase13_4_summary.json) — full raw dataset and summary statistics from which this report was generated.
