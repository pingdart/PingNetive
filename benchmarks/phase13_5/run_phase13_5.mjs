import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { spawnSync } from "node:child_process";

const args = process.argv.slice(2);
const stageIdx = args.indexOf("--stage");
const STAGE = stageIdx >= 0 && args[stageIdx + 1] ? args[stageIdx + 1] : "current";

const DIR = path.dirname(new URL(import.meta.url).pathname);
const REPO_ROOT = path.resolve(DIR, "../..");
const WORKER = path.join(DIR, "aot_worker", "target", "release", "aot-worker-135");
const P133_ROOT = "/private/tmp/pn_phase13_3";
const P134_ROOT = "/private/tmp/pn_phase13_4";
const UNSEEN_ROOT = "/private/tmp/pn_phase13_5_unseen";

if (!fs.existsSync(WORKER)) {
  throw new Error(`Missing release worker ${WORKER}. Build it with: cargo build --release --manifest-path benchmarks/phase13_5/aot_worker/Cargo.toml`);
}

// 1. Load exact Phase 13.4 CASES array from run_baseline.mjs without modifying it
const p134Src = fs.readFileSync(path.join(REPO_ROOT, "benchmarks/phase13_4/run_baseline.mjs"), "utf8");
const mCases = p134Src.match(/const CASES = (\[[\s\S]*?\n\]);/);
if (!mCases) throw new Error("Could not extract CASES from run_baseline.mjs");
const P134_CASES = vm.runInNewContext(mCases[1], { ROOT: P134_ROOT });
const P134_DEPS_CHECK = JSON.parse(fs.readFileSync(path.join(REPO_ROOT, "benchmarks/phase13_4/deps_check.json"), "utf8"));
const P134_PKG_JSON = JSON.parse(fs.readFileSync(path.join(REPO_ROOT, "benchmarks/phase13_4/package.json"), "utf8"));
const p134DepsByPkg = new Map((P134_DEPS_CHECK.packages || []).map((e) => [e.name, e]));

// 2. Exact Phase 13.3 20 packages (preserving original unmodified page.tsx files)
const P133_PKG_JSON = JSON.parse(fs.readFileSync(path.join(P133_ROOT, "package.json"), "utf8"));
const P133_CASES = [
  { pkg: "lodash", category: "JS Utilities", mode: "adapter", expected: "helloWorld:2", execPath: "Existing Adapter" },
  { pkg: "date-fns", category: "Date & Time", mode: "node", node: `import { addDays, differenceInDays } from "date-fns"; const d1 = new Date("2026-01-01T00:00:00Z"); const d2 = addDays(d1, 5); console.log(String(differenceInDays(d2, d1)));`, execPath: "Direct AOT" },
  { pkg: "uuid", category: "JS Utilities", mode: "uuid", expectedRegex: /^[0-9a-f-]{36}:true$/, execPath: "Direct AOT" },
  { pkg: "axios", category: "Networking & HTTP", mode: "adapter", expected: "function", execPath: "Existing Adapter" },
  { pkg: "ky", category: "Networking & HTTP", mode: "fetch", expected: "function", execPath: "Direct AOT" },
  { pkg: "socket.io-client", category: "Networking & HTTP", mode: "adapter", expected: "function", execPath: "Existing Adapter" },
  { pkg: "react-hook-form", category: "Forms & Validation", mode: "adapter", expected: "ok | ok", execPath: "Existing Adapter" },
  { pkg: "react-use", category: "React Hooks", mode: "webdom", execPath: "WebOnly" },
  { pkg: "zustand", category: "State Management", mode: "adapter", expected: "2", execPath: "Existing Adapter" },
  { pkg: "@reduxjs/toolkit", category: "State Management", mode: "proxy", execPath: "Unsupported" },
  { pkg: "framer-motion", category: "Animation", mode: "adapter", expected: "hi", execPath: "Existing Adapter" },
  { pkg: "@react-spring/web", category: "Animation", mode: "webdom", execPath: "WebOnly" },
  { pkg: "zod", category: "Forms & Validation", mode: "adapter", expected: "true", execPath: "Existing Adapter" },
  { pkg: "yup", category: "Forms & Validation", mode: "node", node: `import * as yup from "yup"; const S = yup.object({ name: yup.string().required() }); console.log(String(S.isValidSync({ name: "ok" })));`, execPath: "Direct AOT" },
  { pkg: "marked", category: "Data Processing & Parsing", mode: "node", node: `import { marked } from "marked"; console.log(String(marked.parse("# Hi")));`, execPath: "Direct AOT" },
  { pkg: "readable-stream", category: "Node.js APIs", mode: "node", node: `import { PassThrough } from "readable-stream"; console.log(typeof PassThrough);`, execPath: "Direct AOT" },
  { pkg: "eventemitter3", category: "Node.js APIs", mode: "node", node: `import EventEmitter from "eventemitter3"; const ee = new EventEmitter(); let x = 0; ee.on("inc", (n) => { x += n; }); ee.emit("inc", 3); console.log(String(x));`, execPath: "Direct AOT" },
  { pkg: "@radix-ui/react-dialog", category: "UI Components", mode: "webdom", execPath: "WebOnly" },
  { pkg: "react-select", category: "UI Components", mode: "webdom", execPath: "WebOnly" },
  { pkg: "@tanstack/react-table", category: "UI Components", mode: "node", node: `import { createColumnHelper, createCoreRowModel, useTable } from "@tanstack/react-table"; const h = createColumnHelper(); const col = h.accessor("firstName", { header: "First" }); console.log(typeof createColumnHelper + ":" + typeof createCoreRowModel + ":" + typeof useTable + ":" + col.accessorKey + ":" + col.header);`, execPath: "Direct AOT" },
];

// 3. 18 Previously Unseen Packages (independent generalization test set)
const UNSEEN_PKG_JSON = JSON.parse(fs.readFileSync(path.join(UNSEEN_ROOT, "package.json"), "utf8"));
const UNSEEN_CASES = [
  {
    pkg: "change-case", category: "JS Utilities", mode: "node",
    tsx: `import { camelCase, snakeCase } from "change-case";\nexport default function P() { return <p>{camelCase("hello world")}:{snakeCase("helloWorld")}</p>; }`,
    node: `import { camelCase, snakeCase } from "change-case"; console.log(camelCase("hello world") + ":" + snakeCase("helloWorld"));`
  },
  {
    pkg: "escape-string-regexp", category: "JS Utilities", mode: "node",
    tsx: `import escapeStringRegexp from "escape-string-regexp";\nexport default function P() { return <p>{escapeStringRegexp("a+b.c?")}</p>; }`,
    node: `import escapeStringRegexp from "escape-string-regexp"; console.log(escapeStringRegexp("a+b.c?"));`
  },
  {
    pkg: "tiny-invariant", category: "JS Utilities", mode: "node",
    tsx: `import invariant from "tiny-invariant";\nfunction run() { invariant(true, "bad"); return "ok"; }\nexport default function P() { return <p>{run()}</p>; }`,
    node: `import invariant from "tiny-invariant"; invariant(true, "bad"); console.log("ok");`
  },
  {
    pkg: "fast-deep-equal", category: "JS Utilities", mode: "node",
    tsx: `import equal from "fast-deep-equal";\nexport default function P() { return <p>{String(equal({ a: [1, 2] }, { a: [1, 2] }))}:{String(equal({ a: 1 }, { a: 2 }))}</p>; }`,
    node: `import equal from "fast-deep-equal"; console.log(String(equal({ a: [1, 2] }, { a: [1, 2] })) + ":" + String(equal({ a: 1 }, { a: 2 })));`
  },
  {
    pkg: "dlv", category: "JS Utilities", mode: "node",
    tsx: `import dlv from "dlv";\nexport default function P() { return <p>{String(dlv({ a: { b: { c: 42 } } }, "a.b.c", 0))}:{String(dlv({}, "x.y", 7))}</p>; }`,
    node: `import dlv from "dlv"; console.log(String(dlv({ a: { b: { c: 42 } } }, "a.b.c", 0)) + ":" + String(dlv({}, "x.y", 7)));`
  },
  {
    pkg: "dset", category: "JS Utilities", mode: "node",
    tsx: `import { dset } from "dset";\nfunction run() { const o: any = {}; dset(o, "a.b", 9); return o.a.b; }\nexport default function P() { return <p>{run()}</p>; }`,
    node: `import { dset } from "dset"; const o = {}; dset(o, "a.b", 9); console.log(String(o.a.b));`
  },
  {
    pkg: "just-clone", category: "JS Utilities", mode: "node",
    tsx: `import clone from "just-clone";\nfunction run() { const src = { a: { b: 5 } }; const cp = clone(src); cp.a.b = 99; return src.a.b + ":" + cp.a.b; }\nexport default function P() { return <p>{run()}</p>; }`,
    node: `import clone from "just-clone"; const src = { a: { b: 5 } }; const cp = clone(src); cp.a.b = 99; console.log(src.a.b + ":" + cp.a.b);`
  },
  {
    pkg: "picocolors", category: "Node.js APIs", mode: "node",
    tsx: `import pc from "picocolors";\nexport default function P() { return <p>{typeof pc.red}:{pc.red("hi").length > 2 ? "styled" : "raw"}</p>; }`,
    node: `import pc from "picocolors"; console.log(typeof pc.red + ":" + (pc.red("hi").length > 2 ? "styled" : "raw"));`
  },
  {
    pkg: "ufo", category: "Networking & HTTP", mode: "node",
    tsx: `import { joinURL, withQuery } from "ufo";\nexport default function P() { return <p>{withQuery(joinURL("https://example.com", "api", "users"), { page: 2 })}</p>; }`,
    node: `import { joinURL, withQuery } from "ufo"; console.log(withQuery(joinURL("https://example.com", "api", "users"), { page: 2 }));`
  },
  {
    pkg: "pathe", category: "Node.js APIs", mode: "node",
    tsx: `import { join, normalize } from "pathe";\nexport default function P() { return <p>{join("/a/b", "../c")}:{normalize("a//b/./c")}</p>; }`,
    node: `import { join, normalize } from "pathe"; console.log(join("/a/b", "../c") + ":" + normalize("a//b/./c"));`
  },
  {
    pkg: "destr", category: "Data Processing & Parsing", mode: "node",
    tsx: `import { destr } from "destr";\nexport default function P() { const v: any = destr("{\\"n\\":7}"); return <p>{v.n}:{String(destr("true"))}</p>; }`,
    node: `import { destr } from "destr"; const v = destr("{\\"n\\":7}"); console.log(v.n + ":" + String(destr("true")));`
  },
  {
    pkg: "scule", category: "JS Utilities", mode: "node",
    tsx: `import { camelCase, kebabCase } from "scule";\nexport default function P() { return <p>{camelCase("foo-bar")}:{kebabCase("fooBar")}</p>; }`,
    node: `import { camelCase, kebabCase } from "scule"; console.log(camelCase("foo-bar") + ":" + kebabCase("fooBar"));`
  },
  {
    pkg: "ohash", category: "Data Processing & Parsing", mode: "node",
    tsx: `import { hash } from "ohash";\nexport default function P() { const h = hash({ a: 1, b: 2 }); return <p>{h === hash({ b: 2, a: 1 }) ? "same" : "diff"}</p>; }`,
    node: `import { hash } from "ohash"; const h = hash({ a: 1, b: 2 }); console.log(h === hash({ b: 2, a: 1 }) ? "same" : "diff");`
  },
  {
    pkg: "kleur", category: "Node.js APIs", mode: "node",
    tsx: `import kleur from "kleur";\nexport default function P() { return <p>{typeof kleur.bold}:{kleur.bold("hi").includes("hi") ? "ok" : "no"}</p>; }`,
    node: `import kleur from "kleur"; console.log(typeof kleur.bold + ":" + (kleur.bold("hi").includes("hi") ? "ok" : "no"));`
  },
  {
    pkg: "ts-pattern", category: "JS Utilities", mode: "node",
    tsx: `import { match } from "ts-pattern";\nfunction run(x: any) { return match(x).with({ k: "a" }, () => "hit").otherwise(() => "miss"); }\nexport default function P() { return <p>{run({ k: "a" })}:{run({ k: "b" })}</p>; }`,
    node: `import { match } from "ts-pattern"; const run = (x) => match(x).with({ k: "a" }, () => "hit").otherwise(() => "miss"); console.log(run({ k: "a" }) + ":" + run({ k: "b" }));`
  },
  {
    pkg: "superjson", category: "Data Processing & Parsing", mode: "node",
    tsx: `import superjson from "superjson";\nfunction run() { const s = superjson.stringify({ d: new Date("2026-01-01T00:00:00Z") }); const p: any = superjson.parse(s); return p.d instanceof Date ? p.d.getUTCFullYear() : "no"; }\nexport default function P() { return <p>{run()}</p>; }`,
    node: `import superjson from "superjson"; const s = superjson.stringify({ d: new Date("2026-01-01T00:00:00Z") }); const p = superjson.parse(s); console.log(String(p.d instanceof Date ? p.d.getUTCFullYear() : "no"));`
  },
  {
    pkg: "tinycolor2", category: "UI Components", mode: "node",
    tsx: `import tinycolor from "tinycolor2";\nexport default function P() { return <p>{tinycolor("#ff0000").toRgbString()}:{String(tinycolor("#ff0000").isDark())}</p>; }`,
    node: `import tinycolor from "tinycolor2"; console.log(tinycolor("#ff0000").toRgbString() + ":" + String(tinycolor("#ff0000").isDark()));`
  },
  {
    pkg: "defu", category: "JS Utilities", mode: "node",
    tsx: `import { defu } from "defu";\nexport default function P() { const m: any = defu({ a: 1 }, { a: 2, b: 3 }); return <p>{m.a}:{m.b}</p>; }`,
    node: `import { defu } from "defu"; const m = defu({ a: 1 }, { a: 2, b: 3 }); console.log(m.a + ":" + m.b);`
  }
];

function runWorker(pageFile) {
  const wr = spawnSync(WORKER, [pageFile], { cwd: path.dirname(pageFile), encoding: "utf8", timeout: 8000 });
  if (wr.error && wr.error.code === "ETIMEDOUT") {
    return { ok: false, crashed: false, timedOut: true, compileMs: 8000, errorCode: "TIMEOUT", errorMsg: "AOT compile timed out (>8s)" };
  }
  if (wr.status !== 0 && !wr.stdout) {
    return { ok: false, crashed: true, timedOut: false, compileMs: 0, errorCode: "CRASH", errorMsg: ((wr.stderr || wr.error?.message || "worker crash") + "").slice(0, 180) };
  }
  try {
    const parsed = JSON.parse((wr.stdout || "").trim().split("\n").pop());
    return { ...parsed, crashed: false, timedOut: false };
  } catch {
    return { ok: false, crashed: true, timedOut: false, compileMs: 0, errorCode: "PARSE_JSON", errorMsg: (wr.stdout || "").slice(0, 140) };
  }
}

function runNode(refFile, cwd) {
  const nr = spawnSync(process.execPath, [refFile], { cwd, encoding: "utf8", timeout: 5000 });
  if (nr.status === 0) return { ok: true, out: (nr.stdout || "").trim() };
  return { ok: false, out: "NODE_ERR: " + ((nr.stderr || "").split("\n")[0] || "").slice(0, 120) };
}

// Write unseen TSX + ref files and run tsc on them
const unseenDir = path.join(UNSEEN_ROOT, "app", "cases");
fs.mkdirSync(unseenDir, { recursive: true });
fs.writeFileSync(path.join(UNSEEN_ROOT, "tsconfig.json"), JSON.stringify({
  compilerOptions: {
    target: "ES2022", lib: ["dom", "es2022"], allowJs: true, skipLibCheck: true, strict: false,
    noEmit: true, module: "esnext", moduleResolution: "bundler", resolveJsonModule: true,
    isolatedModules: true, jsx: "react-jsx"
  },
  include: ["app/cases/**/*.tsx"]
}, null, 2));

for (const c of UNSEEN_CASES) {
  const safe = c.pkg.replace(/[/@]/g, "_");
  const d = path.join(unseenDir, safe);
  fs.mkdirSync(d, { recursive: true });
  c.pageFile = path.join(d, "page.tsx");
  c.refFile = path.join(d, "ref.mjs");
  fs.writeFileSync(c.pageFile, c.tsx + "\n");
  fs.writeFileSync(c.refFile, c.node + "\n");
}
const tscUnseen = spawnSync(path.join(UNSEEN_ROOT, "node_modules/.bin/tsc"), ["--noEmit", "--pretty", "false", "-p", path.join(UNSEEN_ROOT, "tsconfig.json")], {
  cwd: UNSEEN_ROOT, encoding: "utf8", timeout: 30000
});
const unseenTsErrs = new Map();
for (const line of ((tscUnseen.stdout || "") + "\n" + (tscUnseen.stderr || "")).split("\n")) {
  const m = line.match(/^app\/cases\/([^\/]+)\/page\.tsx\(\d+,\d+\):\s+error\s+(TS\d+:\s+.*)$/);
  if (m) {
    const hit = UNSEEN_CASES.find((c) => c.pkg.replace(/[/@]/g, "_") === m[1]);
    if (hit) unseenTsErrs.set(hit.pkg, (unseenTsErrs.get(hit.pkg) || []).concat([m[2].slice(0, 140)]));
  }
}

// Run tsc on Phase 13.4 once
const tsc134 = spawnSync(path.join(P134_ROOT, "node_modules/.bin/tsc"), ["--noEmit", "--pretty", "false", "-p", path.join(P134_ROOT, "tsconfig.json")], {
  cwd: P134_ROOT, encoding: "utf8", timeout: 30000
});
const p134TsErrs = new Map();
for (const line of ((tsc134.stdout || "") + "\n" + (tsc134.stderr || "")).split("\n")) {
  const m = line.match(/^app\/cases\/([^\/]+)\/page\.tsx\(\d+,\d+\):\s+error\s+(TS\d+:\s+.*)$/);
  if (m) {
    const hit = P134_CASES.find((c) => c.pkg.replace(/[/@]/g, "_") === m[1]);
    if (hit) p134TsErrs.set(hit.pkg, (p134TsErrs.get(hit.pkg) || []).concat([m[2].slice(0, 140)]));
  }
}

function evalSuite(suiteName, cases) {
  const out = [];
  for (let i = 0; i < cases.length; i++) {
    const c = cases[i];
    const safe = c.pkg.replace(/[/@]/g, "_");
    let pageFile, refFile, cwd, tsPass = true, tsErrs = [], depsInfo = { class: "aot-compatible", adapter: "none", hazards: [] };

    if (suiteName === "phase133") {
      pageFile = path.join(P133_ROOT, "app", safe, "page.tsx");
      refFile = path.join(P133_ROOT, "app", safe, "ref.mjs");
      cwd = P133_ROOT;
      if (c.node) fs.writeFileSync(refFile, c.node + "\n");
    } else if (suiteName === "phase134") {
      pageFile = path.join(P134_ROOT, "app", "cases", safe, "page.tsx");
      refFile = path.join(P134_ROOT, "app", "cases", safe, "ref.mjs");
      cwd = P134_ROOT;
      tsErrs = p134TsErrs.get(c.pkg) || [];
      tsPass = tsErrs.length === 0;
      depsInfo = p134DepsByPkg.get(c.pkg) || { class: "unknown", adapter: "none", hazards: [] };
    } else {
      pageFile = c.pageFile;
      refFile = c.refFile;
      cwd = UNSEEN_ROOT;
      tsErrs = unseenTsErrs.get(c.pkg) || [];
      tsPass = tsErrs.length === 0;
    }

    let refOk = false, refOut = "";
    if (c.node && fs.existsSync(refFile)) {
      const nr = runNode(refFile, cwd);
      refOk = nr.ok;
      refOut = nr.out;
    } else if (c.expected) {
      refOk = true;
      refOut = c.expected;
    }

    const aot = runWorker(pageFile);
    const nativeRendered = (aot.texts || []).join(" | ");

    let executionPath = c.execPath || "Direct AOT";
    if (suiteName === "phase134") {
      if (depsInfo.adapter && depsInfo.adapter !== "none" && depsInfo.class === "native-adapter") executionPath = "Existing Adapter";
      else if (c.mode === "svg_adapter" || c.pkg === "lucide-react" || c.pkg === "react-icons") executionPath = "Existing Adapter";
      else if (depsInfo.class === "web-only" || c.mode === "webdom") executionPath = "WebOnly";
      else if (depsInfo.class === "unsupported") executionPath = "Unsupported";
    }

    let status = "Unsupported";
    let rootCause = "";
    if (!aot.ok) {
      status = (c.mode === "webdom" || depsInfo.class === "web-only") ? "WebOnly" : "Unsupported";
      rootCause = `${aot.errorCode}: ${aot.errorMsg}`;
    } else if (c.mode === "svg_adapter") {
      status = aot.svgCount >= 1 ? "Supported" : "Partial";
      rootCause = aot.svgCount >= 1 ? "" : "Compiled without SVG";
    } else if (c.mode === "uuid") {
      status = c.expectedRegex.test(nativeRendered) ? "Supported" : "Partial";
      rootCause = status === "Supported" ? "" : `UUID mismatch: ${nativeRendered}`;
    } else if (c.mode === "adapter") {
      status = nativeRendered === c.expected ? "Supported" : "Partial";
      rootCause = status === "Supported" ? "" : `Adapter mismatch: ${JSON.stringify(nativeRendered)} vs ${JSON.stringify(c.expected)}`;
    } else if (c.mode === "webdom" || depsInfo.class === "web-only") {
      status = "WebOnly";
      rootCause = "Browser DOM/Canvas/RAF/Portal runtime required";
    } else if (c.mode === "hook") {
      status = "Partial";
      rootCause = "External React hook in node_modules JS not lowered";
    } else if (c.mode === "fetch") {
      status = "Partial";
      rootCause = "typeof-only fetch client; HTTP transport bridge incomplete";
    } else if (c.mode === "proxy") {
      status = "Unsupported";
      rootCause = "Runtime Proxy meta-programming unsupported";
    } else {
      // Pure JS/TS/Direct AOT or node parity test
      if (refOk && nativeRendered === refOut && nativeRendered.length > 0 && tsPass) {
        status = "Supported";
      } else if (refOk && nativeRendered === refOut && !tsPass) {
        status = "Partial";
        rootCause = `TS error: ${tsErrs[0]}`;
      } else {
        status = "Partial";
        rootCause = `Runtime output mismatch: native=${JSON.stringify(nativeRendered)} vs node=${JSON.stringify(refOut)}`;
      }
    }

    out.push({
      suite: suiteName,
      package: c.pkg,
      version: (suiteName === "phase133" ? P133_PKG_JSON.dependencies[c.pkg] : suiteName === "phase134" ? P134_PKG_JSON.dependencies[c.pkg] : UNSEEN_PKG_JSON.dependencies[c.pkg]) || "?",
      category: c.category,
      executionPath,
      tsValid: tsPass,
      aotOk: !!aot.ok,
      crashed: !!aot.crashed,
      timedOut: !!aot.timedOut,
      compileMs: aot.compileMs || 0,
      jsFns: aot.jsFns || 0,
      nativeRendered,
      refOutput: refOut,
      status,
      rootCause
    });
  }
  return out;
}

function summarize(rows) {
  const counts = { Supported: 0, Partial: 0, WebOnly: 0, ServerOnly: 0, Unsupported: 0 };
  let aotOk = 0, crashed = 0, timedOut = 0, tsValid = 0, totalMs = 0, maxMs = 0;
  let directCand = 0, directSupp = 0, adapterTot = 0, adapterSupp = 0;
  for (const r of rows) {
    counts[r.status] = (counts[r.status] || 0) + 1;
    if (r.aotOk) aotOk++;
    if (r.crashed) crashed++;
    if (r.timedOut) timedOut++;
    if (r.tsValid) tsValid++;
    totalMs += r.compileMs;
    if (r.compileMs > maxMs) maxMs = r.compileMs;
    if (r.executionPath === "Direct AOT") {
      directCand++;
      if (r.status === "Supported") directSupp++;
    } else if (r.executionPath === "Existing Adapter") {
      adapterTot++;
      if (r.status === "Supported") adapterSupp++;
    }
  }
  return {
    total: rows.length,
    counts,
    aotOk,
    crashed,
    timedOut,
    tsValid,
    meanCompileMs: +(totalMs / Math.max(1, rows.length)).toFixed(2),
    maxCompileMs: +maxMs.toFixed(2),
    directCand,
    directSupp,
    directPct: directCand ? +((directSupp / directCand) * 100).toFixed(1) : 0,
    adapterTot,
    adapterSupp,
    supportedPct: +((counts.Supported / Math.max(1, rows.length)) * 100).toFixed(1)
  };
}

console.log(`Evaluating stage=${STAGE}...`);
const r133 = evalSuite("phase133", P133_CASES);
const r134 = evalSuite("phase134", P134_CASES);
const rUnseen = evalSuite("unseen", UNSEEN_CASES);
const r120 = [...r133, ...r134];

const report = {
  stage: STAGE,
  generatedAt: new Date().toISOString(),
  summary: {
    phase133: summarize(r133),
    phase134: summarize(r134),
    combined120: summarize(r120),
    unseen18: summarize(rUnseen)
  },
  results120: r120,
  resultsUnseen: rUnseen
};

const outPath = path.join(DIR, `results_${STAGE}.json`);
fs.writeFileSync(outPath, JSON.stringify(report, null, 2));
console.log(`=== SUMMARY (${STAGE}) ===`);
console.log("Combined 120:", report.summary.combined120);
console.log("Phase 13.4 (100):", report.summary.phase134);
console.log("Unseen (18):", report.summary.unseen18);

const baselinePath = path.join(DIR, "results_baseline.json");
if (STAGE !== "baseline" && fs.existsSync(baselinePath)) {
  const base = JSON.parse(fs.readFileSync(baselinePath, "utf8"));
  const baseMap = new Map(base.results120.map((x) => [`${x.suite}:${x.package}`, x]));
  const improved = [], regressed = [];
  for (const r of r120) {
    const b = baseMap.get(`${r.suite}:${r.package}`);
    if (b && b.status !== r.status) {
      if (r.status === "Supported") improved.push(`${r.package} (${b.status} -> ${r.status})`);
      else if (b.status === "Supported") regressed.push(`${r.package} (${b.status} -> ${r.status})`);
      else improved.push(`${r.package} (${b.status} -> ${r.status})`);
    }
  }
  console.log(`120-pkg changes vs baseline: +${improved.length} changed, regressions=${regressed.length}`);
  if (improved.length) console.log("Changed:", improved);
  if (regressed.length) console.log("REGRESSIONS:", regressed);
}
