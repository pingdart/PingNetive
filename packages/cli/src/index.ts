#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { syncAndroidHostTemplate } from "@pingnative/android";
import {
  compileToNativeCrate,
  inspectAotSourceCompatibility,
  validateAppTypeScriptSemantics,
} from "@pingnative/compiler";
import { syncIosHostTemplate } from "@pingnative/ios";
import { scanAppRoutes } from "@pingnative/router";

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

function exec(bin: string, args: string[], runCwd = cwd): never {
  const res = spawnSync(bin, args, {
    cwd: runCwd,
    stdio: "inherit",
    shell: process.platform === "win32",
  });
  process.exit(res.status ?? 0);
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

function findInstalledNativeBinary(): string | null {
  const envBin = process.env.PINGNATIVE_BIN?.trim();
  if (envBin && fs.existsSync(envBin) && !isSelfOrScriptShim(envBin)) {
    return envBin;
  }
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
  const nativeBin = findInstalledNativeBinary();
  if (nativeBin) {
    exec(nativeBin, nativeArgs);
  }
  const manifest = findRustWorkspaceManifest(cwd);
  if (manifest) {
    exec("cargo", ["run", "--manifest-path", manifest, "-p", "pingnative-cli", "--", ...nativeArgs]);
  }
  if (fallback) {
    fallback();
    process.exit(0);
  }
  console.error(
    "pingnative native binary not found on PATH (and no Rust workspace Cargo.toml detected).\nInstall the `pingnative` native CLI binary or set PINGNATIVE_BIN."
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
    console.log("PingNative CLI v0.1.0-alpha.1 (Node SDK)");
    console.log(`  Platform : ${process.platform} (${process.arch})`);
    console.log(`  Node.js  : ${process.version}`);
    console.log("  Native   : install native `pingnative` binary for desktop/mobile AOT builds");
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
    console.log(`  pingnative: ${findInstalledNativeBinary() ?? "not in PATH"}`);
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
  runNativeOrFallback(["bench", "--app", appDir]);
}

if (command === "dev") {
  const appName = readAppName(appDir);
  if (target === "web") {
    setTerminalTitle(`${appName} • Web`);
    exec("npx", ["next", "dev"], appDir);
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

console.log(`PingNative CLI v0.1.0-alpha.1
Usage:
  pingnative init
  pingnative info
  pingnative doctor
  pingnative devices
  pingnative routes [--app <dir>]
  pingnative check [--app <dir>] [--json] [--skip-typecheck]
  pingnative inspect [--app <dir>] [--json]
  pingnative bench [--app <dir>]
  pingnative clean [--app <dir>]
  pingnative compile [--app <dir>] [--out <dir>] [--skip-typecheck]
  pingnative dev <web|desktop|macos|windows|linux|android|ios> [--app <dir>]
  pingnative build <web|desktop|macos|windows|linux|android|ios> [--app <dir>] [--release]`);
