#!/usr/bin/env node
// Phase 13.9B production-AOT regression baseline.
//
// Compiles each case in cases.mjs into a standalone native binary with the Phase 13.6 AOT worker,
// runs it, and compares the rendered result with live Node (probes) or the documented React/JS
// specification (pages). Cases listed in xfail.json are *expected* to fail today:
//   - an xfail case that now passes is reported XPASS (update xfail.json: it is progress);
//   - a non-xfail case that fails is a REGRESSION.
// Exit code is non-zero on any XPASS or REGRESSION so progress and regressions are both explicit.
//
// Usage:
//   node benchmarks/phase13_9b/run_baseline.mjs                 # check against xfail.json
//   node benchmarks/phase13_9b/run_baseline.mjs --write-xfail   # record current failures (review!)
//   node benchmarks/phase13_9b/run_baseline.mjs --only=I1_alias_mutation,C1_map_object_keys

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { cases, productionMilestone } from "./cases.mjs";

const DIR = path.dirname(new URL(import.meta.url).pathname);
const ROOT = path.resolve(DIR, "../..");
const WORKER = path.join(
  ROOT,
  "benchmarks/phase13_6/aot_worker/target/release",
  process.platform === "win32" ? "aot-worker-136.exe" : "aot-worker-136",
);
const UI_ROOT = path.join(ROOT, "benchmarks/phase13_6/ui_matrix");
const args = process.argv.slice(2);
const writeXfail = args.includes("--write-xfail");
const onlyArg = args.find((a) => a.startsWith("--only="));
const only = onlyArg ? new Set(onlyArg.slice("--only=".length).split(",")) : null;
const jsSemanticsArg = args.find((a) => a.startsWith("--js-semantics="));
const jsSemantics = jsSemanticsArg ? jsSemanticsArg.slice("--js-semantics=".length) : null;
const XFAIL_PATH = path.join(DIR, jsSemantics === "heap" ? "xfail_heap.json" : "xfail.json");

if (!fs.existsSync(WORKER)) {
  console.error(`Missing AOT worker: ${WORKER}\nBuild: cargo build --release --manifest-path benchmarks/phase13_6/aot_worker/Cargo.toml`);
  process.exit(2);
}
if (!fs.existsSync(path.join(UI_ROOT, "node_modules"))) {
  console.error(`Missing node_modules in ${UI_ROOT} (run npm ci there)`);
  process.exit(2);
}

const git = (...a) => spawnSync("git", a, { cwd: ROOT, encoding: "utf8" }).stdout.trim();
const xfail = fs.existsSync(XFAIL_PATH) ? JSON.parse(fs.readFileSync(XFAIL_PATH, "utf8")) : {};

function nodeExpected(body) {
  try {
    return String(new Function(body)());
  } catch (e) {
    return `NODE_ERR:${e && e.message}`;
  }
}

function pageFor(c) {
  if (c.kind === "page") return c.tsx;
  return `import { useState } from "react";
function probe() {
${c.body}
}
export default function P() {
  const [snap] = useState(() => probe());
  return <text>{snap}</text>;
}
`;
}

function runCase(c, tmp) {
  const pageDir = path.join(tmp, "src/app");
  fs.mkdirSync(pageDir, { recursive: true });
  const pagePath = path.join(pageDir, `${c.id}.tsx`);
  fs.writeFileSync(pagePath, pageFor(c));
  const argv = [pagePath];
  if (c.actions) argv.push(`--actions=${c.actions}`);
  if (jsSemantics) argv.push(`--js-semantics=${jsSemantics}`);
  const t0 = Date.now();
  const res = spawnSync(WORKER, argv, { encoding: "utf8", maxBuffer: 16 * 1024 * 1024 });
  const wallMs = Date.now() - t0;
  const last = (res.stdout || "").trim().split("\n").pop() || "";
  let json;
  try {
    json = JSON.parse(last);
  } catch {
    return { outcome: "WORKER_ERROR", actual: null, wallMs, detail: (res.stderr || res.stdout || "").slice(0, 300) };
  }
  if (!json.ok) {
    return { outcome: "DIAGNOSTIC", actual: `diag:${json.errorCode ?? "none"}`, wallMs, detail: json.errorMsg ?? null };
  }
  const texts = json.probe?.texts ?? [];
  const actual = texts.length > 1 ? texts[texts.length - 1] : null;
  return { outcome: actual === null ? "NO_OUTPUT" : "VALUE", actual, wallMs, binaryExecuted: json.binaryExecuted, evaluatorExcluded: json.evaluatorExcluded };
}

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "pn-baseline-"));
fs.symlinkSync(path.join(UI_ROOT, "node_modules"), path.join(tmp, "node_modules"), "dir");

const results = [];
for (const c of cases) {
  if (only && !only.has(c.id)) continue;
  const expected = c.kind === "probe" ? nodeExpected(c.body) : c.expected;
  const r = runCase(c, tmp);
  const passed = r.outcome === "VALUE" && r.actual === expected;
  const isXfail = Object.prototype.hasOwnProperty.call(xfail, c.id);
  let status;
  if (passed) status = isXfail ? "XPASS" : "PASS";
  else status = isXfail ? "XFAIL" : "REGRESSION";
  results.push({
    id: c.id, area: c.area, runtimeMilestone: c.milestone, productionMilestone: productionMilestone(c), kind: c.kind,
    expectedSource: c.kind === "probe" ? "node-live" : c.expectedSource,
    expected, actual: r.actual, outcome: r.outcome, silent: !passed && r.outcome !== "DIAGNOSTIC" && r.outcome !== "WORKER_ERROR",
    status, wallMs: r.wallMs, detail: r.detail ?? null,
  });
  console.log(`${status.padEnd(10)} ${c.id.padEnd(32)} expected=${JSON.stringify(expected)} actual=${JSON.stringify(r.actual)} (${r.outcome})`);
}
fs.rmSync(tmp, { recursive: true, force: true });

const count = (s) => results.filter((r) => r.status === s).length;
const summary = {
  total: results.length, PASS: count("PASS"), XFAIL: count("XFAIL"), XPASS: count("XPASS"), REGRESSION: count("REGRESSION"),
  silentWrongOrMissingOutput: results.filter((r) => r.silent).length,
  explicitDiagnostics: results.filter((r) => r.outcome === "DIAGNOSTIC").length,
};
console.log("\nSUMMARY", JSON.stringify(summary));

if (writeXfail) {
  const next = {};
  for (const r of results) if (r.status !== "PASS" && r.status !== "XPASS") next[r.id] = r.productionMilestone;
  fs.writeFileSync(XFAIL_PATH, JSON.stringify(next, null, 2) + "\n");
  console.log(`Wrote ${XFAIL_PATH} (${Object.keys(next).length} expected failures). Review before committing.`);
}

if (!only) {
  const report = {
    generatedAt: new Date().toISOString(),
    commit: git("rev-parse", "HEAD"),
    dirty: git("status", "--short").length > 0,
    platform: `${process.platform}-${process.arch}`,
    node: process.version,
    worker: path.relative(ROOT, WORKER),
    jsSemantics: jsSemantics ?? "legacy",
    summary, results,
  };
  const suffix = jsSemantics === "heap" ? "_heap" : "";
  const out = path.join(DIR, `baseline_results${suffix}_${process.platform}.json`);
  fs.writeFileSync(out, JSON.stringify(report, null, 2) + "\n");
  console.log(`Wrote ${out}`);
}

process.exit(!writeXfail && (summary.REGRESSION > 0 || (jsSemantics !== "heap" && summary.XPASS > 0)) ? 1 : 0);
