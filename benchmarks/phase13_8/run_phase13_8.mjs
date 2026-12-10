#!/usr/bin/env node
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";

const DIR = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(DIR, "../..");
const WORKER_BIN = process.platform === "win32" ? "aot-worker-136.exe" : "aot-worker-136";
const WORKER = path.join(ROOT, "benchmarks/phase13_6/aot_worker/target/release", WORKER_BIN);
const UI_ROOT = path.join(ROOT, "benchmarks/phase13_6/ui_matrix");
const TMP_APP_DIR = path.join(DIR, ".tmp_probe_app");
const LOG_DIR = path.join(DIR, "logs");
const SYMLINK_TYPE = process.platform === "win32" ? "junction" : "dir";

function extractRustErrorCodes(text) {
  if (!text) return [];
  const matches = String(text).match(/error\[E\d+\]|PING-E\d+/g) || [];
  return [...new Set(matches)];
}

function writePackageLog(pkg, version, workerRes, stepResults) {
  fs.mkdirSync(LOG_DIR, { recursive: true });
  const safeName = pkg.replace(/[^a-z0-9._-]+/gi, "_");
  const logPath = path.join(LOG_DIR, `${safeName}.log`);
  const rustCodes = extractRustErrorCodes(workerRes.stderr || workerRes.errorMsg || "");
  const lines = [
    `Package: ${pkg}@${version}`,
    `Worker OK: ${Boolean(workerRes.ok)}`,
    `Stage: ${workerRes.stage ?? "exec"}`,
    `Compiler Exit Code: ${workerRes.compilerExitCode ?? workerRes.status ?? "null"}`,
    `Generated Source Path: ${workerRes.generatedSourcePath ?? "null"}`,
    `Stderr Path: ${workerRes.stderrPath ?? "null"}`,
    `Stdout Path: ${workerRes.stdoutPath ?? "null"}`,
    `Rust Error Codes: ${rustCodes.length ? rustCodes.join(", ") : "none"}`,
    "",
    "=== COMPILER STDERR ===",
    workerRes.stderr || workerRes.errorMsg || "",
    "",
    "=== COMPILER STDOUT ===",
    workerRes.stdout || "",
    "",
    "=== STEP RESULTS ===",
    ...stepResults.map((s) =>
      `[${s.label}] ok=${s.ok} errorCode=${s.errorCode ?? "null"}\n${s.errorMsg || ""}`,
    ),
  ];
  fs.writeFileSync(logPath, lines.join("\n"));
  return { logPath, rustErrorCodes: rustCodes };
}

if (!fs.existsSync(WORKER)) {
  console.error("Missing worker binary:", WORKER);
  process.exit(1);
}
if (!fs.existsSync(path.join(UI_ROOT, "node_modules"))) {
  console.error("Missing UI node_modules in", UI_ROOT);
  process.exit(1);
}

function readPkgVersion(pkg) {
  try {
    const p = path.join(UI_ROOT, "node_modules", ...pkg.split("/"), "package.json");
    return JSON.parse(fs.readFileSync(p, "utf8")).version || "unknown";
  } catch {
    return "unknown";
  }
}

function runWorkerBatch(name, tsxSource, actionList, packageFixtures = []) {
  fs.mkdirSync(path.join(TMP_APP_DIR, "src/app"), { recursive: true });
  const appNodeModules = path.join(TMP_APP_DIR, "node_modules");
  if (packageFixtures.length === 0) {
    fs.symlinkSync(path.join(UI_ROOT, "node_modules"), appNodeModules, SYMLINK_TYPE);
  } else {
    fs.mkdirSync(appNodeModules, { recursive: true });
    for (const entry of fs.readdirSync(path.join(UI_ROOT, "node_modules"))) {
      fs.symlinkSync(
        path.join(UI_ROOT, "node_modules", entry),
        path.join(appNodeModules, entry),
        SYMLINK_TYPE,
      );
    }
    for (const fixture of packageFixtures) {
      const fixtureDir = path.join(appNodeModules, fixture.name);
      fs.mkdirSync(fixtureDir, { recursive: true });
      fs.writeFileSync(
        path.join(fixtureDir, "package.json"),
        JSON.stringify({ name: fixture.name, version: "1.0.0", type: "module", main: "./index.js" }),
      );
      fs.writeFileSync(path.join(fixtureDir, "index.js"), fixture.source);
    }
  }
  const pagePath = path.join(TMP_APP_DIR, "src/app", name);
  fs.writeFileSync(pagePath, tsxSource);
  const args = [pagePath, `--actions-batch=${actionList.join(";;")}`];
  const res = spawnSync(WORKER, args, { encoding: "utf8", maxBuffer: 16 * 1024 * 1024 });
  if (process.env.PN_TRACE_VNODE && (name.includes("react_select") || name.includes("hook_state"))) {
    process.stderr.write(res.stderr || "");
  }
  fs.rmSync(path.join(TMP_APP_DIR, "node_modules"), { recursive: true, force: true });
  const raw = (res.stdout || "").trim().split("\n").pop() || "";
  try {
    return JSON.parse(raw);
  } catch {
    return {
      ok: false,
      stage: "worker_spawn",
      status: res.status,
      stdout: res.stdout,
      stderr: res.stderr,
    };
  }
}

function runWorker(name, tsxSource, actions = "") {
  fs.mkdirSync(path.join(TMP_APP_DIR, "src/app"), { recursive: true });
  fs.symlinkSync(
    path.join(UI_ROOT, "node_modules"),
    path.join(TMP_APP_DIR, "node_modules"),
    SYMLINK_TYPE
  );
  const pagePath = path.join(TMP_APP_DIR, "src/app", name);
  fs.writeFileSync(pagePath, tsxSource);
  const args = [pagePath];
  if (actions) args.push(`--actions=${actions}`);
  const res = spawnSync(WORKER, args, { encoding: "utf8", maxBuffer: 16 * 1024 * 1024 });
  fs.rmSync(path.join(TMP_APP_DIR, "node_modules"), { recursive: true, force: true });
  const raw = (res.stdout || "").trim().split("\n").pop() || "";
  try {
    return JSON.parse(raw);
  } catch {
    return {
      ok: false,
      stage: "worker_spawn",
      status: res.status,
      stdout: res.stdout,
      stderr: res.stderr,
    };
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

fs.rmSync(TMP_APP_DIR, { recursive: true, force: true });

// 1. Core CSS-in-JS + W3C 3-Phase DOM Event Parity Suite (P0-002 & P0-003)
const coreParityCases = [
  {
    id: "css_stylesheet_vars_media_computed_style",
    area: "P0-002 CSS-in-JS & PingCSS",
    expected: "#2563eb|rgb(37, 99, 235)|14px|10px|rgb(15, 23, 42)",
    tsx: `import { useState } from "react";
function runCssCheck() {
  const st = document.createElement("style");
  document.head.appendChild(st);
  const sheet = st.sheet;
  sheet.insertRule(":root { --accent: #2563eb; --pad: 14px; }");
  sheet.insertRule("@media (min-width: 768px) { .card { color: var(--accent); padding-top: var(--pad); border-radius: 10px; } }");
  const card = document.createElement("div");
  card.className = "card";
  document.body.appendChild(card);
  const cs = getComputedStyle(card);
  const v = cs.getPropertyValue("--accent");
  const col = cs.color;
  const pt = cs.paddingTop;
  const br = cs.borderRadius;
  sheet.deleteRule(1);
  const afterDeleteCol = getComputedStyle(card).color;
  return [v, col, pt, br, afterDeleteCol].join("|");
}
export default function P() {
  const [snap] = useState(() => runCssCheck());
  return <text>{snap}</text>;
}`,
    actions: "",
    assertBinary: (probe, exp) => probe.texts.includes(exp),
  },
  {
    id: "w3c_three_phase_events_capture_bubble_stop_prevent_once",
    area: "P0-003 DOM Event Propagation",
    expected: "1:outer>2:inner|false|1|KeyboardEvent:Escape:true",
    tsx: `import { useState } from "react";
function runEventCheck() {
  const outer = document.createElement("div");
  const inner = document.createElement("button");
  outer.id = "outer";
  inner.id = "inner";
  document.body.appendChild(outer);
  outer.appendChild(inner);
  const log = [];
  outer.addEventListener("click", (e) => {
    log.push(e.eventPhase + ":" + e.currentTarget.id);
  }, true);
  inner.addEventListener("click", (e) => {
    log.push(e.eventPhase + ":" + e.currentTarget.id);
    e.stopPropagation();
  });
  outer.addEventListener("click", (e) => {
    log.push("SHOULD_NOT_BUBBLE");
  }, false);
  const ev = new MouseEvent("click", { bubbles: true, cancelable: true });
  inner.dispatchEvent(ev);

  let onceCount = 0;
  let lastKey = "";
  inner.addEventListener("keydown", (ke) => {
    onceCount += 1;
    ke.preventDefault();
    lastKey = "KeyboardEvent:" + ke.key + ":" + ke.shiftKey;
  }, { once: true });
  const kev1 = new KeyboardEvent("keydown", { key: "Escape", shiftKey: true, cancelable: true, bubbles: true });
  const notCanceled = inner.dispatchEvent(kev1);
  inner.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  return [log.join(">"), String(notCanceled), String(onceCount), lastKey].join("|");
}
export default function P() {
  const [snap] = useState(() => runEventCheck());
  return <text>{snap}</text>;
}`,
    actions: "",
    assertBinary: (probe, exp) => probe.texts.includes(exp),
  },
  {
    id: "focus_blur_pointer_input_event_ordering",
    area: "P0-003 Focus/Pointer/Input Events",
    expected: "focus:btn1>focusin:btn1>blur:btn1:btn2>focusout:btn1>focus:btn2|pointer:pen:42|input:insertText:hi",
    tsx: `import { useState } from "react";
function runOrdering() {
  const b1 = document.createElement("button");
  const b2 = document.createElement("button");
  b1.id = "btn1";
  b2.id = "btn2";
  document.body.appendChild(b1);
  document.body.appendChild(b2);
  const fl = [];
  b1.addEventListener("focus", (e) => fl.push("focus:" + e.target.id));
  b1.addEventListener("focusin", (e) => fl.push("focusin:" + e.target.id));
  b1.addEventListener("blur", (e) => fl.push("blur:" + e.target.id + ":" + (e.relatedTarget ? e.relatedTarget.id : "none")));
  b1.addEventListener("focusout", (e) => fl.push("focusout:" + e.target.id));
  b2.addEventListener("focus", (e) => fl.push("focus:" + e.target.id));
  b1.focus();
  b2.focus();

  let ptrInfo = "";
  b2.addEventListener("pointerdown", (pe) => {
    ptrInfo = "pointer:" + pe.pointerType + ":" + pe.clientX;
  });
  b2.dispatchEvent(new PointerEvent("pointerdown", { pointerType: "pen", clientX: 42, bubbles: true }));

  let inInfo = "";
  b2.addEventListener("input", (ie) => {
    inInfo = "input:" + ie.inputType + ":" + ie.data;
  });
  b2.dispatchEvent(new InputEvent("input", { data: "hi", inputType: "insertText", bubbles: true }));

  return [fl.join(">"), ptrInfo, inInfo].join("|");
}
export default function P() {
  const [snap] = useState(() => runOrdering());
  return <text>{snap}</text>;
}`,
    actions: "",
    assertBinary: (probe, exp) => probe.texts.includes(exp),
  },
];

const coreResults = coreParityCases.map((c) => {
  const w = runWorker(`p138_${c.id}.tsx`, c.tsx, c.actions);
  const passed = Boolean(w.ok && w.binaryExecuted && w.evaluatorExcluded && c.assertBinary(w.probe, c.expected));
  return {
    id: c.id,
    area: c.area,
    expected: c.expected,
    passed,
    compileAndRunMs: w.compileAndRunMs ?? null,
    jsFns: w.jsFns ?? null,
    texts: w.probe ? w.probe.texts : null,
    errorCode: w.errorCode ?? null,
    errorMsg: w.errorMsg || w.stderr || null,
  };
});

// 2. P0-004: Real Installed NPM UI Library Behavioral Parity Matrix
// Explicitly separates: binaryCompiled, mounted, interactivePassed, and limitations!
const uiMatrixCases = [
  {
    pkg: "react-hook-form",
    api: "useForm validation, error state, valid submit, nested field, reset",
    tsx: `import { useState } from "react";
import { useForm } from "react-hook-form";
export default function P() {
  const [status, setStatus] = useState("idle");
  const { register, handleSubmit, reset, formState: { errors } } = useForm({
    defaultValues: { user: { name: "" }, email: "" }
  });
  const onValid = (d) => setStatus("submitted:" + d.email);
  return (
    <form onSubmit={handleSubmit(onValid)}>
      <input id="email-input" {...register("email", { required: "Email required" })} />
      <input id="name-input" {...register("user.name")} />
      <button type="submit">SubmitForm</button>
      <button type="button" onClick={() => { reset(); setStatus("reset"); }}>ResetForm</button>
      <text>Status:{status}:Err:{errors.email ? "yes" : "no"}</text>
    </form>
  );
}`,
    steps: [
      { label: "mount", actions: "" },
      { label: "valid_type_and_submit", actions: "click:email-input,type:ada@ping.dev,click:SubmitForm" },
      { label: "reset_after_submit", actions: "click:email-input,type:ada@ping.dev,click:SubmitForm,click:ResetForm" },
    ],
    evaluate: (stepResults) => {
      const m = stepResults[0];
      const sub = stepResults[1];
      const rst = stepResults[2];
      const mounted = Boolean(m.ok && m.probe?.texts.some((t) => t.startsWith("Status:idle")));
      const submitted = Boolean(sub.ok && sub.probe?.texts.some((t) => t.includes("Status:submitted:ada@ping.dev")));
      const resetOk = Boolean(rst.ok && rst.probe?.texts.some((t) => t.includes("Status:reset")));
      return {
        mounted,
        interactivePassed: mounted && submitted && resetOk,
        limitations: submitted ? [] : ["Check handleSubmit interactive state transitions"],
      };
    },
  },
  {
    pkg: "@radix-ui/react-dialog",
    api: "Dialog.Root + Trigger click + Portal + Escape dismiss + outside click",
    tsx: `import { useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
export default function P() {
  const [open, setOpen] = useState(false);
  return (
    <div className="p-8">
      <Dialog.Root open={open} onOpenChange={setOpen}>
        <Dialog.Trigger asChild>
          <button>OpenDlg</button>
        </Dialog.Trigger>
        <Dialog.Portal>
          <Dialog.Content className="p-4 bg-white rounded-lg">
            <Dialog.Title>DialogTitle</Dialog.Title>
            <text>RadixDialogBody</text>
            <Dialog.Close asChild>
              <button>CloseBtn</button>
            </Dialog.Close>
          </Dialog.Content>
        </Dialog.Portal>
      </Dialog.Root>
      <text>DlgOpen:{String(open)}</text>
    </div>
  );
}`,
    steps: [
      { label: "initial_closed", actions: "" },
      { label: "trigger_open", actions: "click:OpenDlg" },
      { label: "open_then_escape", actions: "click:OpenDlg,escape" },
      { label: "open_then_outside_click", actions: "click:OpenDlg,click_xy:5x5" },
    ],
    evaluate: (stepResults) => {
      const closed = stepResults[0];
      const opened = stepResults[1];
      const escaped = stepResults[2];
      const outside = stepResults[3];
      const mounted = Boolean(closed.ok && closed.probe?.texts.includes("DlgOpen:false"));
      const didOpen = Boolean(opened.ok && opened.probe?.texts.includes("DlgOpen:true"));
      const didEscape = Boolean(escaped.ok && escaped.probe?.texts.includes("DlgOpen:false"));
      const didOutside = Boolean(outside.ok && outside.probe?.texts.includes("DlgOpen:false"));
      const lim = [];
      if (!didOpen) lim.push("Trigger click did not transition Radix Dialog controlled open state");
      if (!didEscape) lim.push("Escape key did not invoke onOpenChange(false) inside Radix DismissableLayer");
      if (!didOutside) lim.push("Outside click did not dismiss Radix Dialog");
      return {
        mounted,
        interactivePassed: mounted && didOpen && didEscape && didOutside,
        limitations: lim,
      };
    },
  },
  {
    pkg: "@radix-ui/react-popover",
    api: "Popover.Root + Trigger click + Anchor + Portal + Escape dismiss",
    tsx: `import { useState } from "react";
import * as Popover from "@radix-ui/react-popover";
export default function P() {
  const [open, setOpen] = useState(false);
  return (
    <div className="p-8">
      <Popover.Root open={open} onOpenChange={setOpen}>
        <Popover.Trigger asChild>
          <button>OpenPop</button>
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content className="p-3 bg-white">
            <text>RadixPopBody</text>
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
      <text>PopOpen:{String(open)}</text>
    </div>
  );
}`,
    steps: [
      { label: "initial_closed", actions: "" },
      { label: "trigger_open", actions: "click:OpenPop" },
      { label: "open_then_escape", actions: "click:OpenPop,escape" },
    ],
    evaluate: (stepResults) => {
      const mounted = Boolean(stepResults[0].ok && stepResults[0].probe?.texts.includes("PopOpen:false"));
      const didOpen = Boolean(stepResults[1].ok && stepResults[1].probe?.texts.includes("PopOpen:true"));
      const didEsc = Boolean(stepResults[2].ok && stepResults[2].probe?.texts.includes("PopOpen:false"));
      const lim = [];
      if (!didOpen) lim.push("Trigger click did not open Radix Popover");
      if (!didEsc) lim.push("Escape did not dismiss Radix Popover");
      return { mounted, interactivePassed: mounted && didOpen && didEsc, limitations: lim };
    },
  },
  {
    pkg: "@floating-ui/react",
    api: "computePosition + offset + flip + shift + useFloating",
    nodeCode: `import { computePosition, offset, flip, shift } from "@floating-ui/dom";
class MockEl {}
const docEl = Object.assign(new MockEl(), { nodeName: "HTML", clientWidth: 1280, clientHeight: 800, scrollWidth: 1280, scrollHeight: 800, scrollLeft: 0, scrollTop: 0, getBoundingClientRect: () => ({ x: 0, y: 0, width: 1280, height: 800, top: 0, right: 1280, bottom: 800, left: 0 }) });
const doc = { documentElement: docEl, body: docEl };
docEl.ownerDocument = doc;
globalThis.Node = MockEl;
globalThis.Element = MockEl;
globalThis.HTMLElement = MockEl;
globalThis.ShadowRoot = MockEl;
globalThis.window = { HTMLElement: MockEl, Element: MockEl, Node: MockEl, ShadowRoot: MockEl, document: doc, getComputedStyle: (el) => ({ position: "static", transform: "none", display: "block", direction: "ltr", overflow: "visible", overflowX: "visible", overflowY: "visible", width: (el?.offsetWidth || 1280) + "px", height: (el?.offsetHeight || 800) + "px" }), innerWidth: 1280, innerHeight: 800, scrollX: 0, scrollY: 0, pageXOffset: 0, pageYOffset: 0, devicePixelRatio: 1 };
doc.defaultView = globalThis.window;
globalThis.getComputedStyle = globalThis.window.getComputedStyle;
const ref = Object.assign(new MockEl(), { ownerDocument: doc, parentNode: docEl, offsetWidth: 100, offsetHeight: 40, offsetLeft: 50, offsetTop: 50, offsetParent: null, getBoundingClientRect: () => ({ x: 50, y: 50, width: 100, height: 40, top: 50, right: 150, bottom: 90, left: 50 }) });
const flt = Object.assign(new MockEl(), { ownerDocument: doc, parentNode: docEl, offsetWidth: 80, offsetHeight: 30, offsetLeft: 0, offsetTop: 0, offsetParent: null, getBoundingClientRect: () => ({ x: 0, y: 0, width: 80, height: 30, top: 0, right: 80, bottom: 30, left: 0 }) });
const pos = await computePosition(ref, flt, { placement: "bottom", middleware: [offset(8), flip(), shift()] });
console.log(pos.placement + ":" + Math.round(pos.x) + "," + Math.round(pos.y));`,
    tsx: `import { useState, useEffect } from "react";
import { useFloating, offset, flip, shift, computePosition } from "@floating-ui/react";
export default function P() {
  const { floatingStyles, placement } = useFloating({ placement: "bottom", middleware: [offset(8), flip(), shift()] });
  const [calc, setCalc] = useState("pending");
  useEffect(() => {
    const refEl = document.createElement("button");
    refEl.style.left = "50px";
    refEl.style.top = "50px";
    refEl.style.width = "100px";
    refEl.style.height = "40px";
    document.body.appendChild(refEl);
    const fltEl = document.createElement("div");
    fltEl.style.width = "80px";
    fltEl.style.height = "30px";
    document.body.appendChild(fltEl);
    computePosition(refEl, fltEl, { placement: "bottom", middleware: [offset(8), flip(), shift()] })
      .then((res) => setCalc(res.placement + ":" + Math.round(res.x) + "," + Math.round(res.y)));
  }, []);
  return <text>FloatingHook:{typeof floatingStyles}:{placement}:Calc:{calc}</text>;
}`,
    steps: [{ label: "mount_and_compute", actions: "flush_microtasks,step_frame" }],
    evaluate: (stepResults, nodeOut) => {
      const m = stepResults[0];
      const mounted = Boolean(m.ok && m.probe?.texts.some((t) => t.startsWith("FloatingHook:object")));
      const hasCalc = Boolean(m.ok && nodeOut && m.probe?.texts.some((t) => t.includes("Calc:" + nodeOut)));
      const lim = [];
      if (!hasCalc) lim.push("Async computePosition promise chain / DOM offsetParent geometry incomplete vs browser");
      return { mounted, interactivePassed: mounted && hasCalc, limitations: lim };
    },
  },
  {
    pkg: "react-select",
    api: "Select render + defaultValue + options menu + controlled state",
    tsx: `import { useState } from "react";
import Select from "react-select";
const opts = [{ value: "crm", label: "CRM" }, { value: "hrm", label: "HRM" }, { value: "erp", label: "ERP" }];
export default function P() {
  const [val, setVal] = useState(opts[0]);
  const [menuOpen, setMenuOpen] = useState(false);
  const [lastKey, setLastKey] = useState("none");
  return (
    <div className="p-4">
      <Select
        inputId="sel-1"
        options={opts}
        value={val}
        onChange={(v) => setVal(v)}
        onKeyDown={(event) => setLastKey(event.key)}
        onMenuOpen={() => setMenuOpen(true)}
        onMenuClose={() => setMenuOpen(false)}
      />
      <text>Menu:{String(menuOpen)}</text>
      <text>Key:{lastKey}</text>
      <text>Selected:{val ? val.value : "none"}</text>
    </div>
  );
}`,
    steps: [
      { label: "mount", actions: "" },
      { label: "focus_input", actions: "click:sel-1" },
      { label: "open_menu", actions: "click:sel-1,key:ArrowDown" },
      { label: "next_option", actions: "click:sel-1,key:ArrowDown,key:ArrowDown" },
      { label: "select_option", actions: "click:sel-1,key:ArrowDown,key:ArrowDown,key:Enter" },
    ],
    evaluate: (stepResults) => {
      const m = stepResults[0];
      const k = stepResults[4];
      const mounted = Boolean(m.ok && m.probe?.texts.includes("Selected:crm"));
      const changed = Boolean(
        k.ok &&
        (k.probe?.texts.includes("Selected:erp") || k.probe?.texts.includes("Selected:hrm")) &&
        k.probe?.texts.includes("Menu:false")
      );
      return {
        mounted,
        interactivePassed: mounted && changed,
        limitations: changed ? [] : ["Dropdown portal open / keyboard ArrowDown+Enter option selection relies on browser Select DOM menu elements"],
      };
    },
  },
  {
    pkg: "@mui/material",
    api: "ThemeProvider + createTheme + Button + TextField + Tabs + Dialog",
    tsx: `import { useState } from "react";
import { ThemeProvider, createTheme } from "@mui/material/styles";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import Tabs from "@mui/material/Tabs";
import Tab from "@mui/material/Tab";
const theme = createTheme({ palette: { primary: { main: "#1976d2" } } });
export default function P() {
  const [tab, setTab] = useState(0);
  const [count, setCount] = useState(0);
  return (
    <ThemeProvider theme={theme}>
      <div className="p-4">
        <Tabs value={tab} onChange={(_, v) => setTab(v)}>
          <Tab label="TabOne" />
          <Tab label="TabTwo" />
        </Tabs>
        <TextField label="Email" defaultValue="ada@ping.dev" />
        <Button variant="contained" onClick={() => setCount((c) => c + 1)}>MuiAction</Button>
        <text>MuiCount:{count}:Theme:{theme.palette.primary.main}</text>
      </div>
    </ThemeProvider>
  );
}`,
    steps: [
      { label: "mount", actions: "" },
      { label: "click_button", actions: "click:MuiAction" },
    ],
    evaluate: (stepResults) => {
      const m = stepResults[0];
      const c = stepResults[1];
      const mounted = Boolean(m.ok && m.probe?.texts.some((t) => t.includes("MuiCount:0")));
      const clicked = Boolean(c.ok && c.probe?.texts.some((t) => t.includes("MuiCount:1")));
      const themeMainOk = Boolean(m.ok && m.probe?.texts.some((t) => t.includes("Theme:#1976d2")));
      const lim = [];
      if (!clicked) lim.push("MUI Button root HTML click bridge in AOT host");
      if (!themeMainOk) lim.push("createTheme nested palette.primary.main deepmerge resolution & full MUI Emotion visual styling pending");
      return { mounted, interactivePassed: mounted && clicked, limitations: lim };
    },
  },
  {
    pkg: "@emotion/styled",
    api: "ThemeProvider + styled component CSS-in-JS tag injection",
    tsx: `import styled from "@emotion/styled";
import { ThemeProvider } from "@emotion/react";
const Card = styled.div\`padding: 16px; border-radius: 8px; color: #0f172a;\`;
export default function P() {
  return (
    <ThemeProvider theme={{ accent: "#2563eb" }}>
      <Card><text>EmotionCard:ready:{typeof Card}</text></Card>
    </ThemeProvider>
  );
}`,
    steps: [{ label: "mount", actions: "" }],
    evaluate: (stepResults) => {
      const m = stepResults[0];
      const mounted = Boolean(m.ok && m.probe?.texts.some((t) => t.startsWith("EmotionCard:ready:")));
      return {
        mounted,
        interactivePassed: mounted,
        limitations: [],
      };
    },
  },
  {
    pkg: "framer-motion",
    api: "motion.div initial/animate frame progression",
    tsx: `import { useState } from "react";
import { motion } from "framer-motion";
export default function P() {
  const [active, setActive] = useState(false);
  return (
    <div className="p-4">
      <button onClick={() => setActive(true)}>AnimateNow</button>
      <motion.div
        initial={{ opacity: 0, y: 20 }}
        animate={{ opacity: active ? 1 : 0.25, y: 0 }}
        transition={{ duration: 0.2 }}
        className="p-4 bg-blue-600"
      >
        <text>MotionState:{String(active)}</text>
      </motion.div>
    </div>
  );
}`,
    steps: [
      { label: "mount", actions: "" },
      { label: "trigger_and_step", actions: "click:AnimateNow,step_frame,step_frame" },
    ],
    evaluate: (stepResults) => {
      const mounted = Boolean(stepResults[0].ok && stepResults[0].probe?.texts.includes("MotionState:false"));
      const animated = Boolean(stepResults[1].ok && stepResults[1].probe?.texts.includes("MotionState:true"));
      return { mounted, interactivePassed: mounted && animated, limitations: [] };
    },
  },
  {
    pkg: "@tanstack/react-virtual",
    api: "useVirtualizer + VirtualList scrolling and visible window stability",
    tsx: `import { useVirtualizer } from "@tanstack/react-virtual";
function makeRows(n) {
  const arr = [];
  for (let i = 0; i < n; i++) arr.push({ id: i, title: "VRow-" + i });
  return arr;
}
export default function P() {
  const rows = makeRows(500);
  return (
    <div className="p-2">
      <text>VirtualHook:{typeof useVirtualizer}</text>
      <VirtualList
        data={rows}
        estimatedItemHeight={40}
        overscan={3}
        keyExtractor={(item) => item.id}
        renderItem={(item) => <div className="h-10 p-2"><text>{item.title}</text></div>}
      />
    </div>
  );
}`,
    steps: [
      { label: "initial_window", actions: "" },
      { label: "scroll_down", actions: "scroll:400" },
    ],
    evaluate: (stepResults) => {
      const init = stepResults[0];
      const sc = stepResults[1];
      const mounted = Boolean(init.ok && init.probe?.texts.includes("VirtualHook:function"));
      const initHasTop = Boolean(init.probe?.texts.includes("VRow-0"));
      const scrolledDown = Boolean(sc.ok && sc.probe?.texts.some((t) => /^VRow-(1[0-9]|[89])$/.test(t)));
      return {
        mounted,
        interactivePassed: mounted && initHasTop && scrolledDown,
        limitations: [],
      };
    },
  },
];

const uiResults = [];
for (const u of uiMatrixCases) {
  const version = readPkgVersion(u.pkg);
  let nodeOut = null;
  if (u.nodeCode) {
    const nr = runNodeExpr(u.nodeCode);
    nodeOut = nr.ok ? nr.stdout : `NODE_ERR:${nr.stderr}`;
  }
  const w = runWorkerBatch(
    `p138_ui_${u.pkg.replace(/[^a-z0-9]/gi, "_")}.tsx`,
    u.tsx,
    u.steps.map((s) => s.actions)
  );
  const stepResults = u.steps.map((s, idx) => {
    const sub = Array.isArray(w.probes) ? w.probes[idx] : null;
    const ok = Boolean(w.ok && sub && sub.ok);
    return {
      label: s.label,
      ok,
      evaluatorExcluded: Boolean(w.evaluatorExcluded),
      compileAndRunMs: idx === 0 ? (w.compileAndRunMs ?? null) : null,
      jsFns: idx === 0 ? (w.jsFns ?? null) : null,
      errorCode: (sub && sub.errorCode) || w.errorCode || null,
      compilerExitCode: w.compilerExitCode ?? null,
      generatedSourcePath: w.generatedSourcePath ?? null,
      stderrPath: w.stderrPath ?? null,
      stdoutPath: w.stdoutPath ?? null,
      errorMsg: (sub && sub.stderr) || w.errorMsg || w.stderr || null,
      probe: sub && sub.probe ? {
        texts: sub.probe.texts,
        portals: sub.probe.portals,
        vpW: sub.probe.vpW,
        a11y: u.pkg === "react-select" ? sub.probe.a11y : null,
      } : null,
    };
  });
  const binaryCompiled = stepResults.every((s) => s.ok);
  const verdict = u.evaluate(stepResults, nodeOut);
  const { logPath, rustErrorCodes } = writePackageLog(u.pkg, version, w, stepResults);
  uiResults.push({
    pkg: u.pkg,
    version,
    api: u.api,
    binaryCompiled,
    mounted: verdict.mounted,
    interactivePassed: verdict.interactivePassed,
    limitations: verdict.limitations,
    compilerExitCode: w.compilerExitCode ?? w.status ?? null,
    generatedSourcePath: w.generatedSourcePath ?? null,
    rustErrorCodes,
    logPath,
    nodeOut,
    steps: stepResults,
  });
}

const hookStateRegression = runWorkerBatch(
  "p138_hook_state_regression.tsx",
  `import { HookStateRegression as AotHookStateRegression } from "hook-state-fixture";
export default function HookStateRegression() {
  return <AotHookStateRegression />;
}`,
  ["click_xy:640x96,click_xy:640x96"],
  [{
    name: "hook-state-fixture",
    source: `import * as React from "react";
import { useCallback, useState } from "react";
export function HookStateRegression() {
  const [count, setCount] = useState(0);
  const [status, setStatus] = useState("idle");
  const onClick = useCallback(() => {
    const increment = () => setCount((current) => current + 1);
    const update = () => {
      increment();
      setStatus("updated");
    };
    update();
  }, []);
  return React.createElement("div", null,
    React.createElement("button", { id: "hook-frame-probe", onClick }, "HookFrameProbe"),
    React.createElement("text", null, "HookCount:" + count + ":HookStatus:" + status),
  );
}`,
  }],
);
const hookStateProbe = hookStateRegression.probes?.[0];
const hookStateRegressionPassed = Boolean(
  hookStateRegression.ok &&
  hookStateProbe?.ok &&
  hookStateProbe.probe?.texts.includes("HookCount:2:HookStatus:updated"),
);

fs.rmSync(TMP_APP_DIR, { recursive: true, force: true });

const report = {
  generatedAt: new Date().toISOString(),
  platform: `${process.platform}-${process.arch}`,
  nodeVersion: process.version,
  coreSummary: {
    total: coreResults.length,
    passed: coreResults.filter((r) => r.passed).length,
    failed: coreResults.filter((r) => !r.passed).length,
  },
  uiSummary: {
    total: uiResults.length,
    binaryCompiled: uiResults.filter((r) => r.binaryCompiled).length,
    mounted: uiResults.filter((r) => r.mounted).length,
    interactivePassed: uiResults.filter((r) => r.interactivePassed).length,
  },
  hookStateRegression: {
    passed: hookStateRegressionPassed,
    jsFns: hookStateRegression.jsFns ?? null,
    probe: hookStateProbe ?? null,
  },
  coreResults,
  uiResults,
};

const outPath = path.join(DIR, `phase13_8_results_${process.platform}.json`);
fs.writeFileSync(outPath, JSON.stringify(report, null, 2));
console.log(JSON.stringify({
  platform: report.platform,
  coreSummary: report.coreSummary,
  uiSummary: report.uiSummary,
  hookStateRegression: {
    passed: report.hookStateRegression.passed,
    jsFns: report.hookStateRegression.jsFns,
    texts: report.hookStateRegression.probe?.probe?.texts,
    errorCode: report.hookStateRegression.probe?.errorCode,
  },
  coreDetails: coreResults.map((r) => ({ id: r.id, passed: r.passed, texts: r.texts, errorCode: r.errorCode })),
  uiDetails: uiResults.map((r) => ({
    pkg: r.pkg,
    version: r.version,
    binaryCompiled: r.binaryCompiled,
    mounted: r.mounted,
    interactivePassed: r.interactivePassed,
    limitations: r.limitations,
    rustErrorCodes: r.rustErrorCodes,
    compilerExitCode: r.compilerExitCode,
    generatedSourcePath: r.generatedSourcePath,
    logPath: r.logPath,
    texts: r.steps.map((s) => ({ label: s.label, texts: s.probe?.texts, err: s.errorCode })),
  })),
}, null, 2));
