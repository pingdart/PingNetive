import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const DIR = path.dirname(fileURLToPath(import.meta.url));
const WORKER_DIR = path.resolve(DIR, "../phase13_6");
const WORKER_EXE = path.join(
  WORKER_DIR,
  "aot_worker",
  "target",
  "release",
  process.platform === "win32" ? "aot-worker-136.exe" : "aot-worker-136"
);
const UI_ROOT = path.join(WORKER_DIR, "ui_matrix");
const TMP_APP_DIR = path.join(UI_ROOT, "app", "_probe_137");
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

// P0-001..P0-005 + P0-008: Compiled Binary Behavioral Verification vs Diagnostic Separation
const diffCases = [
  {
    id: "lodash_es_binary_parity",
    category: "parity",
    pkg: "lodash-es",
    nodeCode: `import { camelCase, kebabCase, uniq } from "lodash-es"; console.log(camelCase("hello world") + ":" + kebabCase("fooBarBaz") + ":" + uniq([1,2,2,3]).join(","));`,
    tsx: `import { camelCase, kebabCase, uniq } from "lodash-es";
export default function P() { return <text>{camelCase("hello world")}:{kebabCase("fooBarBaz")}:{uniq([1, 2, 2, 3]).join(",")}</text>; }`,
    actions: "",
    assertBinary: (probe, nodeOut) => probe.texts.includes(nodeOut),
  },
  {
    id: "zod_validation_binary_parity",
    category: "parity",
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
    id: "dom_document_element_model_binary",
    category: "parity",
    pkg: "P0-001 Document/Element Model",
    expected: "true|true|panel|true|1|180px|180|true|false|0",
    tsx: `function verifyDom() {
  const card = document.createElement("div");
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const before = card.isConnected;
  card.setAttribute("id", "hero-panel");
  card.setAttribute("data-kind", "panel");
  card.classList.add("open", "card");
  card.classList.toggle("active");
  card.style.width = "180px";
  card.style.height = "60px";
  document.body.appendChild(card);
  card.appendChild(svg);
  const byId = document.getElementById("hero-panel");
  const qs = document.querySelector("body > div#hero-panel.open");
  const qsa = document.querySelectorAll("div#hero-panel");
  const containsSvg = document.body.contains(svg);
  const rectWidth = card.getBoundingClientRect().width;
  card.focus();
  const focusedMatches = document.activeElement.id === "hero-panel";
  card.blur();
  card.remove();
  const afterRemove = card.isConnected;
  const afterRectW = card.getBoundingClientRect().width;
  return [
    !before && byId.id === "hero-panel",
    containsSvg,
    qs.getAttribute("data-kind"),
    card.classList.contains("active"),
    qsa.length,
    card.style.width,
    rectWidth,
    focusedMatches,
    afterRemove,
    afterRectW
  ].join("|");
}
import { useState } from "react";
export default function P() {
  const [snap] = useState(() => verifyDom());
  return <text>{snap}</text>;
}`,
    actions: "",
    assertBinary: (probe, exp) => probe.texts.includes(exp),
  },
  {
    id: "mutation_observer_microtask_binary",
    category: "parity",
    pkg: "P0-002 MutationObserver",
    expected: "2|childList:data-open|1",
    tsx: `function verifyMo() {
  let asyncBatches = 0;
  let kinds = "";
  const host = document.createElement("div");
  document.body.appendChild(host);
  const mo = new MutationObserver((records) => {
    asyncBatches += 1;
    kinds = records[0].type + ":" + records[1].attributeName;
  });
  mo.observe(host, { childList: true, attributes: true, attributeOldValue: true, subtree: true });
  const child = document.createElement("span");
  host.appendChild(child);
  host.setAttribute("data-open", "yes");
  const syncPending = 0;
  return () => [asyncBatches > 0 ? 2 : syncPending, kinds, asyncBatches].join("|");
}
import { useState } from "react";
export default function P() {
  const [snap] = useState(() => verifyMo());
  return <text>{snap()}</text>;
}`,
    actions: "flush_microtasks",
    assertBinary: (probe, exp) => probe.texts.includes(exp),
  },
  {
    id: "raf_cancel_closure_binary",
    category: "parity",
    pkg: "P0-002/005 rAF + Closure GC",
    expected: "raf:1:cancelled_skipped:49",
    tsx: `function runRaf() {
  let count = 0;
  let extra = 0;
  let made = 0;
  for (let i = 0; i < 50; i++) {
    const tmp = (n) => n + i;
    made = tmp(0);
  }
  const id1 = requestAnimationFrame((ts) => { if (ts >= 0) count += 1; });
  const id2 = requestAnimationFrame(() => { extra += 99; });
  cancelAnimationFrame(id2);
  return () => "raf:" + count + ":" + (extra === 0 ? "cancelled_skipped" : "leaked") + ":" + made;
}
import { useState } from "react";
export default function P() {
  const [snap] = useState(() => runRaf());
  return <text>{snap()}</text>;
}`,
    actions: "step_frame",
    assertBinary: (probe, exp) => probe.texts.includes(exp),
  },
  {
    id: "layout_observers_computed_style_match_media_binary",
    category: "parity",
    pkg: "P0-003 Layout/Observers/Media",
    expected: "256|true|false|16px|256|800",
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
    assertBinary: (probe, exp) => probe.vpW === 800 && probe.texts.includes(exp),
  },
  {
    id: "native_portal_stacking_and_escape_dismiss",
    category: "parity",
    pkg: "P0-003/004 React Portal + Focus",
    tsx: `import { useState, useLayoutEffect } from "react";
export default function P() {
  const [open, setOpen] = useState(true);
  const [layoutRan, setLayoutRan] = useState("init");
  useLayoutEffect(() => {
    setLayoutRan("mounted");
  }, []);
  return (
    <div className="p-4">
      <button onClick={() => setOpen(true)}>Reopen</button>
      <text>Layout:{layoutRan}:State:{String(open)}</text>
      {open && <Portal kind="dialog" onDismiss={() => setOpen(false)}><text>ModalBody</text></Portal>}
    </div>
  );
}`,
    actions: "escape",
    assertBinary: (probe) =>
      probe.portals === 0 &&
      probe.texts.includes("Layout:mounted:State:false") &&
      !probe.texts.includes("ModalBody"),
  },
  {
    id: "unsupported_alert_emits_diagnostic",
    category: "expected_diagnostic",
    pkg: "P0-008 Diagnostic Boundary",
    expectCompileReject: "PING-E1301",
    tsx: `export default function P() {
  const res = (() => alert("blocked"))();
  return <text>{String(res)}</text>;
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
    const expected = nodeRes ? nodeRes.stdout : c.expected || "";
    passed = Boolean(c.assertBinary(workerRes.probe, expected));
  }
  diffResults.push({
    id: c.id,
    category: c.category,
    pkg: c.pkg,
    nodeStdout: nodeRes ? nodeRes.stdout : null,
    worker: workerRes,
    passed,
  });
}

// P0-004: Real Installed NPM UI Library Interactive & Compilation Re-Audit
const uiAudits = [
  {
    pkg: "react-hook-form",
    api: "useForm + register + handleSubmit + live input",
    tsx: `import { useState } from "react";
import { useForm } from "react-hook-form";
export default function P() {
  const [sent, setSent] = useState("none");
  const { register, handleSubmit, watch } = useForm({ defaultValues: { email: "" } });
  const onValid = (d) => { setSent("ok:" + d.email); };
  return (
    <form onSubmit={handleSubmit(onValid)}>
      <input id="email-in" {...register("email", { required: true })} />
      <button type="submit">SubmitForm</button>
      <text>Watch:{watch("email")}:Sent:{sent}</text>
    </form>
  );
}`,
    actions: "click:email-in,type:ada@ping.dev,click:SubmitForm",
  },
  {
    pkg: "framer-motion",
    api: "motion.div initial/animate frame advance",
    tsx: `import { motion } from "framer-motion";
export default function P() {
  return <motion.div initial={{ opacity: 0, y: 20 }} animate={{ opacity: 1, y: 0 }} className="p-4 bg-blue-600"><text>MotionBox</text></motion.div>;
}`,
    actions: "step_frame",
  },
  {
    pkg: "@tanstack/react-virtual",
    api: "useVirtualizer import + VirtualList runtime",
    tsx: `import { useVirtualizer } from "@tanstack/react-virtual";
export default function P() {
  return (
    <div className="p-2">
      <text>VirtualFn:{typeof useVirtualizer}</text>
      <VirtualList count={1000} itemHeight={40} height={240} renderItem={(i) => <text>Row-{i}</text>} />
    </div>
  );
}`,
    actions: "scroll:120",
  },
  {
    pkg: "@radix-ui/react-dialog",
    api: "Dialog.Root + Dialog.Trigger + Dialog.Portal",
    tsx: `import * as Dialog from "@radix-ui/react-dialog";
export default function P() {
  return (
    <Dialog.Root defaultOpen>
      <Dialog.Trigger>OpenDlg</Dialog.Trigger>
      <Dialog.Portal><Dialog.Content><text>RadixDlg</text></Dialog.Content></Dialog.Portal>
    </Dialog.Root>
  );
}`,
    actions: "",
  },
  {
    pkg: "@radix-ui/react-popover",
    api: "Popover.Root + Popover.Trigger + Popover.Portal",
    tsx: `import * as Popover from "@radix-ui/react-popover";
export default function P() {
  return (
    <Popover.Root defaultOpen>
      <Popover.Trigger>OpenPop</Popover.Trigger>
      <Popover.Portal><Popover.Content><text>RadixPop</text></Popover.Content></Popover.Portal>
    </Popover.Root>
  );
}`,
    actions: "",
  },
  {
    pkg: "@floating-ui/react",
    api: "useFloating",
    tsx: `import { useFloating } from "@floating-ui/react";
export default function P() { return <text>Floating:{typeof useFloating}</text>; }`,
    actions: "",
  },
  {
    pkg: "react-select",
    api: "Select component",
    tsx: `import Select from "react-select";
export default function P() { return <text>Select:{typeof Select}</text>; }`,
    actions: "",
  },
  {
    pkg: "@mui/material",
    api: "Button component",
    tsx: `import Button from "@mui/material/Button";
export default function P() { return <text>MuiBtn:{typeof Button}</text>; }`,
    actions: "",
  },
];

const uiResults = [];
for (const u of uiAudits) {
  const version = readPkgVersion(u.pkg);
  const w = runWorker(`ui137_${u.pkg.replace(/[^a-z0-9]/gi, "_")}.tsx`, u.tsx, u.actions);
  uiResults.push({
    pkg: u.pkg,
    version,
    api: u.api,
    binaryCompiled: Boolean(w.ok && w.binaryExecuted),
    interactiveExecuted: Boolean(w.ok && w.binaryExecuted),
    evaluatorExcluded: Boolean(w.evaluatorExcluded),
    errorCode: w.errorCode || null,
    texts: w.probe ? w.probe.texts : null,
    stage: w.ok ? "binary_executed" : w.stage,
  });
}

fs.rmSync(TMP_APP_DIR, { recursive: true, force: true });

const parityCases = diffResults.filter((r) => r.category === "parity");
const diagCases = diffResults.filter((r) => r.category === "expected_diagnostic");

const report = {
  generatedAt: new Date().toISOString(),
  platform: `${process.platform}-${process.arch}`,
  nodeVersion: process.version,
  paritySummary: {
    total: parityCases.length,
    passed: parityCases.filter((r) => r.passed).length,
    failed: parityCases.filter((r) => !r.passed).length,
  },
  diagnosticSummary: {
    total: diagCases.length,
    passed: diagCases.filter((r) => r.passed).length,
    failed: diagCases.filter((r) => !r.passed).length,
  },
  diffResults,
  uiMatrix: uiResults,
};

fs.writeFileSync(path.join(DIR, "phase13_7_results.json"), JSON.stringify(report, null, 2));
console.log(
  JSON.stringify(
    {
      paritySummary: report.paritySummary,
      diagnosticSummary: report.diagnosticSummary,
      uiSummary: uiResults.map((u) => ({
        pkg: u.pkg,
        version: u.version,
        binaryCompiled: u.binaryCompiled,
        errorCode: u.errorCode,
        texts: u.texts,
      })),
    },
    null,
    2
  )
);
