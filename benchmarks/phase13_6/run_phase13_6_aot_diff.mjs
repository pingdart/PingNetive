import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(DIR, "../..");
const WORKER_EXE = path.join(
  DIR,
  "aot_worker",
  "target",
  "release",
  process.platform === "win32" ? "aot-worker-136.exe" : "aot-worker-136"
);
const UI_ROOT = path.join(DIR, "ui_matrix");
const TMP_APP_DIR = path.join(UI_ROOT, "app", "_probe_tmp");
fs.mkdirSync(TMP_APP_DIR, { recursive: true });

if (!fs.existsSync(WORKER_EXE)) {
  throw new Error(`Missing release worker ${WORKER_EXE}`);
}

function readPkgVersion(pkgName) {
  const pkgJsonPath = path.join(UI_ROOT, "node_modules", pkgName, "package.json");
  if (!fs.existsSync(pkgJsonPath)) return "missing";
  return JSON.parse(fs.readFileSync(pkgJsonPath, "utf8")).version || "unknown";
}

function runWorker(fileName, tsxSource, actions = "") {
  const targetTsx = path.join(TMP_APP_DIR, fileName);
  fs.writeFileSync(targetTsx, tsxSource, "utf8");
  const cliArgs = [targetTsx];
  if (actions) cliArgs.push(`--actions=${actions}`);
  const res = spawnSync(WORKER_EXE, cliArgs, { encoding: "utf8", maxBuffer: 8 * 1024 * 1024 });
  if (res.status !== 0 && !res.stdout.trim()) {
    return { ok: false, stage: "worker_crash", stderr: res.stderr };
  }
  try {
    return JSON.parse(res.stdout.trim());
  } catch {
    return { ok: false, stage: "json_parse", raw: res.stdout, stderr: res.stderr };
  }
}

function runNodeExpr(code) {
  const res = spawnSync(process.execPath, ["--input-type=module", "-e", code], {
    cwd: UI_ROOT,
    encoding: "utf8",
  });
  return {
    ok: res.status === 0,
    stdout: (res.stdout || "").trim(),
    stderr: (res.stderr || "").trim(),
  };
}

// ---------------------------------------------------------------------------
// 1. P0-001..P0-004: Production Compiled Binary vs Node.js Differential Cases
// ---------------------------------------------------------------------------
const diffCases = [
  {
    id: "lodash_es_binary_parity",
    pkg: "lodash-es",
    nodeCode: `import { camelCase, kebabCase, uniq } from "lodash-es"; console.log(camelCase("hello world") + ":" + kebabCase("fooBarBaz") + ":" + uniq([1,2,2,3]).join(","));`,
    tsx: `import { camelCase, kebabCase, uniq } from "lodash-es";
export default function P() { return <text>{camelCase("hello world")}:{kebabCase("fooBarBaz")}:{uniq([1, 2, 2, 3]).join(",")}</text>; }`,
    actions: "",
    assertBinary: (probe, nodeOut) => probe.texts.includes(nodeOut),
  },
  {
    id: "zod_validation_and_error_binary_parity",
    pkg: "zod",
    nodeCode: `import { z } from "zod";
const S = z.object({ name: z.string().min(3), role: z.enum(["admin", "user"]) });
console.log(String(S.safeParse({ name: "Ada", role: "admin" }).success) + ":" + String(S.safeParse({ name: "A", role: "guest" }).success));`,
    tsx: `import { z } from "zod";
const S = z.object({ name: z.string().min(3), role: z.enum(["admin", "user"]) });
export default function P() {
  const ok1 = S.safeParse({ name: "Ada", role: "admin" }).success;
  const ok2 = S.safeParse({ name: "A", role: "guest" }).success;
  return <text>{String(ok1)}:{String(ok2)}</text>;
}`,
    actions: "",
    assertBinary: (probe, nodeOut) => probe.texts.includes(nodeOut),
  },
  {
    id: "raf_cancel_closure_binary",
    pkg: "P0-002 FrameScheduler",
    nodeCode: null,
    expected: "raf:1:cancelled_skipped",
    tsx: `function runRaf() {
  let count = 0;
  let extra = 0;
  const id1 = requestAnimationFrame((ts) => { if (ts >= 0) count += 1; });
  const id2 = requestAnimationFrame(() => { extra += 99; });
  cancelAnimationFrame(id2);
  return () => "raf:" + count + ":" + (extra === 0 ? "cancelled_skipped" : "leaked");
}
import { useState } from "react";
export default function P() {
  const [snap] = useState(() => runRaf());
  return <text>{snap()}</text>;
}`,
    actions: "step_frame",
    assertBinary: (probe) => probe.texts.includes("raf:1:cancelled_skipped"),
  },
  {
    id: "layout_observers_computed_style_match_media_binary",
    pkg: "P0-003 Layout/Observers/Media",
    nodeCode: null,
    tsx: `import { useState } from "react";
function initObs() {
  let w = 0;
  let inter = false;
  const ro = new ResizeObserver((entries) => { w = entries[0].contentRect.width; });
  ro.observe({ id: "card-box" });
  const io = new IntersectionObserver((entries) => { inter = entries[0].isIntersecting; });
  io.observe({ id: "card-box" });
  return () => {
    const mq = window.matchMedia("(min-width: 1024px)").matches;
    const cs = getComputedStyle({ id: "card-box" });
    const rc = ({ id: "card-box" }).getBoundingClientRect();
    return [w, inter, mq, cs.getPropertyValue("paddingTop"), rc.width, window.innerWidth].join("|");
  };
}
export default function P() {
  const [snap] = useState(() => initObs());
  return (
    <div className="p-2">
      <div id="card-box" className="w-64 h-24 p-4 bg-blue-600 text-white"><text>Box</text></div>
      <text>{snap()}</text>
    </div>
  );
}`,
    actions: "step_frame,resize:800x600",
    // Expect observed initial width 256 -> after resize(800, 600), mq(min-width:1024px) flips to false & window.innerWidth=800
    assertBinary: (probe) =>
      probe.vpW === 800 &&
      probe.texts.some((t) => t === "256|true|false|16px|256|800"),
  },
  {
    id: "native_portal_stacking_and_escape_dismiss",
    pkg: "P0-004 Native Portals",
    nodeCode: null,
    tsx: `import { useState } from "react";
export default function P() {
  const [open, setOpen] = useState(true);
  const [bgClicks, setBgClicks] = useState(0);
  return (
    <div className="p-4">
      <button onClick={() => setBgClicks((c) => c + 1)}>Bg {bgClicks}</button>
      <text>State:{String(open)}</text>
      {open && <Portal kind="dialog" onDismiss={() => setOpen(false)}><text>ModalBody</text></Portal>}
    </div>
  );
}`,
    actions: "escape",
    assertBinary: (probe) =>
      probe.portals === 0 &&
      probe.texts.includes("State:false") &&
      !probe.texts.includes("ModalBody") &&
      probe.texts.includes("Bg 0"),
  },
  {
    id: "state_transition_and_click_binary",
    pkg: "State + Click Binary Parity",
    nodeCode: null,
    tsx: `import { useState } from "react";
export default function P() {
  const [count, setCount] = useState(0);
  return (
    <div className="p-4">
      <button onClick={() => setCount((c) => c + 5)}>AddFive</button>
      <text>Val:{count}</text>
    </div>
  );
}`,
    actions: "click:AddFive,click:AddFive",
    assertBinary: (probe) => probe.texts.includes("Val:10"),
  },
  {
    id: "unsupported_dom_emits_diagnostic",
    pkg: "P0-001 Diagnostic Parity",
    expectCompileReject: "PING-E1301",
    tsx: `export default function P() {
  const bad = (() => { const m = new MutationObserver(() => {}); return m; })();
  return <text>{String(bad)}</text>;
}`,
    actions: "",
  },
];

const diffResults = [];
for (const c of diffCases) {
  let nodeRes = null;
  if (c.nodeCode) {
    nodeRes = runNodeExpr(c.nodeCode);
  }
  const workerRes = runWorker(`${c.id}.tsx`, c.tsx, c.actions);
  let passed = false;
  if (c.expectCompileReject) {
    passed = !workerRes.ok && String(workerRes.errorCode || "").includes(c.expectCompileReject);
  } else if (workerRes.ok && workerRes.binaryExecuted && workerRes.evaluatorExcluded) {
    const nodeOut = nodeRes ? nodeRes.stdout : c.expected || "";
    passed = Boolean(c.assertBinary(workerRes.probe, nodeOut));
  }
  diffResults.push({
    id: c.id,
    pkg: c.pkg,
    nodeStdout: nodeRes ? nodeRes.stdout : null,
    worker: workerRes,
    passed,
  });
}

// ---------------------------------------------------------------------------
// 2. P0-005: Original NPM UI Packages Real Install & Compilation Audit
// ---------------------------------------------------------------------------
const uiAudits = [
  {
    pkg: "react-hook-form",
    api: "useForm + register + handleSubmit",
    tsx: `import { useForm } from "react-hook-form";
export default function P() {
  const { register, handleSubmit, formState: { errors } } = useForm({ defaultValues: { email: "ada@dev" } });
  return <form onSubmit={handleSubmit((d) => console.log(d))}><input {...register("email", { required: true })} /><button type="submit">Send</button><text>{errors.email?.message}</text></form>;
}`,
  },
  {
    pkg: "framer-motion",
    api: "motion.div initial/animate",
    tsx: `import { motion } from "framer-motion";
export default function P() {
  return <motion.div initial={{ opacity: 0, y: 20 }} animate={{ opacity: 1, y: 0 }} className="p-4 bg-blue-600"><text>Animated</text></motion.div>;
}`,
  },
  {
    pkg: "@tanstack/react-virtual",
    api: "package import / useVirtualizer",
    tsx: `import { useVirtualizer } from "@tanstack/react-virtual";
export default function P() { return <text>{typeof useVirtualizer}</text>; }`,
  },
  {
    pkg: "@radix-ui/react-dialog",
    api: "Dialog.Root + Dialog.Portal (TSX adapter/direct)",
    tsx: `import * as Dialog from "@radix-ui/react-dialog";
export default function P() { return <text>{typeof Dialog.Root}</text>; }`,
  },
  {
    pkg: "@radix-ui/react-popover",
    api: "Popover.Root + Popover.Portal",
    tsx: `import * as Popover from "@radix-ui/react-popover";
export default function P() { return <text>{typeof Popover.Root}</text>; }`,
  },
  {
    pkg: "@floating-ui/react",
    api: "useFloating / FloatingPortal",
    tsx: `import { useFloating } from "@floating-ui/react";
export default function P() { return <text>{typeof useFloating}</text>; }`,
  },
  {
    pkg: "react-select",
    api: "default Select component",
    tsx: `import Select from "react-select";
export default function P() { return <text>{typeof Select}</text>; }`,
  },
  {
    pkg: "@mui/material",
    api: "Button component",
    tsx: `import Button from "@mui/material/Button";
export default function P() { return <text>{typeof Button}</text>; }`,
  },
];

const uiResults = [];
for (const u of uiAudits) {
  const version = readPkgVersion(u.pkg);
  const w = runWorker(`ui_${u.pkg.replace(/[^a-z0-9]/gi, "_")}.tsx`, u.tsx, "");
  uiResults.push({
    pkg: u.pkg,
    version,
    api: u.api,
    binaryCompiled: Boolean(w.ok && w.binaryExecuted),
    evaluatorExcluded: Boolean(w.evaluatorExcluded),
    errorCode: w.errorCode || null,
    texts: w.probe ? w.probe.texts : null,
    stage: w.ok ? "binary_executed" : w.stage,
  });
}

fs.rmSync(TMP_APP_DIR, { recursive: true, force: true });

const report = {
  generatedAt: new Date().toISOString(),
  platform: `${process.platform}-${process.arch}`,
  nodeVersion: process.version,
  diffSummary: {
    total: diffResults.length,
    passed: diffResults.filter((r) => r.passed).length,
    failed: diffResults.filter((r) => !r.passed).length,
  },
  diffResults,
  uiMatrix: uiResults,
};

fs.writeFileSync(path.join(DIR, "phase13_6_results.json"), JSON.stringify(report, null, 2));
console.log(JSON.stringify({ diffSummary: report.diffSummary, uiSummary: uiResults.map((u) => ({ pkg: u.pkg, version: u.version, binaryCompiled: u.binaryCompiled, errorCode: u.errorCode, texts: u.texts })) }, null, 2));
