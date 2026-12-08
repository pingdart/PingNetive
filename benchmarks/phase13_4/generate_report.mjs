import fs from "node:fs";
import path from "node:path";

const dir = path.dirname(new URL(import.meta.url).pathname);
const repoRoot = path.resolve(dir, "../..");
const resultsDoc = JSON.parse(fs.readFileSync(path.join(dir, "phase13_4_results.json"), "utf8"));
const summaryDoc = JSON.parse(fs.readFileSync(path.join(dir, "phase13_4_summary.json"), "utf8"));
const depsCheckDoc = JSON.parse(fs.readFileSync(path.join(dir, "deps_check.json"), "utf8"));

const results = resultsDoc.results;
const p4 = summaryDoc.phase134;
const p3 = summaryDoc.phase133;
const c120 = summaryDoc.combined120;

const esc = (s) => String(s ?? "").replace(/\|/g, "\\|").replace(/\n/g, " ");
const clip = (s, n = 48) => {
  const str = String(s ?? "").replace(/\n/g, " ");
  return str.length > n ? `${str.slice(0, n - 1)}…` : str;
};

const failedCompile = results.filter((r) => !r.aotOk);
const stackCrash = failedCompile.filter((r) => (r.rootCause || "").includes("stack overflow"));
const proxyErr = failedCompile.filter((r) => (r.rootCause || "").includes("PING-E1301"));
const missingIdent = failedCompile.filter((r) => (r.rootCause || "").includes("Unknown identifier"));
const syntaxErr = failedCompile.filter(
  (r) =>
    !(r.rootCause || "").includes("stack overflow") &&
    !(r.rootCause || "").includes("PING-E1301") &&
    !(r.rootCause || "").includes("Unknown identifier")
);
const partials = results.filter((r) => r.status === "Partial");
const jsEvalMismatch = partials.filter((r) => (r.rootCause || "").startsWith("Runtime output mismatch:"));
const extReactHooks = partials.filter((r) => (r.rootCause || "").includes("External React hook"));
const fetchRuntime = partials.filter((r) => (r.rootCause || "").includes("fetch/Request/Response"));
const webOnlyList = results.filter((r) => r.status === "WebOnly");

const lines = [];
lines.push(`# Phase 13.4 — 100-Package Unmodified NPM Baseline Pilot & 120-Package Audit`);
lines.push(``);
lines.push(`> **Status**: Baseline Measurement Complete (\`commit ef26c6a\`, zero compiler edits made during measurement). **Phase 13.5 implementation is pending review of this report.**  `);
lines.push(`> **Host Scope**: Executed locally on **macOS \`arm64\`** (\`Next.js 16.5.1\`, \`React 19.3.1\`, \`TypeScript 7.0.2\`, \`Node v26.13.1\`). Windows, Linux, Android, and iOS Phase 13.4 re-runs have not been executed.`);
lines.push(``);
lines.push(`---`);
lines.push(``);
lines.push(`## 1. Methodology & Integrity Rules`);
lines.push(``);
lines.push(`1. Installed **100 additional unmodified NPM packages** (excluding the 20 packages from Phase 13.3) across **12 agreed categories** using \`npm install --save-exact --legacy-peer-deps\` with preserved \`package.json\` and \`package-lock.json\`.`);
lines.push(`2. Froze \`crates/pingnative-compiler\` and \`crates/pingnative-runtime\` at **\`ef26c6a\`** — **zero** package-specific adapters, replacement packages, source modifications, or compiler fixes were applied during measurement.`);
lines.push(`3. Evaluated each package across four independent gates:`);
lines.push(`   - **Dependency Resolution (\`pingnative deps check\`)**: Static lockfile/import/DOM/Proxy classification.`);
lines.push(`   - **TypeScript Validation (\`tsc --noEmit\`)**: Real TypeScript typecheck on the package usage harness.`);
lines.push(`   - **AOT Compilation (\`pingnative_compiler::compile_project\`)**: Real TSX -> IR -> JS AOT -> Rust lowering inside \`aot_worker\` (with an 8s per-package process timeout to catch crashes/hangs).`);
lines.push(`   - **Native Runtime vs Live \`node\` Parity**: Rendered output from compiled/interpreted native IR compared strictly against live \`node\` output on the identical expression.`);
lines.push(`4. **Compilation alone is never treated as runtime compatibility**: a package that compiled cleanly in \`js_aot.rs\` yet returned empty string \`""\`, \`"0"\`, \`"object"\`, or an incorrect value vs \`node\` is classified **\`Partial\`**, not \`Supported\`.`);
lines.push(``);
lines.push(`---`);
lines.push(``);
lines.push(`## 2. Executive Summary: Phase 13.4 (\`100\`) & Combined (\`120\`) Metrics`);
lines.push(``);
lines.push(`### Phase 13.4 Honest Runtime Classification (\`n = ${p4.total}\`)`);
lines.push(``);
lines.push(`| Metric | Count / Ratio | Notes |`);
lines.push(`|---|---:|---|`);
lines.push(`| **Supported (Verified Runtime Match / Adapter)** | **${p4.statusCounts.Supported} / ${p4.total} (${((p4.statusCounts.Supported / p4.total) * 100).toFixed(1)}%)** | \`lucide-react\`, \`react-icons\` via Existing SVG Extractor |`);
lines.push(`| **Partial (Compiles Clean, Runtime/Hook/Fetch Gap)** | **${p4.statusCounts.Partial} / ${p4.total} (${((p4.statusCounts.Partial / p4.total) * 100).toFixed(1)}%)** | \`29\` JS output mismatches vs \`node\`, \`3\` unbridged React hook wrappers, \`2\` \`typeof\`-only HTTP \`fetch\` clients |`);
lines.push(`| **WebOnly (Browser DOM / Canvas / Portal / Observers)** | **${p4.statusCounts.WebOnly} / ${p4.total} (${((p4.statusCounts.WebOnly / p4.total) * 100).toFixed(1)}%)** | Explicitly requires DOM, Canvas, KeyboardEvent, Portal, or Web Animation APIs |`);
lines.push(`| **ServerOnly** | **${p4.statusCounts.ServerOnly} / ${p4.total} (0.0%)** | Targeted client-side NPM categories |`);
lines.push(`| **Unsupported (Compile Error / Crash / \`Proxy\`)** | **${p4.statusCounts.Unsupported} / ${p4.total} (${((p4.statusCounts.Unsupported / p4.total) * 100).toFixed(1)}%)** | \`33\` \`PING-E1000\`/\`E1006\`/\`E1301\` diagnostics + \`1\` stack overflow (\`semver\`); note \`@headlessui/react\` (\`WebOnly\`) also hit a stack overflow (\`2\` total across \`45\` compile failures) |`);
lines.push(`| **TypeScript Valid (\`tsc --noEmit\`)** | **${p4.tsValidCount} / ${p4.total} (99.0%)** | Only \`rambda\` failed TS check (\`addProp\` type signature) |`);
lines.push(`| **AOT Compilation Succeeded** | **${p4.aotCompileOkCount} / ${p4.total} (55.0%)** | Compile pass rate (**55.0%**) far exceeds verified runtime parity (**2.0%**) |`);
lines.push(`| **Direct AOT Success Rate** | **${p4.directAot.runtimeSupported} / ${p4.directAot.candidates} (${p4.directAot.successPctOfCandidates.toFixed(1)}%)** | \`${p4.directAot.compiledClean}\` of \`${p4.directAot.candidates}\` Direct-AOT candidates compiled clean, \`0\` matched \`node\` end-to-end (\`${p4.directAot.successPctOfAll100.toFixed(1)}%\` of all 100) |`);
lines.push(`| **Existing Adapter Success Rate** | **${p4.existingAdapters.supported} / ${p4.existingAdapters.total} (${p4.existingAdapters.successPct.toFixed(1)}%)** | Both \`lucide-react\` and \`react-icons\` extracted real SVGs from \`node_modules\` |`);
lines.push(`| **\`pingnative deps check\` Classification (all 107 installed / 100 pilot)** | \`aot-compatible: ${depsCheckDoc.summary.aotCompatible}\`, \`native-adapter: ${depsCheckDoc.summary.nativeAdapter}\`, \`web-only: ${depsCheckDoc.summary.webOnly}\`, \`unsupported: ${depsCheckDoc.summary.unsupported}\` | Pilot subset (100): \`64 aot-compatible\`, \`24 web-only\`, \`10 unsupported\`, \`2 native-adapter\` (\`multiVersionPackages: ${depsCheckDoc.multiVersionPackages.length}\`) |`);
lines.push(``);
lines.push(`### Combined 120-Package Report (\`${p3.total}\` Phase 13.3 + \`${p4.total}\` Phase 13.4)`);
lines.push(``);
lines.push(`| Combined Classification (\`n = ${c120.total}\`) | Phase 13.3 (\`20\`) | Phase 13.4 (\`100\`) | Combined (\`120\`) | Share |`);
lines.push(`|---|---:|---:|---:|---:|`);
lines.push(`| **Supported** | ${p3.Supported} | ${p4.statusCounts.Supported} | **${c120.Supported}** | **${c120.overallSupportedPct}%** |`);
lines.push(`| **Partial** | ${p3.Partial} | ${p4.statusCounts.Partial} | **${c120.Partial}** | **${((c120.Partial / c120.total) * 100).toFixed(1)}%** |`);
lines.push(`| **WebOnly** | ${p3.WebOnly} | ${p4.statusCounts.WebOnly} | **${c120.WebOnly}** | **${((c120.WebOnly / c120.total) * 100).toFixed(1)}%** |`);
lines.push(`| **ServerOnly** | 0 | ${p4.statusCounts.ServerOnly} | **${c120.ServerOnly}** | **0.0%** |`);
lines.push(`| **Unsupported** | ${p3.Unsupported} | ${p4.statusCounts.Unsupported} | **${c120.Unsupported}** | **${((c120.Unsupported / c120.total) * 100).toFixed(1)}%** |`);
lines.push(`| **Direct AOT Success (% of Candidates)** | ${p3.directAotSupported} / ${p3.directAotCandidates} (50.0%) | ${p4.directAot.runtimeSupported} / ${p4.directAot.candidates} (0.0%) | **${c120.directAotSupported} / ${c120.directAotCandidates}** | **${c120.directAotSuccessPctOfCandidates}%** (\`${c120.directAotSuccessPctOf120}%\` of 120) |`);
lines.push(`| **Existing Adapter Success** | ${p3.existingAdapterSupported} / ${p3.existingAdapterTotal} (100.0%) | ${p4.existingAdapters.supported} / ${p4.existingAdapters.total} (100.0%) | **${c120.existingAdapterSupported} / ${c120.existingAdapterTotal}** | **${c120.existingAdapterSuccessPct}%** |`);
lines.push(``);
lines.push(`---`);
lines.push(``);
lines.push(`## 3. Category Breakdown (Phase 13.4 — 100 Packages)`);
lines.push(``);
lines.push(`| Category | Total | Supported | Partial | WebOnly | Unsupported | AOT Compiled | TS Valid |`);
lines.push(`|---|---:|---:|---:|---:|---:|---:|---:|`);
for (const [cat, st] of Object.entries(p4.byCategory)) {
  lines.push(`| ${cat} | ${st.total} | ${st.Supported} | ${st.Partial} | ${st.WebOnly} | ${st.Unsupported} | ${st.aotCompiled} | ${st.tsValid} |`);
}
lines.push(`| **Total** | **${p4.total}** | **${p4.statusCounts.Supported}** | **${p4.statusCounts.Partial}** | **${p4.statusCounts.WebOnly}** | **${p4.statusCounts.Unsupported}** | **${p4.aotCompileOkCount}** | **${p4.tsValidCount}** |`);
lines.push(``);
lines.push(`---`);
lines.push(``);
lines.push(`## 4. Failure Classification & Empirical Root Causes`);
lines.push(``);
lines.push(`Every failure observed in the 100-package unmodified run falls into **five concrete technical clusters** rather than package-specific edge quirks:`);
lines.push(``);
lines.push(`1. **Recursive Stack Overflow Crashes in \`js_aot.rs\` (\`${stackCrash.length}\` packages)**:`);
lines.push(`   - Packages: ${stackCrash.map((r) => `\`${r.package}\``).join(", ")}.`);
lines.push(`   - Deeply cyclic ESM/CJS re-export graphs or nested AST chains exceed the OS main-thread stack during recursive compilation.`);
lines.push(`2. **TSX / Component Parser Syntax Coverage Gaps (\`${syntaxErr.length}\` compile failures in \`parser.rs\`)**:`);
lines.push(`   - \`const [x] = ...\` single-element array destructuring (\`PING-E1000: Expected token Comma\`): \`use-immer\`, \`ahooks\`, \`use-debounce\`, \`@uidotdev/usehooks\`, \`use-local-storage-state\`, \`@conform-to/react\` (6 packages).`);
lines.push(`   - Component-body statement & hook destructuring (\`PING-E1006: Unsupported statement Equal/RParen/Comma/useHotkeys inside component body\`): \`swr\`, \`usehooks-ts\`, \`react-intersection-observer\`, \`react-i18next\`, \`valtio\`, \`immer\`, \`valibot\`, \`joi\`, \`superstruct\`, \`react-hotkeys-hook\` (10 packages).`);
lines.push(`   - TypeScript casts (\`as any\`), multi-line/complex expressions, and export header constraints (\`PING-E1000\` \`Expected token RParen\`/\`RBrace\`/\`Expected expression\`/\`Expected export default\`): \`rambda\`, \`tailwind-merge\`, \`deepmerge\`, \`chrono-node\`, \`spacetime\`, \`arktype\`, \`papaparse\`, \`d3-array\` (8 packages).`);
lines.push(`3. **UMD / CJS / Barrel Module Binding Misses (\`${missingIdent.length}\` \`Unknown identifier\` errors)**:`);
lines.push(`   - Compiler emits \`Unknown identifier <name> in expression\` when an imported ESM/CJS wrapper uses default/UMD factory exports, destructured multi-exports, or Node globals not pre-registered at component module scope: ${missingIdent.map((r) => `\`${r.package}\``).join(", ")}.`);
lines.push(`4. **Pure-JS AOT Runtime Semantics Divergence (\`${jsEvalMismatch.length}\` \`Partial\` packages passing compilation)**:`);
lines.push(`   - Inspected compiled bundles (\`clsx\`, \`mitt\`, etc.) directly expose the core causes: assignment expressions embedded inside logical/conditional/object expressions (\`(e=arguments[f])&&...\`), \`for...in\` property iteration, closure \`Map\`/object mutation across returned arrow methods, \`RegExp.exec\` match groups (\`ms\`, \`query-string\`, \`dotenv\`, \`intl-messageformat\`), and CommonJS/class prototype method dispatch returning \`""\`, \`"0"\`, or \`"object"\` instead of the \`node\` result.`);
lines.push(`   - Packages affected (\`${jsEvalMismatch.length}\`): ${jsEvalMismatch.map((r) => `\`${r.package}\``).join(", ")}.`);
lines.push(`5. **Browser Web APIs, \`Proxy\`, and Unbridged External React Hooks (\`${webOnlyList.length}\` WebOnly + \`${extReactHooks.length + fetchRuntime.length + proxyErr.length}\` non-Supported)**:`);
lines.push(`   - **\`WebOnly\` (\`${webOnlyList.length}\`)**: DOM layout/observers, browser animation/RAF, portals/modals, toast containers, and Canvas/SVG chart renderers (${webOnlyList.map((r) => `\`${r.package}\``).join(", ")}). Note: \`@headlessui/react\` (\`web-only\`) also hit a Rust stack overflow during \`aot_worker\` compile.`);
lines.push(`   - **Runtime \`new Proxy()\` (\`${proxyErr.length}\`)**: \`mobx\` rejected with \`PING-E1301\` (alongside \`@reduxjs/toolkit\` from Phase 13.3; note \`es-toolkit\`, \`radash\`, \`valtio\`, \`immer\` were also flagged for Proxy hazards by \`deps check\`).`);
lines.push(`   - **Fetch/Streaming (\`${fetchRuntime.length}\`)**: \`ofetch\`, \`wretch\` (\`typeof\` passes, actual \`fetch\`/\`Request\`/\`Response\` streaming unbridged).`);
lines.push(`   - **External JS React Hooks (\`${extReactHooks.length}\` pure-JS Partial)**: \`react-error-boundary\`, \`react-final-form\`, \`react-intl\` call React hooks inside \`node_modules\` JS that are not lowered into \`ComponentIr\` \`StateStore\` slots.`);
lines.push(``);
lines.push(`---`);
lines.push(``);
lines.push(`## 5. Prioritized Phase 13.5 Core Compiler Improvement Plan (Pending Review)`);
lines.push(``);
lines.push(`> **Important**: Phase 13.5 implementation has **not** started. The priorities below address the systematic engine failures measured in this baseline without adding single-package hacks.`);
lines.push(``);
lines.push(`| Priority | Target Module(s) | Systematic Compiler / Runtime Upgrade | Expected Impact on Failing Clusters |`);
lines.push(`|---|---|---|---|`);
lines.push(`| **P0-1** | \`js_aot.rs\` (Safety) | Replace unbounded recursion in module/AST compilation & evaluation with visited-module cycle guards and explicit depth/budget limits (no OS stack overflow crashes). | Eliminates crashes on \`semver\`, \`@headlessui/react\`, and cyclic graphs. |`);
lines.push(`| **P0-2** | \`parser.rs\` (TSX/TS Syntax) | Support single-element array destructuring \`const [x] = ...\`, arbitrary hook/call destructuring statements inside component bodies, and TypeScript \`as Type\` / \`satisfies\` / multi-line call parsing. | Fixes **${syntaxErr.length}** TSX compile rejections across hooks, forms, state, and utility libs. |`);
lines.push(`| **P0-3** | \`js_aot.rs\` + \`resolver.rs\` (Module Bindings) | Complete ESM \`export * from\` barrel tracing, CommonJS \`module.exports = fn\` / UMD wrapper extraction, and named/default binding resolution. | Resolves **${missingIdent.length}** \`Unknown identifier\` errors (\`dayjs\`, \`luxon\`, \`nanoid\`, \`classnames\`, \`qs\`, \`js-yaml\`, \`cheerio\`, etc.). |`);
lines.push(`| **P0-4** | \`js_aot.rs\` + \`interpreter.rs\` + \`web_apis.rs\` (JS Semantics) | Add assignment-expression evaluation inside \`&&\`/\`||\`/ternary/call args, \`for...in\`, mutable captured \`Map\`/\`Set\`/object cells across sibling closures, full \`RegExp.exec\` match array + capture groups, and complete \`Array\`/\`String\`/\`Object\`/\`JSON\` prototype helpers. | Directly addresses the **${jsEvalMismatch.length}** pure-JS \`Partial\` runtime mismatches (\`remeda\`, \`es-toolkit\`, \`clsx\`, \`ms\`, \`mitt\`, \`jotai\`, \`redux\`, \`xstate\`, \`ajv\`, \`d3-*\`, etc.). |`);
lines.push(`| **P1-1** | \`js_aot.rs\` + \`web_apis.rs\` (Node Core Builtins) | Wire pure-Rust builtin shims for \`Buffer\`, \`path\`, \`events\`, and readable/writable stream primitives (\`PING-E1306\` boundary respected for fs/child_process/secrets). | Enables \`events\`, \`buffer\`, \`path-browserify\`, \`readable-stream\`, and downstream parsers (\`gray-matter\`, \`csv-parse\`). |`);
lines.push(`| **P1-2** | \`crates/pingnative-compiler\` (External React Hooks) | Lower standard \`react\` hook calls (\`useState\`, \`useRef\`, \`useEffect\`, \`useMemo\`, \`useCallback\`, \`useContext\`) inside imported \`node_modules\` hook modules onto \`StateStore\` slots. | Unlocks \`use-debounce\`, \`use-immer\`, \`react-final-form\`, \`react-intl\`, \`@tanstack/react-table\` \`useTable()\`, and React hook libraries. |`);
lines.push(`| **P1-3** | \`web_apis.rs\` + \`crates/pingnative-runtime\` (Fetch Standard) | Bridge standard Web \`fetch\`, \`Request\`, \`Response\`, \`Headers\`, and \`AbortController\` onto native HTTP transport (\`NSURLSession\` / WinHTTP / OpenSSL). | Upgrades \`ky\`, \`ofetch\`, \`wretch\`, and standard REST SDKs beyond \`typeof\`-only checks. |`);
lines.push(`| **P2** | \`.github/workflows/ci.yml\` + Cross-Platform Parity | Re-run Phase 13.3 + Phase 13.4 test suites across Windows, Linux, Android Emulator, and iOS Simulator after P0/P1 fixes land; evaluate constrained static \`Proxy\` patterns or document permanent \`PING-E1301\` exclusion. | Establishes six-platform parity instead of macOS-only baseline telemetry. |`);
lines.push(``);
lines.push(`---`);
lines.push(``);
lines.push(`## 6. Complete 100-Package Baseline Compatibility Matrix`);
lines.push(``);
lines.push(`> Abbreviations in columns: \`DC\` = \`pingnative deps check\` class (\`aot\` = \`aot-compatible\`, \`adapter\` = \`native-adapter\`, \`web\` = \`web-only\`, \`unsup\` = \`unsupported\`); \`TS\` = \`tsc --noEmit\`; \`AOT\` = \`compile_project\` status + compiled JS fn count + ms.`);
lines.push(``);
lines.push(`| # | Package (\`pinned\`) | Category | DC | TS | AOT Compile | Native Output | Reference (\`node\`) | Exec Path | Status | Observed Root Cause / Notes |`);
lines.push(`|---:|---|---|---|---|---|---|---|---|---|---|`);

const shortDc = (c) =>
  c === "aot-compatible" ? "aot" : c === "native-adapter" ? "adapter" : c === "web-only" ? "web" : "unsup";

for (const r of results) {
  const pkg = `\`${r.package}@${r.version}\``;
  const ts = r.tsValid ? "Pass" : "Fail";
  const aot = r.aotOk ? `Pass (${r.jsFns} fns, ${r.compileMs}ms)` : "Fail";
  const nat = r.aotOk ? (r.svgCount > 0 ? `\`SVG×${r.svgCount}\`` : `\`${clip(r.nativeRendered, 26)}\``) : "—";
  const ref = r.refOk ? `\`${clip(r.refOutput, 26)}\`` : `Fail (\`${clip(r.refOutput, 20)}\`)`;
  const rc = esc(r.rootCause || "Matched runtime behavior");
  lines.push(
    `| ${r.index} | ${pkg} | ${r.category} | ${shortDc(r.depsCheckClass)} | ${ts} | ${aot} | ${nat} | ${ref} | ${r.executionPath} | **${r.status}** | ${rc} |`
  );
}

lines.push(``);
lines.push(`---`);
lines.push(``);
lines.push(`## 7. Reproducibility & Saved Artifacts`);
lines.push(``);
lines.push(`All inputs, lockfiles, native AOT harness sources, and raw JSON telemetry are preserved in [benchmarks/phase13_4/](../benchmarks/phase13_4/):`);
lines.push(`- [benchmarks/phase13_4/package.json](../benchmarks/phase13_4/package.json) & [benchmarks/phase13_4/package-lock.json](../benchmarks/phase13_4/package-lock.json) — exact pinned dependency versions for all 100 pilot packages + runtime dependencies.`);
lines.push(`- [benchmarks/phase13_4/deps_check.json](../benchmarks/phase13_4/deps_check.json) — raw \`pingnative deps check --json\` classification dump.`);
lines.push(`- [benchmarks/phase13_4/aot_worker/](../benchmarks/phase13_4/aot_worker/src/main.rs) — standalone Rust harness calling unmodified \`pingnative_compiler::compile_project\` + \`Interpreter\` against commit \`ef26c6a\`.`);
lines.push(`- [benchmarks/phase13_4/run_baseline.mjs](../benchmarks/phase13_4/run_baseline.mjs) — automated \`tsc\`, \`node\`, and \`aot_worker\` differential evaluation runner.`);
lines.push(`- [benchmarks/phase13_4/phase13_4_results.json](../benchmarks/phase13_4/phase13_4_results.json) & [benchmarks/phase13_4/phase13_4_summary.json](../benchmarks/phase13_4/phase13_4_summary.json) — full raw dataset and summary statistics from which this report was generated.`);
lines.push(``);

const outPath = path.join(repoRoot, "docs", "PHASE_13_4_BASELINE_REPORT.md");
fs.writeFileSync(outPath, lines.join("\n"));
console.log(`Generated ${outPath} (${lines.length} lines, ${results.length} package rows).`);
