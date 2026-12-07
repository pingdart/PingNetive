#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const repoRoot = path.resolve(__dirname, "..");

const CRATE_MAP = [
  { pkg: "css", crate: "pingnative-css" },
  { pkg: "router", crate: "pingnative-router" },
  { pkg: "runtime", crate: "pingnative-runtime" },
  { pkg: "renderer", crate: "pingnative-renderer" },
];

function copyDirClean(src, dst) {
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

for (const { pkg, crate } of CRATE_MAP) {
  const srcDir = path.join(repoRoot, "crates", crate);
  const dstDir = path.join(repoRoot, "packages", pkg, "crate");
  fs.rmSync(dstDir, { recursive: true, force: true });
  fs.mkdirSync(dstDir, { recursive: true });

  const rawToml = fs.readFileSync(path.join(srcDir, "Cargo.toml"), "utf8");
  const standaloneToml = rawToml
    .replace(/^version\.workspace\s*=\s*true$/m, 'version = "0.1.0-alpha.2"')
    .replace(/^edition\.workspace\s*=\s*true$/m, 'edition = "2021"')
    .replace(/^license\.workspace\s*=\s*true$/m, 'license = "MIT"');
  fs.writeFileSync(path.join(dstDir, "Cargo.toml"), standaloneToml, "utf8");

  const buildRs = path.join(srcDir, "build.rs");
  if (fs.existsSync(buildRs)) {
    fs.copyFileSync(buildRs, path.join(dstDir, "build.rs"));
  }
  copyDirClean(path.join(srcDir, "src"), path.join(dstDir, "src"));
  console.log(`Staged standalone Rust crate -> packages/${pkg}/crate (${crate})`);
}

const skipBuild = process.argv.includes("--skip-build");
if (!skipBuild) {
  const res = spawnSync("cargo", ["build", "--release", "-p", "pingnative-cli"], {
    cwd: repoRoot,
    stdio: "inherit",
  });
  if (res.status !== 0) {
    process.exit(res.status ?? 1);
  }
}

const binName = process.platform === "win32" ? "pingnative.exe" : "pingnative";
const builtBin = path.join(repoRoot, "target", "release", binName);
const nativeBinRoot = path.join(repoRoot, "packages", "cli", "native-bin");
fs.rmSync(nativeBinRoot, { recursive: true, force: true });

if (fs.existsSync(builtBin)) {
  const platArch = `${process.platform}-${process.arch}`;
  const targetDir = path.join(nativeBinRoot, platArch);
  fs.mkdirSync(targetDir, { recursive: true });
  const dstBin = path.join(targetDir, binName);
  fs.copyFileSync(builtBin, dstBin);
  if (process.platform !== "win32") {
    fs.chmodSync(dstBin, 0o755);
  }
  const sha256 = crypto.createHash("sha256").update(fs.readFileSync(dstBin)).digest("hex");
  fs.writeFileSync(
    path.join(nativeBinRoot, "checksums.sha256"),
    `${sha256}  ${platArch}/${binName}\n`,
    "utf8"
  );
  console.log(`Staged native CLI binary -> packages/cli/native-bin/${platArch}/${binName} (sha256:${sha256.slice(0, 12)}...)`);
} else {
  console.warn(`Warning: release binary not found at ${builtBin}; packages/cli/native-bin left empty.`);
}
