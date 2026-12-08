#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { syncAndroidHostTemplate } from "@pingnative/android";
import {
  compileToNativeCrate,
  inspectAotSourceCompatibility,
  validateAppTypeScriptSemantics,
} from "@pingnative/compiler";
import { syncIosHostTemplate } from "@pingnative/ios";
import { scanAppRoutes } from "@pingnative/router";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const cliPkgRoot = path.resolve(__dirname, "..");
const req = createRequire(import.meta.url);

const [, , command = "help", ...allArgs] = process.argv;
const cwd = process.cwd();

function getFlagValue(args: string[], flag: string): string | undefined {
  const idx = args.indexOf(flag);
  if (idx >= 0 && idx + 1 < args.length && !args[idx + 1].startsWith("--")) {
    return args[idx + 1];
  }
  return undefined;
}

const appDir = path.resolve(cwd, getFlagValue(allArgs, "--app") ?? ".");
const target = allArgs.find((a) => !a.startsWith("-")) ?? "web";
const jsonMode = allArgs.includes("--json");
const skipTypeCheck = allArgs.includes("--skip-typecheck");

function setTerminalTitle(label: string) {
  process.stdout.write(`\x1b]0;${label}\x07\x1b]2;${label}\x07`);
}

function readAppName(dir: string): string {
  const cfgPath = path.join(dir, "pingnative.config.ts");
  if (!fs.existsSync(cfgPath)) return path.basename(dir);
  const src = fs.readFileSync(cfgPath, "utf8");
  const m = /appName\s*:\s*["']([^"']+)["']/.exec(src);
  return m?.[1] || path.basename(dir);
}

function resolvePackageRoot(pkgName: string): string | null {
  try {
    const pkgJson = req.resolve(`${pkgName}/package.json`);
    return path.dirname(pkgJson);
  } catch {
    return null;
  }
}

function copyDirClean(src: string, dst: string) {
  fs.mkdirSync(dst, { recursive: true });
  for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
    if (entry.name === "target" || entry.name === "node_modules" || entry.name === ".DS_Store") {
      continue;
    }
    const s = path.join(src, entry.name);
    const d = path.join(dst, entry.name);
    if (entry.isDirectory()) {
      copyDirClean(s, d);
    } else if (entry.isFile()) {
      fs.copyFileSync(s, d);
    }
  }
}

function prepareStandaloneNativeEnv(targetAppDir: string): Record<string, string> {
  const extra: Record<string, string> = {};

  const androidRoot = resolvePackageRoot("@pingnative/android");
  if (androidRoot && fs.existsSync(path.join(androidRoot, "template"))) {
    extra.PINGNATIVE_ANDROID_TEMPLATE = path.join(androidRoot, "template");
  }
  const iosRoot = resolvePackageRoot("@pingnative/ios");
  if (iosRoot && fs.existsSync(path.join(iosRoot, "template"))) {
    extra.PINGNATIVE_IOS_TEMPLATE = path.join(iosRoot, "template");
  }
  const compilerRoot = resolvePackageRoot("@pingnative/compiler");
  if (compilerRoot && fs.existsSync(path.join(compilerRoot, "dist", "index.js"))) {
    extra.PINGNATIVE_COMPILER_DIST = path.join(compilerRoot, "dist", "index.js");
  }

  // Stage bundled standalone Rust crates from @pingnative/{css,router,runtime,renderer}/crate
  // when running outside a PingNative source checkout or when repo crates are not explicitly forced.
  const rustPkgs = [
    { pkg: "@pingnative/css", crate: "pingnative-css" },
    { pkg: "@pingnative/router", crate: "pingnative-router" },
    { pkg: "@pingnative/runtime", crate: "pingnative-runtime" },
    { pkg: "@pingnative/renderer", crate: "pingnative-renderer" },
  ];
  const resolvedCrates = rustPkgs
    .map(({ pkg, crate }) => {
      const root = resolvePackageRoot(pkg);
      const crateDir = root ? path.join(root, "crate") : "";
      return crateDir && fs.existsSync(path.join(crateDir, "Cargo.toml"))
        ? { crate, crateDir }
        : null;
    })
    .filter((x): x is { crate: string; crateDir: string } => x !== null);

  if (resolvedCrates.length === rustPkgs.length && !findRustWorkspaceManifest(cwd)) {
    const stageRoot = path.join(targetAppDir, ".pingnative", "sdk-crates");
    fs.mkdirSync(stageRoot, { recursive: true });
    for (const { crate, crateDir } of resolvedCrates) {
      const dst = path.join(stageRoot, crate);
      if (!fs.existsSync(path.join(dst, "Cargo.toml"))) {
        copyDirClean(crateDir, dst);
      }
    }
    extra.PINGNATIVE_CRATES_DIR = stageRoot;
  }

  return extra;
}

function exec(bin: string, args: string[], runCwd = cwd, extraEnv: Record<string, string> = {}): never {
  const res = spawnSync(bin, args, {
    cwd: runCwd,
    stdio: "inherit",
    shell: process.platform === "win32",
    env: { ...process.env, ...extraEnv },
  });
  if (res.error) {
    console.error(`Failed to execute ${bin}: ${res.error.message}`);
    process.exit(1);
  }
  process.exit(res.status ?? 1);
}

function findRustWorkspaceManifest(startDir: string): string | null {
  let cur = path.resolve(startDir);
  for (let i = 0; i < 6; i += 1) {
    const manifest = path.join(cur, "Cargo.toml");
    const cliCrate = path.join(cur, "crates", "pingnative-cli", "Cargo.toml");
    if (fs.existsSync(manifest) && fs.existsSync(cliCrate)) {
      return manifest;
    }
    const parent = path.dirname(cur);
    if (parent === cur) break;
    cur = parent;
  }
  return null;
}

function isSelfOrScriptShim(filePath: string): boolean {
  try {
    const resolved = fs.realpathSync(filePath);
    const selfResolved = process.argv[1] ? fs.realpathSync(process.argv[1]) : "";
    if (selfResolved && resolved === selfResolved) return true;
    if (resolved.includes(`${path.sep}node_modules${path.sep}`)) return true;
    const lower = resolved.toLowerCase();
    if (
      lower.endsWith(".js") ||
      lower.endsWith(".cjs") ||
      lower.endsWith(".mjs") ||
      lower.endsWith(".cmd") ||
      lower.endsWith(".ps1")
    ) {
      return true;
    }
    const fd = fs.openSync(resolved, "r");
    const buf = Buffer.alloc(2);
    const n = fs.readSync(fd, buf, 0, 2, 0);
    fs.closeSync(fd);
    if (n >= 2 && buf[0] === 0x23 && buf[1] === 0x21) {
      return true;
    }
    return false;
  } catch {
    return true;
  }
}

function resolveBundledNativeBinary(): string | null {
  const binName = process.platform === "win32" ? "pingnative.exe" : "pingnative";
  const relPath = `${process.platform}-${process.arch}/${binName}`;
  const candidate = path.join(cliPkgRoot, "native-bin", relPath);
  if (!fs.existsSync(candidate)) return null;

  const checksumsPath = path.join(cliPkgRoot, "native-bin", "checksums.sha256");
  if (!fs.existsSync(checksumsPath)) {
    throw new Error(`Missing checksums.sha256 alongside bundled native binary: ${candidate}`);
  }
  const lines = fs.readFileSync(checksumsPath, "utf8").split(/\r?\n/);
  const match = lines.find((l) => l.trim().endsWith(`  ${relPath}`));
  if (!match) {
    throw new Error(`No SHA-256 entry for ${relPath} in checksums.sha256`);
  }
  const expected = match.trim().split(/\s+/)[0].toLowerCase();
  const actual = crypto.createHash("sha256").update(fs.readFileSync(candidate)).digest("hex").toLowerCase();
  if (actual !== expected) {
    throw new Error(
      `Checksum verification failed for ${candidate}: expected ${expected}, got ${actual}`
    );
  }
  if (process.platform !== "win32") {
    const mode = fs.statSync(candidate).mode;
    if ((mode & 0o111) === 0) {
      fs.chmodSync(candidate, 0o755);
    }
  }
  return candidate;
}

function findInstalledNativeBinary(): string | null {
  const envBin = process.env.PINGNATIVE_BIN?.trim();
  if (envBin && fs.existsSync(envBin) && !isSelfOrScriptShim(envBin)) {
    return envBin;
  }
  const bundled = resolveBundledNativeBinary();
  if (bundled) return bundled;

  const binName = process.platform === "win32" ? "pingnative.exe" : "pingnative";
  const pathDirs = (process.env.PATH ?? "").split(path.delimiter).filter(Boolean);
  for (const dir of pathDirs) {
    if (dir.includes(`${path.sep}node_modules${path.sep}.bin`)) continue;
    const candidate = path.join(dir, binName);
    if (fs.existsSync(candidate) && !isSelfOrScriptShim(candidate)) {
      const probe = spawnSync(candidate, ["--help"], { stdio: "ignore" });
      if (probe.status === 0) return candidate;
    }
  }
  return null;
}

function runNativeOrFallback(nativeArgs: string[], fallback?: () => void): never {
  const nativeEnv = prepareStandaloneNativeEnv(appDir);
  const nativeBin = findInstalledNativeBinary();
  if (nativeBin) {
    exec(nativeBin, nativeArgs, cwd, nativeEnv);
  }
  const manifest = findRustWorkspaceManifest(cwd);
  if (manifest) {
    exec(
      "cargo",
      ["run", "--manifest-path", manifest, "-p", "pingnative-cli", "--", ...nativeArgs],
      cwd,
      nativeEnv
    );
  }
  if (fallback) {
    fallback();
    process.exit(0);
  }
  console.error(
    "pingnative native binary not found for this platform.\nInstall the `pingnative` native CLI binary or set PINGNATIVE_BIN."
  );
  process.exit(1);
}

if (command === "init") {
  const pkgName = path.basename(cwd).replace(/[^a-zA-Z0-9]/g, "").toLowerCase() || "app";
  const cfgPath = path.join(cwd, "pingnative.config.ts");
  if (!fs.existsSync(cfgPath)) {
    fs.writeFileSync(
      cfgPath,
      `import { defineConfig } from "@pingnative/core";

export default defineConfig({
  appName: ${JSON.stringify(path.basename(cwd))},
  packageName: "dev.pingnative.${pkgName}",
  bundleId: "dev.pingnative.${pkgName}",
  version: "0.1.0",
  versionCode: 1,
  fonts: { dir: "./public/fonts" },
  targets: ["web", "desktop", "android", "ios"],
});
`
    );
    console.log("Created pingnative.config.ts");
  }

  fs.mkdirSync(path.join(cwd, "public", "fonts"), { recursive: true });
  const pingDir = path.join(cwd, ".pingnative");
  fs.mkdirSync(pingDir, { recursive: true });
  const webFontsPath = path.join(pingDir, "web-fonts.css");
  if (!fs.existsSync(webFontsPath)) {
    fs.writeFileSync(
      webFontsPath,
      "/* Auto-generated by PingNative from pingnative.config.ts & public/fonts */\n"
    );
  }

  for (const rel of ["styles/globals.css", "app/globals.css", "src/styles/globals.css", "src/app/globals.css"]) {
    const gp = path.join(cwd, rel);
    if (!fs.existsSync(gp)) continue;
    const text = fs.readFileSync(gp, "utf8");
    if (text.includes("web-fonts.css")) break;
    const relImport = path.relative(path.dirname(gp), webFontsPath).split(path.sep).join("/");
    const importLine = `@import ${JSON.stringify(relImport.startsWith(".") ? relImport : `./${relImport}`)};`;
    const eol = text.includes("\r\n") ? "\r\n" : "\n";
    const lines = text.split(/\r?\n/);
    const twIdx = lines.findIndex((l) => /^@import\s+["']tailwindcss["']\s*;?\s*$/i.test(l.trim()));
    lines.splice(twIdx >= 0 ? twIdx + 1 : 0, 0, importLine);
    fs.writeFileSync(gp, lines.join(eol), "utf8");
    console.log(`Added ${importLine} -> ${rel}`);
    break;
  }
  process.exit(0);
}

if (command === "info") {
  runNativeOrFallback(["info"], () => {
    console.log("PingNative CLI v0.1.0-alpha.5 (Node SDK)");
    console.log(`  Platform : ${process.platform} (${process.arch})`);
    console.log(`  Node.js  : ${process.version}`);
  });
}

if (command === "doctor") {
  runNativeOrFallback(["doctor"], () => {
    const check = (bin: string, args: string[]) => {
      const r = spawnSync(bin, args, { encoding: "utf8" });
      return r.status === 0 ? r.stdout.split(/\r?\n/)[0]?.trim() || "ok" : "missing";
    };
    console.log(`PingNative Doctor (${process.platform} / ${process.arch})`);
    console.log(`  node      : ${process.version}`);
    console.log(`  rustc     : ${check("rustc", ["--version"])}`);
    console.log(`  cargo     : ${check("cargo", ["--version"])}`);
    console.log(`  pingnative: ${findInstalledNativeBinary() ?? "not installed"}`);
  });
}

if (command === "clean") {
  const dotPn = path.join(appDir, ".pingnative");
  if (fs.existsSync(dotPn)) {
    fs.rmSync(dotPn, { recursive: true, force: true });
    console.log(`Cleaned PingNative artifacts -> ${dotPn}`);
  } else {
    console.log(`Nothing to clean under ${appDir}`);
  }
  process.exit(0);
}

if (command === "routes") {
  const routes = scanAppRoutes(path.join(appDir, "app"));
  console.log("PingNative Routes:");
  for (const r of routes) {
    console.log(`  ${r.routePath} -> ${path.relative(appDir, r.pageFile)}`);
  }
  process.exit(0);
}

if (command === "check" || command === "inspect") {
  const args = [command, "--app", appDir];
  if (jsonMode) args.push("--json");
  if (skipTypeCheck) args.push("--skip-typecheck");
  runNativeOrFallback(args, () => {
    const routes = scanAppRoutes(path.join(appDir, "app"));
    const report = validateAppTypeScriptSemantics(appDir);
    const tsErrors = report.diagnostics.filter((d) => d.severity === "error");
    const astIssues = routes.flatMap((r) =>
      inspectAotSourceCompatibility(fs.readFileSync(r.pageFile, "utf8"), r.pageFile, appDir)
    );
    const payload = {
      appDir,
      routes: routes.map((r) => r.routePath),
      checkedFiles: report.checkedFiles,
      diagnostics: [...report.diagnostics, ...astIssues],
    };
    if (jsonMode) {
      console.log(JSON.stringify(payload, null, 2));
    } else {
      console.log(`PingNative ${command} (${appDir})`);
      console.log(`  Routes: ${routes.length}, TS files checked: ${report.checkedFiles}`);
      for (const d of payload.diagnostics) {
        console.log(`  [${d.severity}] ${d.code} ${d.file}:${d.line}:${d.column} — ${d.message}`);
      }
    }
    if (command === "check" && (tsErrors.length > 0 || astIssues.some((d) => d.severity === "error"))) {
      process.exit(1);
    }
  });
}

if (command === "migrate") {
  const args = ["migrate", "--app", appDir];
  if (allArgs.includes("--dry-run")) args.push("--dry-run");
  if (allArgs.includes("--apply")) args.push("--apply");
  if (allArgs.includes("--yes")) args.push("--yes");
  if (allArgs.includes("--revert")) args.push("--revert");
  if (allArgs.includes("--force")) args.push("--force");
  if (jsonMode) args.push("--json");
  runNativeOrFallback(args);
}

if (command === "devices") {
  runNativeOrFallback(["devices"]);
}

if (command === "compile") {
  const outDir = getFlagValue(allArgs, "--out");
  const args = ["compile", "--app", appDir];
  if (outDir) args.push("--out", outDir);
  if (skipTypeCheck) args.push("--skip-typecheck");
  runNativeOrFallback(args);
}

if (command === "bench") {
  const args = ["bench", "--app", appDir];
  if (jsonMode) args.push("--json");
  if (allArgs.includes("--with-aot-build")) args.push("--with-aot-build");
  runNativeOrFallback(args);
}

if (command === "deps") {
  const forward = allArgs.filter((a, i) => !(i > 0 && allArgs[i - 1] === "--app") && a !== "--app");
  runNativeOrFallback(["deps", ...forward, "--app", appDir]);
}

if (command === "dev") {
  const appName = readAppName(appDir);
  if (target === "web") {
    setTerminalTitle(`${appName} • Web`);
    const localNext = path.join(appDir, "node_modules", ".bin", process.platform === "win32" ? "next.cmd" : "next");
    if (fs.existsSync(localNext)) {
      exec(localNext, ["dev"], appDir);
    } else {
      exec("npx", ["--no-install", "next", "dev"], appDir);
    }
  } else if (target === "desktop" || target === "macos" || target === "windows" || target === "linux") {
    setTerminalTitle(`${appName} • ${target === "desktop" ? "Desktop" : target}`);
    runNativeOrFallback(["dev", target, "--app", appDir, ...allArgs.filter((a) => a !== target)]);
  } else if (target === "android") {
    setTerminalTitle(`${appName} • Android`);
    compileToNativeCrate({ appDir, skipTypeCheck });
    const out = syncAndroidHostTemplate(appDir);
    console.log(`Android host synced & AOT crate compiled -> ${out}`);
    process.exit(0);
  } else if (target === "ios") {
    setTerminalTitle(`${appName} • iOS`);
    compileToNativeCrate({ appDir, skipTypeCheck });
    const out = syncIosHostTemplate(appDir);
    console.log(`iOS host synced & AOT crate compiled -> ${out}`);
    process.exit(0);
  }
}

if (command === "build") {
  const appName = readAppName(appDir);
  if (target === "web") {
    setTerminalTitle(`${appName} • Build (Web)`);
    const localNext = path.join(appDir, "node_modules", ".bin", process.platform === "win32" ? "next.cmd" : "next");
    if (fs.existsSync(localNext)) {
      exec(localNext, ["build"], appDir);
    } else {
      exec("npx", ["--no-install", "next", "build"], appDir);
    }
  } else if (target === "android") {
    setTerminalTitle(`${appName} • Build (Android)`);
    syncAndroidHostTemplate(appDir);
    runNativeOrFallback(["build", "android", "--app", appDir, ...allArgs.filter((a) => a !== target)]);
  } else if (target === "ios") {
    setTerminalTitle(`${appName} • Build (iOS)`);
    syncIosHostTemplate(appDir);
    runNativeOrFallback(["build", "ios", "--app", appDir, ...allArgs.filter((a) => a !== target)]);
  } else if (target === "desktop" || target === "macos" || target === "windows" || target === "linux") {
    setTerminalTitle(`${appName} • Build (${target})`);
    runNativeOrFallback(["build", target, "--app", appDir, ...allArgs.filter((a) => a !== target)]);
  }
}

console.log(`PingNative CLI v0.1.0-alpha.5
Usage:
  pingnative init
  pingnative info
  pingnative doctor
  pingnative devices
  pingnative routes [--app <dir>]
  pingnative check [--app <dir>] [--json] [--skip-typecheck]
  pingnative inspect [--app <dir>] [--json]
  pingnative migrate [--app <dir>] [--dry-run] [--apply --yes] [--revert [--force]] [--json]
  pingnative bench [--app <dir>] [--json] [--with-aot-build]
  pingnative clean [--app <dir>]
  pingnative compile [--app <dir>] [--out <dir>] [--skip-typecheck]
  pingnative dev <web|desktop|macos|windows|linux|android|ios> [--app <dir>]
  pingnative build <web|desktop|macos|windows|linux|android|ios> [--app <dir>] [--release]`);
