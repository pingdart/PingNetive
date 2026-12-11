#!/usr/bin/env node
// TC39 Test262 integration for PingNative.
//
// Test262 is not vendored: this script clones a pinned revision into a cache
// directory (or uses TEST262_DIR / --dir) and converts a conservative subset of
// tests into the differential corpus format consumed by:
//
//   pingnative test --suite differential --platform <host> --native-only
//
// Each selected test is executed twice: once by Node.js (the reference) and once
// by the generated native binary. A test only passes when both agree. Tests that
// require unsupported harness features are skipped explicitly, never silently
// reported as passing.
//
// Usage:
//   node scripts/test262/run.mjs --limit 25
//   node scripts/test262/run.mjs --filter language/statements/let --limit 10
//   node scripts/test262/run.mjs --features Array.prototype.push --limit 20
//   node scripts/test262/run.mjs --dir /tmp/test262 --report /tmp/test262.json
//
// Exit code: 0 when every executed test passed, 1 otherwise (or on setup error).

import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const PINNED_REV = "977f7a26fbec6d09b7cf2eb9181fb1eae0fa02a6";
const REPO_URL = "https://github.com/tc39/test262.git";

function parseArgs(argv) {
  const opts = {
    dir: process.env.TEST262_DIR || "",
    rev: PINNED_REV,
    limit: Infinity,
    filter: "",
    features: null,
    report: "",
    list: false,
    keep: false,
    host: process.env.PINGNATIVE_TEST262_PLATFORM || "macos",
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    const next = () => {
      i += 1;
      if (i >= argv.length) throw new Error(`Missing value for ${arg}`);
      return argv[i];
    };
    switch (arg) {
      case "--dir":
        opts.dir = next();
        break;
      case "--rev":
        opts.rev = next();
        break;
      case "--limit":
        opts.limit = Number(next());
        break;
      case "--filter":
        opts.filter = next();
        break;
      case "--features":
        opts.features = next()
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean);
        break;
      case "--report":
        opts.report = next();
        break;
      case "--platform":
        opts.host = next();
        break;
      case "--list":
        opts.list = true;
        break;
      case "--keep":
        opts.keep = true;
        break;
      case "--help":
      case "-h":
        console.log(
          "See the header of scripts/test262/run.mjs for usage and semantics.",
        );
        process.exit(0);
        break;
      default:
        throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return opts;
}

function repoRoot() {
  return path.resolve(path.dirname(new URL(import.meta.url).pathname), "../..");
}

function ensureTest262(opts) {
  const dir = opts.dir
    ? path.resolve(opts.dir)
    : path.join(os.tmpdir(), `pingnative-test262-${opts.rev.slice(0, 12)}`);
  if (fs.existsSync(path.join(dir, "test")) && fs.existsSync(path.join(dir, "harness"))) {
    return dir;
  }
  if (opts.dir) {
    throw new Error(
      `Test262 directory ${dir} is missing (expected test/ and harness/).`,
    );
  }
  console.log(`Cloning Test262 ${opts.rev} into ${dir} ...`);
  fs.mkdirSync(dir, { recursive: true });
  const run = (args) =>
    execFileSync("git", args, { cwd: dir, stdio: ["ignore", "inherit", "inherit"] });
  run(["init", "-q"]);
  run(["remote", "add", "origin", REPO_URL]);
  run(["fetch", "--depth", "1", "origin", opts.rev]);
  run(["checkout", "-q", "FETCH_HEAD"]);
  return dir;
}

function parseFrontmatter(source) {
  const match = source.match(/\/\*---([\s\S]*?)---\*\//);
  if (!match) return null;
  const text = match[1];
  const meta = { features: [], includes: [], flags: [], negative: false, async: false };
  const list = (key) => {
    const m = text.match(new RegExp(`^${key}:\\s*\\[([^\\]]*)\\]`, "m"));
    if (!m) return [];
    return m[1]
      .split(",")
      .map((s) => s.trim().replace(/^["']|["']$/g, ""))
      .filter(Boolean);
  };
  meta.features = list("features");
  meta.includes = list("includes");
  meta.flags = list("flags");
  meta.negative = /^negative:/m.test(text);
  meta.async = /^async:\s*true/m.test(text) || meta.flags.includes("async");
  return meta;
}

function needsOfficialHarness(source) {
  // The official `assert.js`/`sta.js` harness uses ordinary constructor
  // functions (`new Test262Error(...)`, `instanceof Test262Error`). The heap
  // runtime currently supports `new` only for the classes it compiles, so a
  // test that requires the harness cannot be executed yet. Detect that
  // dependency and skip it explicitly instead of pretending it failed.
  return /\bassert\b|Test262Error|\$DONOTEVALUATE|\$ERROR\b|verifyProperty|compareArray/.test(
    source,
  );
}

function skipReason(meta, opts, source) {
  if (!meta) return "no frontmatter";
  if (meta.negative) return "negative test";
  if (meta.async) return "async test";
  if (meta.flags.includes("module")) return "module test";
  if (meta.flags.includes("onlyStrict")) return "onlyStrict";
  if (meta.flags.includes("raw")) return "raw flag";
  if (meta.flags.includes("non-deterministic")) return "non-deterministic";
  if (opts.features === null) {
    if (meta.features.length > 0) return "features not allowlisted";
  } else {
    const unknown = meta.features.filter((f) => !opts.features.includes(f));
    if (unknown.length > 0) return `unsupported features: ${unknown.join(", ")}`;
  }
  if (meta.includes.length > 0) {
    return `requires Test262 include: ${meta.includes.join(", ")}`;
  }
  if (needsOfficialHarness(source)) {
    return "requires official assert/sta harness (function constructors unsupported)";
  }
  return null;
}

function walk(dir, out) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === "_FIXTURE" || entry.name === "intl402") continue;
      walk(full, out);
    } else if (entry.name.endsWith(".js")) {
      out.push(full);
    }
  }
}

function collect(dir, opts) {
  const files = [];
  walk(path.join(dir, "test"), files);
  files.sort();
  const selected = [];
  const skipped = [];
  for (const file of files) {
    const rel = path.relative(dir, file).split(path.sep).join("/");
    if (opts.filter && !rel.includes(opts.filter)) continue;
    const source = fs.readFileSync(file, "utf8");
    if (source.includes("$DONOTEVALUATE") || source.includes("$DONE")) {
      skipped.push({ path: rel, reason: "harness protocol" });
      continue;
    }
    const meta = parseFrontmatter(source);
    const reason = skipReason(meta, opts, source);
    if (reason) {
      skipped.push({ path: rel, reason });
      continue;
    }
    selected.push({ file, rel, source, meta });
    if (selected.length >= opts.limit) break;
  }
  return { selected, skipped };
}

function buildSource(dir, entry) {
  const parts = [];
  // Selected tests are self-contained: tests that depend on the official
  // harness are skipped by `skipReason`, because the harness itself uses
  // language features the heap compiler does not support yet.
  for (const include of entry.meta.includes) {
    const p = path.join(dir, "harness", include);
    if (fs.existsSync(p)) parts.push(fs.readFileSync(p, "utf8"));
  }
  parts.push(entry.source);
  return parts.join("\n");
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  const dir = ensureTest262(opts);
  const { selected, skipped } = collect(dir, opts);

  if (opts.list) {
    for (const entry of selected) console.log(entry.rel);
    console.error(
      `\nSelected ${selected.length} test(s); skipped ${skipped.length}.`,
    );
    return;
  }
  if (selected.length === 0) {
    console.error("No Test262 tests matched the selection.");
    process.exit(1);
  }

  const root = repoRoot();
  const corpus = selected.map((entry) => ({
    id: `test262:${entry.rel}`,
    category: "test262",
    description: entry.rel,
    ts: buildSource(dir, entry),
  }));
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "pn-test262-"));
  const corpusPath = path.join(tmpDir, "corpus.json");
  fs.writeFileSync(corpusPath, JSON.stringify(corpus, null, 2));

  console.log(
    `Running ${corpus.length} Test262 test(s) on ${opts.host} (pinned ${opts.rev.slice(0, 12)}) ...`,
  );
  const cli = path.join(root, "target", "debug", "pingnative");
  if (!fs.existsSync(cli)) {
    throw new Error(
      `Native CLI not found at ${cli}. Build it first: cargo build -p pingnative-cli`,
    );
  }
  // The CLI writes its JSON report to stdout and exits non-zero when any case
  // fails, so capture the stream rather than relying on the process status.
  const result = spawnSync(
    cli,
    [
      "test",
      "--suite",
      "differential",
      "--corpus",
      corpusPath,
      "--platform",
      opts.host,
      "--native-only",
      "--report",
      "json",
    ],
    { cwd: root, encoding: "utf8", maxBuffer: 512 * 1024 * 1024 },
  );
  const stdout = result.stdout || "";
  const reportStart = stdout.indexOf('{"summary"');
  const reportText = reportStart >= 0 ? stdout.slice(reportStart) : stdout;
  let report;
  try {
    report = JSON.parse(reportText);
  } catch (err) {
    console.error(stdout.slice(-4000));
    throw new Error(`Could not parse differential report: ${err.message}`);
  }
  const cliOk = result.status === 0;
  const failures = report.results.filter((r) => r.status !== "PASS");
  const summary = {
    pinnedRevision: opts.rev,
    host: opts.host,
    selected: corpus.length,
    skipped: skipped.length,
    ...report.summary,
    failures: failures.map((r) => ({
      id: r.id,
      status: r.status,
      expected: r.expected,
      actual: r.actual,
      detail: r.detail,
    })),
    skippedDetail: skipped.slice(0, 200),
  };
  const outPath = opts.report ? path.resolve(opts.report) : "";
  if (outPath) fs.writeFileSync(outPath, JSON.stringify(summary, null, 2));

  console.log(
    `\nTest262: ${summary.pass}/${summary.total} passed, ${summary.fail} failed, ${summary.unverifiedOnHost} unverified, ${summary.skipped} skipped.`,
  );
  for (const failure of failures.slice(0, 20)) {
    console.log(`  FAIL ${failure.id}`);
  }
  if (outPath) console.log(`Report: ${outPath}`);
  if (!opts.keep) fs.rmSync(tmpDir, { recursive: true, force: true });
  process.exit(cliOk && failures.length === 0 ? 0 : 1);
}

main();
