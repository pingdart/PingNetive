import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import vm from "node:vm";

const REPO_ROOT = process.cwd();
const BASE_DIR = path.join(REPO_ROOT, "benchmarks", "phase13_4");
const OUT_DIR = path.join(REPO_ROOT, "benchmarks", "phase14");
fs.mkdirSync(OUT_DIR, { recursive: true });

const WORKER = path.join(
  REPO_ROOT,
  "benchmarks",
  "phase13_6",
  "aot_worker",
  "target",
  "release",
  process.platform === "win32" ? "aot-worker-136.exe" : "aot-worker-136"
);
if (!fs.existsSync(WORKER)) {
  throw new Error(`Missing release worker: ${WORKER}`);
}

const PKG_JSON = JSON.parse(fs.readFileSync(path.join(BASE_DIR, "package.json"), "utf8"));
const DEPS_CHECK = JSON.parse(fs.readFileSync(path.join(BASE_DIR, "deps_check.json"), "utf8"));
const depsByPkg = new Map();
for (const entry of DEPS_CHECK.packages || []) {
  depsByPkg.set(entry.name, entry);
}

// Extract CASES array from benchmarks/phase13_4/run_baseline.mjs
const baselineSrc = fs.readFileSync(path.join(BASE_DIR, "run_baseline.mjs"), "utf8");
const startIdx = baselineSrc.indexOf("const CASES = [");
const endIdx = baselineSrc.indexOf("if (CASES.length !== 100)");
if (startIdx < 0 || endIdx < 0) {
  throw new Error("Could not locate CASES array in run_baseline.mjs");
}
const casesCode = baselineSrc
  .slice(startIdx, endIdx)
  .replaceAll("${ROOT}", BASE_DIR.replace(/\\/g, "/"))
  .replace("const CASES =", "globalThis.__CASES =");
const ctx = { globalThis: {} };
vm.runInNewContext(casesCode, ctx);
const CASES = ctx.globalThis.__CASES;

const args = process.argv.slice(2);
const limitArg = args.find((a) => a.startsWith("--limit="));
const limit = limitArg ? parseInt(limitArg.split("=")[1], 10) : CASES.length;
const filterArg = args.find((a) => a.startsWith("--pkg="));
const pkgFilter = filterArg ? filterArg.split("=")[1].split(",") : null;

const CASES_DIR = path.join(BASE_DIR, "app", "cases");
fs.rmSync(CASES_DIR, { recursive: true, force: true });
fs.mkdirSync(CASES_DIR, { recursive: true });

const selectedCases = pkgFilter
  ? CASES.filter((c) => pkgFilter.includes(c.pkg))
  : CASES.slice(0, limit);

for (const c of selectedCases) {
  const safe = c.pkg.replace(/[/@]/g, "_");
  const dir = path.join(CASES_DIR, safe);
  fs.mkdirSync(dir, { recursive: true });
  const fp = path.join(dir, "page.tsx");
  fs.writeFileSync(fp, c.tsx + "\n", "utf8");
  c.pageFile = fp;
}

// Write a clean tsconfig for Windows/cross-platform tsc validation
const tscBin = path.join(
  BASE_DIR,
  "node_modules",
  ".bin",
  process.platform === "win32" ? "tsc.cmd" : "tsc"
);
const tsConfigPath = path.join(BASE_DIR, "tsconfig.phase14.json");
fs.writeFileSync(
  tsConfigPath,
  JSON.stringify(
    {
      compilerOptions: {
        target: "ES2022",
        module: "ESNext",
        moduleResolution: "bundler",
        jsx: "react-jsx",
        strict: false,
        skipLibCheck: true,
        noEmit: true,
        allowJs: true,
        esModuleInterop: true,
      },
      include: ["app/cases/**/*.tsx"],
    },
    null,
    2
  )
);

console.log(`Running TypeScript validation across ${selectedCases.length} cases...`);
const tscRes = spawnSync(tscBin, ["--noEmit", "--pretty", "false", "-p", tsConfigPath], {
  cwd: BASE_DIR,
  encoding: "utf8",
  timeout: 60000,
  shell: process.platform === "win32",
});
const tsErrorsByPkg = new Map();
for (const line of ((tscRes.stdout || "") + "\n" + (tscRes.stderr || "")).split("\n")) {
  const m = line.match(/app[/\\]cases[/\\]([^/\\]+)[/\\]page\.tsx\(\d+,\d+\):\s+error\s+(TS\d+:\s+.*)$/);
  if (m) {
    const safe = m[1];
    const hit = selectedCases.find((c) => c.pkg.replace(/[/@]/g, "_") === safe);
    if (hit) {
      if (!tsErrorsByPkg.has(hit.pkg)) tsErrorsByPkg.set(hit.pkg, []);
      tsErrorsByPkg.get(hit.pkg).push(m[2].trim().slice(0, 160));
    }
  }
}

function classifyFailure(c, depsInfo, aot, refOk, refOut, nativeRendered, tsPass, tsErrs) {
  if (!aot.ok) {
    if (aot.stage === "rustc") {
      return {
        status: "Unsupported",
        cluster: "rustc_codegen_error",
        detail: `${aot.errorCode || "RUSTC_ERROR"}: ${(aot.stderr || "").slice(0, 220)}`,
      };
    }
    if (depsInfo.class === "web-only" || c.mode === "webdom") {
      return {
        status: "WebOnly",
        cluster: `compile_${aot.errorCode || "err"}_web_only`,
        detail: `${aot.errorCode}: ${aot.errorMsg || aot.stderr || ""}`.slice(0, 220),
      };
    }
    return {
      status: "Unsupported",
      cluster: `compile_${aot.errorCode || "err"}`,
      detail: `${aot.errorCode}: ${aot.errorMsg || aot.stderr || ""}`.slice(0, 220),
    };
  }
  if (c.mode === "svg_adapter") {
    return {
      status: "Supported",
      cluster: "pass_svg_adapter",
      detail: "",
    };
  }
  if (depsInfo.class === "web-only" || c.mode === "webdom") {
    if (refOk && nativeRendered === refOut && nativeRendered.length > 0) {
      return { status: "Supported", cluster: "pass_web_dom_aot", detail: "" };
    }
    return {
      status: "WebOnly",
      cluster: "web_only_dom_or_hook",
      detail: `native=${JSON.stringify(nativeRendered)} (${depsInfo.hazards?.join(", ") || "DOM"})`,
    };
  }
  if (c.mode === "hook") {
    if (refOk && nativeRendered === refOut && nativeRendered.length > 0) {
      return { status: "Supported", cluster: "pass_external_hook", detail: "" };
    }
    return {
      status: "Partial",
      cluster: "external_hook_mismatch",
      detail: `native=${JSON.stringify(nativeRendered)} vs expected=${JSON.stringify(refOut)}`,
    };
  }
  if (c.mode === "fetch") {
    return {
      status: "Partial",
      cluster: "fetch_network_or_typeof",
      detail: `native=${JSON.stringify(nativeRendered)}`,
    };
  }
  if (c.mode === "proxy") {
    if (refOk && nativeRendered === refOut && nativeRendered.length > 0) {
      return { status: "Supported", cluster: "pass_proxy_aot", detail: "" };
    }
    return {
      status: "Unsupported",
      cluster: "proxy_runtime_or_unsupported",
      detail: `native=${JSON.stringify(nativeRendered)} vs node=${JSON.stringify(refOut)}`,
    };
  }
  if (refOk && nativeRendered === refOut && nativeRendered.length > 0) {
    if (!tsPass) {
      return {
        status: "Partial",
        cluster: "ts_validation_error",
        detail: tsErrs[0] || "TS error",
      };
    }
    return { status: "Supported", cluster: "pass_direct_aot", detail: "" };
  }
  return {
    status: "Partial",
    cluster: "runtime_value_mismatch",
    detail: `native=${JSON.stringify(nativeRendered)} vs node=${JSON.stringify(refOut)}`,
  };
}

const results = [];
const clusterCounts = {};
const statusCounts = { Supported: 0, Partial: 0, WebOnly: 0, Unsupported: 0 };

for (let i = 0; i < selectedCases.length; i++) {
  const c = selectedCases[i];
  const depsInfo = depsByPkg.get(c.pkg) || {
    class: "unknown",
    adapter: "none",
    hazards: [],
    version: PKG_JSON.dependencies[c.pkg] || "?",
  };
  const tsErrs = tsErrorsByPkg.get(c.pkg) || [];
  const tsPass = tsErrs.length === 0;

  let refOut = "";
  let refOk = false;
  if (c.node) {
    const refFile = path.join(path.dirname(c.pageFile), "ref.mjs");
    fs.writeFileSync(refFile, c.node + "\n", "utf8");
    const nr = spawnSync(process.execPath, [refFile], {
      cwd: BASE_DIR,
      encoding: "utf8",
      timeout: 8000,
    });
    if (nr.status === 0) {
      refOk = true;
      refOut = (nr.stdout || "").trim();
    } else {
      refOut = "NODE_ERR: " + ((nr.stderr || "").split("\n")[0] || "").slice(0, 120);
    }
  }

  const wr = spawnSync(WORKER, [c.pageFile, "--actions-batch=flush_microtasks,step_frame"], {
    cwd: REPO_ROOT,
    encoding: "utf8",
    timeout: 60000,
    maxBuffer: 8 * 1024 * 1024,
  });

  let aot;
  if (wr.error && wr.error.code === "ETIMEDOUT") {
    aot = { ok: false, stage: "timeout", compileAndRunMs: 60000, errorCode: "TIMEOUT", errorMsg: "Worker timed out (>60s)" };
  } else if (wr.status !== 0 && !wr.stdout) {
    aot = {
      ok: false,
      stage: "crash",
      compileAndRunMs: 0,
      errorCode: "CRASH",
      errorMsg: ((wr.stderr || wr.error?.message || "worker crash") + "").slice(0, 200),
    };
  } else {
    try {
      aot = JSON.parse((wr.stdout || "").trim().split("\n").pop());
    } catch {
      aot = { ok: false, stage: "json_parse", compileAndRunMs: 0, errorCode: "PARSE_JSON", errorMsg: (wr.stdout || "").slice(0, 160) };
    }
  }

  const probe0 = aot.probes?.[0]?.probe || {};
  const nativeTexts = (probe0.texts || []).filter((t) => t !== "Home");
  const nativeRendered = nativeTexts.join(" | ");

  const { status, cluster, detail } = classifyFailure(
    c,
    depsInfo,
    aot,
    refOk,
    refOut,
    nativeRendered,
    tsPass,
    tsErrs
  );
  statusCounts[status] = (statusCounts[status] || 0) + 1;
  clusterCounts[cluster] = (clusterCounts[cluster] || 0) + 1;

  console.log(
    `[${String(i + 1).padStart(3)}/${selectedCases.length}] ${c.pkg.padEnd(26)} | ${status.padEnd(11)} | ${cluster.padEnd(28)} | native=${JSON.stringify(nativeRendered).slice(0, 22)} | node=${JSON.stringify(refOut).slice(0, 22)}`
  );

  results.push({
    index: i + 1,
    pkg: c.pkg,
    version: depsInfo.version || PKG_JSON.dependencies[c.pkg],
    category: c.category,
    mode: c.mode,
    tsValid: tsPass,
    tsErrors: tsErrs,
    aotCompiled: Boolean(aot.ok),
    binaryExecuted: Boolean(aot.binaryExecuted),
    evaluatorExcluded: Boolean(aot.evaluatorExcluded),
    compileAndRunMs: aot.compileAndRunMs || aot.compileMs || 0,
    jsFns: aot.jsFns || 0,
    errorCode: aot.errorCode || null,
    nativeTexts,
    nativeRendered,
    refOk,
    refOutput: refOut,
    status,
    cluster,
    detail,
  });
}

const summary = {
  generatedAt: new Date().toISOString(),
  platform: `${process.platform}-${process.arch}`,
  nodeVersion: process.version,
  total: results.length,
  tsValidCount: results.filter((r) => r.tsValid).length,
  aotCompiledCount: results.filter((r) => r.aotCompiled).length,
  binaryExecutedCount: results.filter((r) => r.binaryExecuted).length,
  statusCounts,
  clusterCounts,
};

fs.writeFileSync(path.join(OUT_DIR, "phase14_100_summary_win32.json"), JSON.stringify(summary, null, 2));
fs.writeFileSync(path.join(OUT_DIR, "phase14_100_results_win32.json"), JSON.stringify({ summary, results }, null, 2));
console.log("\n=== PHASE 14 SUMMARY ===");
console.log(JSON.stringify(summary, null, 2));
