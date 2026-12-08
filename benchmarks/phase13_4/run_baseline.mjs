import fs from "fs";
import path from "path";
import { spawnSync } from "child_process";

const ROOT = "/private/tmp/pn_phase13_4";
const tsConfigPath = path.join(ROOT, "tsconfig.json");
const WORKER = "/private/tmp/pn_phase13_4/aot_worker/target/release/aot-worker";
const DEPS_CHECK = JSON.parse(fs.readFileSync(path.join(ROOT, "deps_check.json"), "utf8"));
const PKG_JSON = JSON.parse(fs.readFileSync(path.join(ROOT, "package.json"), "utf8"));

const depsByPkg = new Map();
for (const entry of DEPS_CHECK.packages || []) {
  depsByPkg.set(entry.name, entry);
}

// 100 packages across exact 12 categories (10+5+10+10+10+10+5+10+10+10+5+5 = 100), excluding Phase 13.3 20 packages.
const CASES = [
  // 1. JavaScript utilities (10)
  {
    pkg: "remeda", category: "JS Utilities", mode: "node",
    tsx: `import * as R from "remeda";\nexport default function P() { return <p>{R.chunk(["a","b","c"], 2).length}</p>; }`,
    node: `import * as R from "remeda"; console.log(String(R.chunk(["a","b","c"], 2).length));`
  },
  {
    pkg: "es-toolkit", category: "JS Utilities", mode: "node",
    tsx: `import { chunk } from "es-toolkit";\nexport default function P() { return <p>{chunk(["a","b","c"], 2).length}</p>; }`,
    node: `import { chunk } from "es-toolkit"; console.log(String(chunk(["a","b","c"], 2).length));`
  },
  {
    pkg: "radash", category: "JS Utilities", mode: "node",
    tsx: `import { camel } from "radash";\nexport default function P() { return <p>{camel("hello_world")}</p>; }`,
    node: `import { camel } from "radash"; console.log(String(camel("hello_world")));`
  },
  {
    pkg: "rambda", category: "JS Utilities", mode: "node",
    tsx: `import { addProp } from "rambda";\nexport default function P() { return <p>{(addProp("b", 2, { a: 1 }) as any).b}</p>; }`,
    node: `import { addProp } from "rambda"; console.log(String(addProp("b", 2, { a: 1 }).b));`
  },
  {
    pkg: "nanoid", category: "JS Utilities", mode: "node",
    tsx: `import { nanoid } from "nanoid";\nexport default function P() { return <p>{nanoid(10).length}</p>; }`,
    node: `import { nanoid } from "nanoid"; console.log(String(nanoid(10).length));`
  },
  {
    pkg: "clsx", category: "JS Utilities", mode: "node",
    tsx: `import clsx from "clsx";\nexport default function P() { return <p>{clsx("a", false && "b", "c")}</p>; }`,
    node: `import clsx from "clsx"; console.log(String(clsx("a", false && "b", "c")));`
  },
  {
    pkg: "classnames", category: "JS Utilities", mode: "node",
    tsx: `import classNames from "classnames";\nexport default function P() { return <p>{classNames("a", { b: true, c: false })}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const classNames = req("classnames"); console.log(String(classNames("a", { b: true, c: false })));`
  },
  {
    pkg: "tailwind-merge", category: "JS Utilities", mode: "node",
    tsx: `import { twMerge } from "tailwind-merge";\nexport default function P() { return <p>{twMerge("px-2 px-4")}</p>; }`,
    node: `import { twMerge } from "tailwind-merge"; console.log(String(twMerge("px-2 px-4")));`
  },
  {
    pkg: "deepmerge", category: "JS Utilities", mode: "node",
    tsx: `import deepmerge from "deepmerge";\nexport default function P() { const m = deepmerge({ a: 1 }, { b: 2 }); return <p>{(m as any).b}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const deepmerge = req("deepmerge"); console.log(String(deepmerge({ a: 1 }, { b: 2 }).b));`
  },
  {
    pkg: "klona", category: "JS Utilities", mode: "node",
    tsx: `import { klona } from "klona";\nexport default function P() { return <p>{klona({ a: { b: 9 } }).a.b}</p>; }`,
    node: `import { klona } from "klona"; console.log(String(klona({ a: { b: 9 } }).a.b));`
  },

  // 2. Date & Time (5)
  {
    pkg: "dayjs", category: "Date & Time", mode: "node",
    tsx: `import dayjs from "dayjs";\nexport default function P() { return <p>{dayjs("2026-01-01T00:00:00Z").add(5, "day").format("YYYY-MM-DD")}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const dayjs = req("dayjs"); console.log(dayjs("2026-01-01T00:00:00Z").add(5, "day").format("YYYY-MM-DD"));`
  },
  {
    pkg: "luxon", category: "Date & Time", mode: "node",
    tsx: `import { DateTime } from "luxon";\nexport default function P() { return <p>{DateTime.fromISO("2026-01-01T00:00:00Z", { zone: "utc" }).plus({ days: 5 }).toISODate()}</p>; }`,
    node: `import { DateTime } from "luxon"; console.log(DateTime.fromISO("2026-01-01T00:00:00Z", { zone: "utc" }).plus({ days: 5 }).toISODate());`
  },
  {
    pkg: "ms", category: "Date & Time", mode: "node",
    tsx: `import ms from "ms";\nexport default function P() { return <p>{ms("2 days")}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const ms = req("ms"); console.log(String(ms("2 days")));`
  },
  {
    pkg: "chrono-node", category: "Date & Time", mode: "node",
    tsx: `import * as chrono from "chrono-node";\nexport default function P() { return <p>{chrono.parseDate("2026-05-10")?.getUTCFullYear()}</p>; }`,
    node: `import * as chrono from "chrono-node"; console.log(String(chrono.parseDate("2026-05-10")?.getUTCFullYear()));`
  },
  {
    pkg: "spacetime", category: "Date & Time", mode: "node",
    tsx: `import spacetime from "spacetime";\nexport default function P() { return <p>{spacetime("2026-01-01", "UTC").add(5, "days").format("iso-short")}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const spacetime = req("spacetime"); console.log(spacetime("2026-01-01", "UTC").add(5, "days").format("iso-short"));`
  },

  // 3. Networking & HTTP (10)
  {
    pkg: "ofetch", category: "Networking & HTTP", mode: "fetch",
    tsx: `import { ofetch } from "ofetch";\nexport default function P() { return <p>{typeof ofetch}</p>; }`,
    node: `import { ofetch } from "ofetch"; console.log(typeof ofetch);`
  },
  {
    pkg: "superagent", category: "Networking & HTTP", mode: "fetch",
    tsx: `import superagent from "superagent";\nexport default function P() { return <p>{typeof superagent.get}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const s = req("superagent"); console.log(typeof s.get);`
  },
  {
    pkg: "cross-fetch", category: "Networking & HTTP", mode: "fetch",
    tsx: `import fetch from "cross-fetch";\nexport default function P() { return <p>{typeof fetch}</p>; }`,
    node: `import fetch from "cross-fetch"; console.log(typeof fetch);`
  },
  {
    pkg: "isomorphic-fetch", category: "Networking & HTTP", mode: "webdom",
    tsx: `import "isomorphic-fetch";\nexport default function P() { return <p>ok</p>; }`,
    node: `console.log("browser/node-fetch polyfill side-effect");`
  },
  {
    pkg: "wretch", category: "Networking & HTTP", mode: "fetch",
    tsx: `import wretch from "wretch";\nexport default function P() { return <p>{typeof wretch}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const w = req("wretch").default || req("wretch"); console.log(typeof w);`
  },
  {
    pkg: "swr", category: "Networking & HTTP", mode: "hook",
    tsx: `import useSWR from "swr";\nexport default function P() { const { isLoading } = useSWR("/api/health"); return <p>{String(isLoading)}</p>; }`,
    node: `console.log("React hook: requires async fetch/cache + React hook bridge");`
  },
  {
    pkg: "@tanstack/react-query", category: "Networking & HTTP", mode: "hook",
    tsx: `import { QueryClient } from "@tanstack/react-query";\nexport default function P() { const qc = new QueryClient(); return <p>{typeof qc.getQueryData}</p>; }`,
    node: `import { QueryClient } from "@tanstack/react-query"; const qc = new QueryClient(); console.log(typeof qc.getQueryData);`
  },
  {
    pkg: "qs", category: "Networking & HTTP", mode: "node",
    tsx: `import qs from "qs";\nexport default function P() { return <p>{qs.stringify({ a: 1, b: "x" })}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const qs = req("qs"); console.log(qs.stringify({ a: 1, b: "x" }));`
  },
  {
    pkg: "query-string", category: "Networking & HTTP", mode: "node",
    tsx: `import queryString from "query-string";\nexport default function P() { return <p>{queryString.stringify({ a: 1, b: "x" })}</p>; }`,
    node: `import queryString from "query-string"; console.log(queryString.stringify({ a: 1, b: "x" }));`
  },
  {
    pkg: "eventsource-parser", category: "Networking & HTTP", mode: "node",
    tsx: `import { createParser } from "eventsource-parser";\nfunction testSse() { let evt = ""; const p = createParser({ onEvent: (e) => { evt = e.data; } }); p.feed("data: hello\\n\\n"); return evt; }\nexport default function P() { return <p>{testSse()}</p>; }`,
    node: `import { createParser } from "eventsource-parser"; let evt = ""; const p = createParser({ onEvent: (e) => { evt = e.data; } }); p.feed("data: hello\\n\\n"); console.log(evt);`
  },

  // 4. State Management (10)
  {
    pkg: "jotai", category: "State Management", mode: "node",
    tsx: `import { atom, createStore } from "jotai";\nfunction runJotai() { const a = atom(5); const s = createStore(); return s.get(a); }\nexport default function P() { return <p>{runJotai()}</p>; }`,
    node: `import { atom, createStore } from "jotai"; const a = atom(5); const s = createStore(); console.log(String(s.get(a)));`
  },
  {
    pkg: "valtio", category: "State Management", mode: "proxy",
    tsx: `import { proxy } from "valtio";\nexport default function P() { const s = proxy({ count: 3 }); return <p>{s.count}</p>; }`,
    node: `import { proxy } from "valtio"; const s = proxy({ count: 3 }); console.log(String(s.count));`
  },
  {
    pkg: "mobx", category: "State Management", mode: "node",
    tsx: `import { observable } from "mobx";\nexport default function P() { const s = observable({ count: 4 }); return <p>{s.count}</p>; }`,
    node: `import { observable } from "mobx"; const s = observable({ count: 4 }); console.log(String(s.count));`
  },
  {
    pkg: "nanostores", category: "State Management", mode: "node",
    tsx: `import { atom } from "nanostores";\nfunction runNano() { const a = atom(7); a.set(9); return a.get(); }\nexport default function P() { return <p>{runNano()}</p>; }`,
    node: `import { atom } from "nanostores"; const a = atom(7); a.set(9); console.log(String(a.get()));`
  },
  {
    pkg: "xstate", category: "State Management", mode: "node",
    tsx: `import { createMachine, createActor } from "xstate";\nfunction runXs() { const m = createMachine({ initial: "idle", states: { idle: { on: { GO: "done" } }, done: {} } }); const a = createActor(m).start(); a.send({ type: "GO" }); return a.getSnapshot().value; }\nexport default function P() { return <p>{String(runXs())}</p>; }`,
    node: `import { createMachine, createActor } from "xstate"; const m = createMachine({ initial: "idle", states: { idle: { on: { GO: "done" } }, done: {} } }); const a = createActor(m).start(); a.send({ type: "GO" }); console.log(String(a.getSnapshot().value));`
  },
  {
    pkg: "immer", category: "State Management", mode: "proxy",
    tsx: `import { produce } from "immer";\nexport default function P() { const n = produce({ count: 1 }, (d) => { d.count += 2; }); return <p>{n.count}</p>; }`,
    node: `import { produce } from "immer"; console.log(String(produce({ count: 1 }, (d) => { d.count += 2; }).count));`
  },
  {
    pkg: "redux", category: "State Management", mode: "node",
    tsx: `import { createStore } from "redux";\nfunction runRedux() { const s = createStore((st: { v: number } = { v: 1 }, a: { type: string }) => a.type === "INC" ? { v: st.v + 1 } : st); s.dispatch({ type: "INC" }); return s.getState().v; }\nexport default function P() { return <p>{runRedux()}</p>; }`,
    node: `import { createStore } from "redux"; const s = createStore((st = { v: 1 }, a) => a.type === "INC" ? { v: st.v + 1 } : st); s.dispatch({ type: "INC" }); console.log(String(s.getState().v));`
  },
  {
    pkg: "effector", category: "State Management", mode: "node",
    tsx: `import { createStore, createEvent } from "effector";\nfunction runEff() { const inc = createEvent<number>(); const st = createStore(2).on(inc, (s, n) => s + n); inc(3); return st.getState(); }\nexport default function P() { return <p>{runEff()}</p>; }`,
    node: `import { createStore, createEvent } from "effector"; const inc = createEvent(); const st = createStore(2).on(inc, (s, n) => s + n); inc(3); console.log(String(st.getState()));`
  },
  {
    pkg: "use-immer", category: "State Management", mode: "hook",
    tsx: `import { useImmer } from "use-immer";\nexport default function P() { const [st] = useImmer({ v: 1 }); return <p>{st.v}</p>; }`,
    node: `console.log("React hook: requires useImmer/immer Proxy");`
  },
  {
    pkg: "@tanstack/store", category: "State Management", mode: "node",
    tsx: `import { Store } from "@tanstack/store";\nfunction runTs() { const s = new Store(4); s.setState((p) => p + 3); return s.state; }\nexport default function P() { return <p>{runTs()}</p>; }`,
    node: `import { Store } from "@tanstack/store"; const s = new Store(4); s.setState((p) => p + 3); console.log(String(s.state));`
  },

  // 5. React Hooks (10)
  {
    pkg: "usehooks-ts", category: "React Hooks", mode: "hook",
    tsx: `import { useCounter } from "usehooks-ts";\nexport default function P() { const { count } = useCounter(3); return <p>{count}</p>; }`,
    node: `console.log("React hook library (count=3)");`
  },
  {
    pkg: "ahooks", category: "React Hooks", mode: "hook",
    tsx: `import { useBoolean } from "ahooks";\nexport default function P() { const [state] = useBoolean(true); return <p>{String(state)}</p>; }`,
    node: `console.log("React hook library (state=true)");`
  },
  {
    pkg: "use-debounce", category: "React Hooks", mode: "hook",
    tsx: `import { useDebounce } from "use-debounce";\nexport default function P() { const [val] = useDebounce("abc", 100); return <p>{val}</p>; }`,
    node: `console.log("React hook library (val=abc)");`
  },
  {
    pkg: "@uidotdev/usehooks", category: "React Hooks", mode: "hook",
    tsx: `import { useCounter } from "@uidotdev/usehooks";\nexport default function P() { const [count] = useCounter(5); return <p>{count}</p>; }`,
    node: `console.log("React hook library (count=5)");`
  },
  {
    pkg: "react-intersection-observer", category: "React Hooks", mode: "webdom",
    tsx: `import { useInView } from "react-intersection-observer";\nexport default function P() { const { inView } = useInView(); return <p>{String(inView)}</p>; }`,
    node: `console.log("Browser IntersectionObserver DOM hook");`
  },
  {
    pkg: "react-use-websocket", category: "React Hooks", mode: "webdom",
    tsx: `import { ReadyState } from "react-use-websocket";\nexport default function P() { return <p>{ReadyState.OPEN}</p>; }`,
    node: `console.log("React browser WebSocket hook");`
  },
  {
    pkg: "@mantine/hooks", category: "React Hooks", mode: "hook",
    tsx: `import { clamp } from "@mantine/hooks";\nexport default function P() { return <p>{clamp(15, 0, 10)}</p>; }`,
    node: `import { clamp } from "@mantine/hooks"; console.log(String(clamp(15, 0, 10)));`
  },
  {
    pkg: "react-error-boundary", category: "React Hooks", mode: "hook",
    tsx: `import { ErrorBoundary } from "react-error-boundary";\nexport default function P() { return <ErrorBoundary fallback={<p>err</p>}><p>ok</p></ErrorBoundary>; }`,
    node: `console.log("React class/hook ErrorBoundary component");`
  },
  {
    pkg: "react-hotkeys-hook", category: "React Hooks", mode: "webdom",
    tsx: `import { useHotkeys } from "react-hotkeys-hook";\nexport default function P() { useHotkeys("ctrl+k", () => {}); return <p>keys</p>; }`,
    node: `console.log("Browser KeyboardEvent DOM hook");`
  },
  {
    pkg: "use-local-storage-state", category: "React Hooks", mode: "webdom",
    tsx: `import useLocalStorageState from "use-local-storage-state";\nexport default function P() { const [v] = useLocalStorageState("k", { defaultValue: 4 }); return <p>{v}</p>; }`,
    node: `console.log("Browser localStorage DOM hook");`
  },

  // 6. Forms & Validation (10)
  {
    pkg: "formik", category: "Forms & Validation", mode: "hook",
    tsx: `import { Formik } from "formik";\nexport default function P() { return <Formik initialValues={{ a: 1 }} onSubmit={() => {}}><p>form</p></Formik>; }`,
    node: `console.log("React form context component");`
  },
  {
    pkg: "valibot", category: "Forms & Validation", mode: "node",
    tsx: `import * as v from "valibot";\nexport default function P() { const S = v.object({ a: v.pipe(v.string(), v.minLength(2)) }); return <p>{String(v.safeParse(S, { a: "ok" }).success)}</p>; }`,
    node: `import * as v from "valibot"; const S = v.object({ a: v.pipe(v.string(), v.minLength(2)) }); console.log(String(v.safeParse(S, { a: "ok" }).success));`
  },
  {
    pkg: "joi", category: "Forms & Validation", mode: "node",
    tsx: `import Joi from "joi";\nexport default function P() { const S = Joi.object({ a: Joi.string().min(2).required() }); return <p>{String(!S.validate({ a: "ok" }).error)}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const Joi = req("joi"); const S = Joi.object({ a: Joi.string().min(2).required() }); console.log(String(!S.validate({ a: "ok" }).error));`
  },
  {
    pkg: "ajv", category: "Forms & Validation", mode: "node",
    tsx: `import Ajv from "ajv";\nfunction runAjv() { const ajv = new Ajv(); const validate = ajv.compile({ type: "object", properties: { a: { type: "number" } }, required: ["a"] }); return validate({ a: 1 }); }\nexport default function P() { return <p>{String(runAjv())}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const Ajv = req("ajv"); const ajv = new Ajv(); const v = ajv.compile({ type: "object", properties: { a: { type: "number" } }, required: ["a"] }); console.log(String(v({ a: 1 })));`
  },
  {
    pkg: "superstruct", category: "Forms & Validation", mode: "node",
    tsx: `import { object, string, is } from "superstruct";\nexport default function P() { const S = object({ a: string() }); return <p>{String(is({ a: "ok" }, S))}</p>; }`,
    node: `import { object, string, is } from "superstruct"; const S = object({ a: string() }); console.log(String(is({ a: "ok" }, S)));`
  },
  {
    pkg: "arktype", category: "Forms & Validation", mode: "node",
    tsx: `import { type } from "arktype";\nfunction runArk() { const User = type({ name: "string" }); const out = User({ name: "Ada" }); return !(out instanceof type.errors); }\nexport default function P() { return <p>{String(runArk())}</p>; }`,
    node: `import { type } from "arktype"; const User = type({ name: "string" }); const out = User({ name: "Ada" }); console.log(String(!(out instanceof type.errors)));`
  },
  {
    pkg: "class-validator", category: "Forms & Validation", mode: "node",
    tsx: `import { isEmail } from "class-validator";\nexport default function P() { return <p>{String(isEmail("a@b.com"))}</p>; }`,
    node: `import { isEmail } from "class-validator"; console.log(String(isEmail("a@b.com")));`
  },
  {
    pkg: "@conform-to/react", category: "Forms & Validation", mode: "proxy",
    tsx: `import { useForm } from "@conform-to/react";\nexport default function P() { const [form] = useForm({}); return <p>{typeof form}</p>; }`,
    node: `console.log("Browser DOM form + Proxy metadata");`
  },
  {
    pkg: "final-form", category: "Forms & Validation", mode: "node",
    tsx: `import { createForm } from "final-form";\nfunction runFf() { const f = createForm({ initialValues: { a: 3 }, onSubmit: () => {} }); return f.getState().values.a; }\nexport default function P() { return <p>{runFf()}</p>; }`,
    node: `import { createForm } from "final-form"; const f = createForm({ initialValues: { a: 3 }, onSubmit: () => {} }); console.log(String(f.getState().values.a));`
  },
  {
    pkg: "react-final-form", category: "Forms & Validation", mode: "hook",
    tsx: `import { Form } from "react-final-form";\nexport default function P() { return <Form onSubmit={() => {}} render={() => <p>ok</p>} />; }`,
    node: `console.log("React form wrapper component");`
  },

  // 7. Animation (5)
  {
    pkg: "gsap", category: "Animation", mode: "webdom",
    tsx: `import gsap from "gsap";\nexport default function P() { return <p>{typeof gsap.to}</p>; }`,
    node: `console.log("Browser DOM animation engine");`
  },
  {
    pkg: "animejs", category: "Animation", mode: "webdom",
    tsx: `import { animate } from "animejs";\nexport default function P() { return <p>{typeof animate}</p>; }`,
    node: `console.log("Browser DOM/SVG animation engine");`
  },
  {
    pkg: "motion", category: "Animation", mode: "webdom",
    tsx: `import { motion } from "motion/react";\nexport default function P() { return <motion.div><p>hi</p></motion.div>; }`,
    node: `console.log("React DOM motion runtime");`
  },
  {
    pkg: "@formkit/auto-animate", category: "Animation", mode: "webdom",
    tsx: `import autoAnimate from "@formkit/auto-animate";\nexport default function P() { return <p>{typeof autoAnimate}</p>; }`,
    node: `console.log("Browser MutationObserver DOM animation");`
  },
  {
    pkg: "canvas-confetti", category: "Animation", mode: "webdom",
    tsx: `import confetti from "canvas-confetti";\nexport default function P() { return <p>{typeof confetti}</p>; }`,
    node: `console.log("HTMLCanvasElement DOM confetti");`
  },

  // 8. UI Components (10)
  {
    pkg: "lucide-react", category: "UI Components", mode: "svg_adapter",
    tsx: `import { Home } from "lucide-react";\nexport default function P() { return <Home size={24} />; }`,
    node: `console.log("SVG vector icon adapter");`
  },
  {
    pkg: "react-icons", category: "UI Components", mode: "svg_adapter",
    tsx: `import { FaHome } from "react-icons/fa";\nexport default function P() { return <FaHome />; }`,
    node: `console.log("SVG vector icon adapter");`
  },
  {
    pkg: "@headlessui/react", category: "UI Components", mode: "webdom",
    tsx: `import { Switch } from "@headlessui/react";\nexport default function P() { return <Switch checked={true} onChange={() => {}} />; }`,
    node: `console.log("Browser DOM ARIA UI widget");`
  },
  {
    pkg: "@radix-ui/react-tabs", category: "UI Components", mode: "webdom",
    tsx: `import * as Tabs from "@radix-ui/react-tabs";\nexport default function P() { return <Tabs.Root defaultValue="t1"><Tabs.Content value="t1"><p>tab1</p></Tabs.Content></Tabs.Root>; }`,
    node: `console.log("Browser DOM Radix Tabs widget");`
  },
  {
    pkg: "@radix-ui/react-popover", category: "UI Components", mode: "webdom",
    tsx: `import * as Popover from "@radix-ui/react-popover";\nexport default function P() { return <Popover.Root><Popover.Content><p>pop</p></Popover.Content></Popover.Root>; }`,
    node: `console.log("Browser DOM portal Popover");`
  },
  {
    pkg: "cmdk", category: "UI Components", mode: "webdom",
    tsx: `import { Command } from "cmdk";\nexport default function P() { return <Command><Command.List><p>cmd</p></Command.List></Command>; }`,
    node: `console.log("Browser DOM Command palette");`
  },
  {
    pkg: "sonner", category: "UI Components", mode: "webdom",
    tsx: `import { Toaster } from "sonner";\nexport default function P() { return <Toaster />; }`,
    node: `console.log("Browser DOM toast portal");`
  },
  {
    pkg: "react-day-picker", category: "UI Components", mode: "webdom",
    tsx: `import { DayPicker } from "react-day-picker";\nexport default function P() { return <DayPicker />; }`,
    node: `console.log("Browser DOM date picker");`
  },
  {
    pkg: "react-hot-toast", category: "UI Components", mode: "webdom",
    tsx: `import { Toaster } from "react-hot-toast";\nexport default function P() { return <Toaster />; }`,
    node: `console.log("Browser DOM toast component");`
  },
  {
    pkg: "downshift", category: "UI Components", mode: "webdom",
    tsx: `import { useSelect } from "downshift";\nexport default function P() { return <p>{typeof useSelect}</p>; }`,
    node: `console.log("Browser DOM combobox/select hook");`
  },

  // 9. Data Processing & Parsing (10)
  {
    pkg: "papaparse", category: "Data Processing & Parsing", mode: "node",
    tsx: `import Papa from "papaparse";\nexport default function P() { const r = Papa.parse("a,b\\n1,2"); return <p>{(r.data as any)[1][1]}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const Papa = req("papaparse"); console.log(String(Papa.parse("a,b\\n1,2").data[1][1]));`
  },
  {
    pkg: "js-yaml", category: "Data Processing & Parsing", mode: "node",
    tsx: `import yaml from "js-yaml";\nexport default function P() { const doc = yaml.load("a: 42") as any; return <p>{doc.a}</p>; }`,
    node: `import * as yaml from "js-yaml"; console.log(String(yaml.load("a: 42").a));`
  },
  {
    pkg: "csv-parse", category: "Data Processing & Parsing", mode: "node",
    tsx: `import { parse } from "csv-parse/sync";\nexport default function P() { const r = parse("a,b\\n3,4"); return <p>{r[1][0]}</p>; }`,
    node: `import { parse } from "csv-parse/sync"; console.log(String(parse("a,b\\n3,4")[1][0]));`
  },
  {
    pkg: "fast-xml-parser", category: "Data Processing & Parsing", mode: "node",
    tsx: `import { XMLParser } from "fast-xml-parser";\nfunction runXml() { const p = new XMLParser(); return p.parse("<root><x>7</x></root>").root.x; }\nexport default function P() { return <p>{runXml()}</p>; }`,
    node: `import { XMLParser } from "fast-xml-parser"; const p = new XMLParser(); console.log(String(p.parse("<root><x>7</x></root>").root.x));`
  },
  {
    pkg: "xlsx", category: "Data Processing & Parsing", mode: "node",
    tsx: `import * as XLSX from "xlsx";\nfunction runXlsx() { const wb = XLSX.utils.book_new(); const ws = XLSX.utils.aoa_to_sheet([[1,2]]); return ws.A1.v; }\nexport default function P() { return <p>{runXlsx()}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const XLSX = req("xlsx"); const ws = XLSX.utils.aoa_to_sheet([[1,2]]); console.log(String(ws.A1.v));`
  },
  {
    pkg: "cheerio", category: "Data Processing & Parsing", mode: "node",
    tsx: `import * as cheerio from "cheerio";\nexport default function P() { const $ = cheerio.load("<p>hello</p>"); return <p>{$("p").text()}</p>; }`,
    node: `import * as cheerio from "cheerio"; const $ = cheerio.load("<p>hello</p>"); console.log($("p").text());`
  },
  {
    pkg: "gray-matter", category: "Data Processing & Parsing", mode: "node",
    tsx: `import matter from "gray-matter";\nexport default function P() { return <p>{matter("---\\ntitle: hi\\n---\\nbody").data.title}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const matter = req("gray-matter"); console.log(matter("---\\ntitle: hi\\n---\\nbody").data.title);`
  },
  {
    pkg: "dompurify", category: "Data Processing & Parsing", mode: "webdom",
    tsx: `import DOMPurify from "dompurify";\nexport default function P() { return <p>{typeof DOMPurify.sanitize}</p>; }`,
    node: `console.log("Requires browser DOM/Window for sanitize");`
  },
  {
    pkg: "micromark", category: "Data Processing & Parsing", mode: "node",
    tsx: `import { micromark } from "micromark";\nexport default function P() { return <p>{micromark("# Hi")}</p>; }`,
    node: `import { micromark } from "micromark"; console.log(JSON.stringify(micromark("# Hi")));`
  },
  {
    pkg: "fuse.js", category: "Data Processing & Parsing", mode: "node",
    tsx: `import Fuse from "fuse.js";\nfunction runFuse() { const f = new Fuse([{ name: "Apple" }, { name: "Banana" }], { keys: ["name"] }); return f.search("App")[0].item.name; }\nexport default function P() { return <p>{runFuse()}</p>; }`,
    node: `import Fuse from "fuse.js"; const f = new Fuse([{ name: "Apple" }, { name: "Banana" }], { keys: ["name"] }); console.log(f.search("App")[0].item.name);`
  },

  // 10. Node.js APIs (10)
  {
    pkg: "events", category: "Node.js APIs", mode: "node",
    tsx: `import { EventEmitter } from "events";\nfunction runEv() { const e = new EventEmitter(); let v = 0; e.on("x", (n: number) => { v += n; }); e.emit("x", 6); return v; }\nexport default function P() { return <p>{runEv()}</p>; }`,
    node: `import { EventEmitter } from "events"; const e = new EventEmitter(); let v = 0; e.on("x", (n) => { v += n; }); e.emit("x", 6); console.log(String(v));`
  },
  {
    pkg: "buffer", category: "Node.js APIs", mode: "node",
    tsx: `import { Buffer } from "buffer";\nexport default function P() { return <p>{Buffer.from("hi").toString("hex")}</p>; }`,
    node: `import { Buffer as B } from "buffer"; console.log(B.from("hi").toString("hex"));`
  },
  {
    pkg: "path-browserify", category: "Node.js APIs", mode: "node",
    tsx: `import path from "path-browserify";\nexport default function P() { return <p>{path.join("/a", "b", "../c")}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const p = req("path-browserify"); console.log(p.join("/a", "b", "../c"));`
  },
  {
    pkg: "semver", category: "Node.js APIs", mode: "node",
    tsx: `import semver from "semver";\nexport default function P() { return <p>{String(semver.gt("2.0.0", "1.5.0"))}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const s = req("semver"); console.log(String(s.gt("2.0.0", "1.5.0")));`
  },
  {
    pkg: "mitt", category: "Node.js APIs", mode: "node",
    tsx: `import mitt from "mitt";\nfunction runMitt() { const m = mitt(); let x = 0; m.on("inc", (v: any) => { x += v; }); m.emit("inc", 4); return x; }\nexport default function P() { return <p>{runMitt()}</p>; }`,
    node: `import mitt from "mitt"; const m = mitt(); let x = 0; m.on("inc", (v) => { x += v; }); m.emit("inc", 4); console.log(String(x));`
  },
  {
    pkg: "debug", category: "Node.js APIs", mode: "node",
    tsx: `import debug from "debug";\nexport default function P() { const d = debug("app"); return <p>{typeof d}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const debug = req("debug"); console.log(typeof debug("app"));`
  },
  {
    pkg: "chalk", category: "Node.js APIs", mode: "node",
    tsx: `import chalk from "chalk";\nexport default function P() { return <p>{chalk.red("hi").length}</p>; }`,
    node: `import chalk from "chalk"; console.log(String(chalk.red("hi").length));`
  },
  {
    pkg: "dotenv", category: "Node.js APIs", mode: "node",
    tsx: `import dotenv from "dotenv";\nexport default function P() { return <p>{dotenv.parse("PORT=8080").PORT}</p>; }`,
    node: `import { createRequire } from "module"; const req = createRequire("${ROOT}/package.json"); const dotenv = req("dotenv"); console.log(dotenv.parse("PORT=8080").PORT);`
  },
  {
    pkg: "lru-cache", category: "Node.js APIs", mode: "node",
    tsx: `import { LRUCache } from "lru-cache";\nfunction runLru() { const c = new LRUCache<string, number>({ max: 5 }); c.set("k", 11); return c.get("k"); }\nexport default function P() { return <p>{runLru()}</p>; }`,
    node: `import { LRUCache } from "lru-cache"; const c = new LRUCache({ max: 5 }); c.set("k", 11); console.log(String(c.get("k")));`
  },
  {
    pkg: "p-limit", category: "Node.js APIs", mode: "node",
    tsx: `import pLimit from "p-limit";\nexport default function P() { const l = pLimit(2); return <p>{typeof l}</p>; }`,
    node: `import pLimit from "p-limit"; console.log(typeof pLimit(2));`
  },

  // 11. Internationalization (5)
  {
    pkg: "i18next", category: "Internationalization", mode: "node",
    tsx: `import i18next from "i18next";\nexport default function P() { return <p>{typeof i18next.t}</p>; }`,
    node: `import i18next from "i18next"; console.log(typeof i18next.t);`
  },
  {
    pkg: "react-i18next", category: "Internationalization", mode: "hook",
    tsx: `import { useTranslation } from "react-i18next";\nexport default function P() { const { t } = useTranslation(); return <p>{t("hello")}</p>; }`,
    node: `console.log("React i18n context/hook wrapper");`
  },
  {
    pkg: "intl-messageformat", category: "Internationalization", mode: "node",
    tsx: `import IntlMessageFormat from "intl-messageformat";\nfunction runImf() { const m = new IntlMessageFormat("Hi {n}", "en-US"); return m.format({ n: "Ada" } as any); }\nexport default function P() { return <p>{String(runImf())}</p>; }`,
    node: `import { IntlMessageFormat } from "intl-messageformat"; const m = new IntlMessageFormat("Hi {n}", "en-US"); console.log(String(m.format({ n: "Ada" })));`
  },
  {
    pkg: "react-intl", category: "Internationalization", mode: "hook",
    tsx: `import { IntlProvider, FormattedMessage } from "react-intl";\nexport default function P() { return <IntlProvider locale="en"><FormattedMessage id="hi" defaultMessage="Hi" /></IntlProvider>; }`,
    node: `console.log("React i18n context/component wrapper");`
  },
  {
    pkg: "@lingui/core", category: "Internationalization", mode: "node",
    tsx: `import { setupI18n } from "@lingui/core";\nfunction runLingui() { const i18n = setupI18n(); i18n.load("en", { hi: "Hello" }); i18n.activate("en"); return i18n._("hi"); }\nexport default function P() { return <p>{runLingui()}</p>; }`,
    node: `import { setupI18n } from "@lingui/core"; const i18n = setupI18n(); i18n.load("en", { hi: "Hello" }); i18n.activate("en"); console.log(i18n._("hi"));`
  },

  // 12. Data Visualization (5)
  {
    pkg: "recharts", category: "Data Visualization", mode: "webdom",
    tsx: `import { LineChart, Line } from "recharts";\nexport default function P() { return <LineChart width={200} height={100} data={[{ x: 1, y: 2 }]}><Line dataKey="y" /></LineChart>; }`,
    node: `console.log("Browser SVG React charting library");`
  },
  {
    pkg: "chart.js", category: "Data Visualization", mode: "webdom",
    tsx: `import { Chart } from "chart.js";\nexport default function P() { return <p>{typeof Chart}</p>; }`,
    node: `console.log("HTMLCanvasElement DOM charting library");`
  },
  {
    pkg: "d3-scale", category: "Data Visualization", mode: "node",
    tsx: `import { scaleLinear } from "d3-scale";\nfunction runScale() { const s = scaleLinear().domain([0, 10]).range([0, 100]); return s(5); }\nexport default function P() { return <p>{runScale()}</p>; }`,
    node: `import { scaleLinear } from "d3-scale"; const s = scaleLinear().domain([0, 10]).range([0, 100]); console.log(String(s(5)));`
  },
  {
    pkg: "d3-array", category: "Data Visualization", mode: "node",
    tsx: `import { max } from "d3-array";\nexport default function P() { return <p>{max([3, 9, 2])}</p>; }`,
    node: `import { max } from "d3-array"; console.log(String(max([3, 9, 2])));`
  },
  {
    pkg: "d3-shape", category: "Data Visualization", mode: "node",
    tsx: `import { line } from "d3-shape";\nfunction runLine() { const l = line(); return l([[0, 0], [10, 10]]); }\nexport default function P() { return <p>{String(runLine())}</p>; }`,
    node: `import { line } from "d3-shape"; console.log(String(line()([[0, 0], [10, 10]])));`
  },
];

if (CASES.length !== 100) {
  throw new Error(`Expected 100 cases, got ${CASES.length}`);
}

const CASES_DIR = path.join(ROOT, "app", "cases");
fs.mkdirSync(CASES_DIR, { recursive: true });

// Write all 100 page.tsx files
const fileToPkg = new Map();
for (const c of CASES) {
  const safe = c.pkg.replace(/[/@]/g, "_");
  const dir = path.join(CASES_DIR, safe);
  fs.mkdirSync(dir, { recursive: true });
  const fp = path.join(dir, "page.tsx");
  fs.writeFileSync(fp, c.tsx + "\n");
  c.pageFile = fp;
  fileToPkg.set(fs.realpathSync(fp), c.pkg);
}

// Run TypeScript diagnostics across all 100 files via tsc CLI
console.log("Running TypeScript validation across all 100 cases...");
const tscRes = spawnSync("/private/tmp/pn_phase13_4/node_modules/.bin/tsc", ["--noEmit", "--pretty", "false", "-p", tsConfigPath], {
  cwd: ROOT,
  encoding: "utf8",
  timeout: 30000,
});
const tsErrorsByPkg = new Map();
for (const line of ((tscRes.stdout || "") + "\n" + (tscRes.stderr || "")).split("\n")) {
  const m = line.match(/^app\/cases\/([^\/]+)\/page\.tsx\(\d+,\d+\):\s+error\s+(TS\d+:\s+.*)$/);
  if (m) {
    const safe = m[1];
    const hit = CASES.find((c) => c.pkg.replace(/[\/@]/g, "_") === safe);
    if (hit) {
      if (!tsErrorsByPkg.has(hit.pkg)) tsErrorsByPkg.set(hit.pkg, []);
      tsErrorsByPkg.get(hit.pkg).push(m[2].slice(0, 140));
    }
  }
}
// Run Node reference + PingNative AOT worker for each of the 100 packages
const results = [];
for (let i = 0; i < CASES.length; i++) {
  const c = CASES[i];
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
    fs.writeFileSync(refFile, c.node + "\n");
    const nr = spawnSync(process.execPath, [refFile], {
      cwd: ROOT,
      encoding: "utf8",
      timeout: 5000,
    });
    if (nr.status === 0) {
      refOk = true;
      refOut = (nr.stdout || "").trim();
    } else {
      refOut = "NODE_ERR: " + ((nr.stderr || "").split("\n")[0] || "").slice(0, 120);
    }
  }

  const wr = spawnSync(WORKER, [c.pageFile], {
    cwd: ROOT,
    encoding: "utf8",
    timeout: 8000,
  });

  let aot;
  if (wr.error && wr.error.code === "ETIMEDOUT") {
    aot = { ok: false, compileMs: 8000, errorCode: "TIMEOUT", errorMsg: "AOT compile timed out (>8s)" };
  } else if (wr.status !== 0 && !wr.stdout) {
    aot = {
      ok: false,
      compileMs: 0,
      errorCode: "CRASH",
      errorMsg: ((wr.stderr || wr.error?.message || "worker crash") + "").slice(0, 160),
    };
  } else {
    try {
      aot = JSON.parse((wr.stdout || "").trim().split("\n").pop());
    } catch (e) {
      aot = { ok: false, compileMs: 0, errorCode: "PARSE_JSON", errorMsg: (wr.stdout || "").slice(0, 120) };
    }
  }

  const nativeTexts = aot.texts || [];
  const nativeRendered = nativeTexts.join(" | ");

  // Strict honest classification rule
  let executionPath = "Direct AOT";
  if (depsInfo.adapter && depsInfo.adapter !== "none" && depsInfo.class === "native-adapter") {
    executionPath = "Existing Adapter";
  } else if (c.mode === "svg_adapter" || c.pkg === "lucide-react" || c.pkg === "react-icons") {
    executionPath = "Existing Adapter";
  } else if (depsInfo.class === "web-only" || c.mode === "webdom") {
    executionPath = "WebOnly";
  } else if (depsInfo.class === "unsupported") {
    executionPath = "Unsupported";
  }

  let status = "Unsupported";
  let rootCause = "";

  if (!aot.ok) {
    if (depsInfo.class === "web-only" || c.mode === "webdom") {
      status = "WebOnly";
      rootCause = `${aot.errorCode}: ${aot.errorMsg}`;
    } else if (aot.errorCode === "PING-E1301" || aot.errorCode === "PING-E1302" || c.mode === "proxy") {
      status = "Unsupported";
      rootCause = `${aot.errorCode}: ${aot.errorMsg}`;
    } else {
      status = "Unsupported";
      rootCause = `${aot.errorCode}: ${aot.errorMsg}`;
    }
  } else if (c.mode === "svg_adapter") {
    if (aot.svgCount >= 1) {
      status = "Supported";
      rootCause = "";
    } else {
      status = "Partial";
      rootCause = "Compiled without extracted SVG paths";
    }
  } else if (depsInfo.class === "web-only" || c.mode === "webdom") {
    status = "WebOnly";
    rootCause = depsInfo.hazards?.length
      ? `Browser/DOM dependency (${depsInfo.hazards.join(", ")})`
      : "Compiles only as static/stub JSX; lacks browser DOM/Canvas/Observer/Portal runtime";
  } else if (c.mode === "hook") {
    status = "Partial";
    rootCause = "External React hook in node_modules JS not lowered to native StateStore hooks";
  } else if (c.mode === "fetch") {
    status = refOk && nativeRendered === refOut ? "Partial" : "Partial";
    rootCause = "Compiles cleanly (`typeof` only); browser fetch/Request/Response network execution not wired";
  } else if (c.mode === "proxy") {
    status = "Partial";
    rootCause = "Compiled entrypoint without triggering Proxy trap, or runtime Proxy unsupported";
  } else {
    // mode === "node": compare native runtime output directly against live node output
    if (refOk && nativeRendered === refOut && nativeRendered.length > 0 && tsPass) {
      status = "Supported";
      rootCause = "";
    } else if (!tsPass && refOk && nativeRendered === refOut) {
      status = "Partial";
      rootCause = `TS validation error: ${tsErrs[0]}`;
    } else if (aot.ok) {
      status = "Partial";
      rootCause = `Runtime output mismatch: native=${JSON.stringify(nativeRendered)} vs node=${JSON.stringify(refOut)}`;
    }
  }

  // Flag depsCheck unsupported overrides
  if (depsInfo.class === "unsupported" && status === "Unsupported" && !rootCause) {
    rootCause = `deps check hazard: ${(depsInfo.hazards || []).join(", ")}`;
  } else if (depsInfo.class === "unsupported" && status !== "Unsupported" && c.mode === "proxy") {
    status = "Unsupported";
    rootCause = `deps check flagged unsupported (${(depsInfo.hazards || []).join(", ")})`;
  }

  console.log(
    `[${String(i + 1).padStart(3)}/100] ${c.pkg.padEnd(26)} | ${c.category.padEnd(24)} | ${status.padEnd(11)} | native=${JSON.stringify(nativeRendered).slice(0, 26)} | node=${JSON.stringify(refOut).slice(0, 24)} | ${rootCause.slice(0, 60)}`
  );

  results.push({
    index: i + 1,
    package: c.pkg,
    version: depsInfo.version || PKG_JSON.dependencies[c.pkg],
    category: c.category,
    depsCheckClass: depsInfo.class,
    depsCheckAdapter: depsInfo.adapter,
    depsCheckHazards: depsInfo.hazards || [],
    tsValid: tsPass,
    tsErrors: tsErrs,
    aotOk: aot.ok,
    compileMs: aot.compileMs || 0,
    jsFns: aot.jsFns || 0,
    nativeRendered,
    svgCount: aot.svgCount || 0,
    refOk,
    refOutput: refOut,
    executionPath,
    status,
    rootCause,
  });
}

fs.writeFileSync(path.join(ROOT, "phase13_4_results.json"), JSON.stringify({ generatedAt: new Date().toISOString(), total: results.length, results }, null, 2));
console.log("WROTE phase13_4_results.json");
