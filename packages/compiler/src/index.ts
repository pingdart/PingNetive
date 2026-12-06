import { spawnSync } from "node:child_process";
import path from "node:path";

export interface CompileOptions {
  appDir: string;
  outDir?: string;
  workspaceRoot?: string;
}

export function compileToNativeCrate(options: CompileOptions): void {
  const cwd = options.workspaceRoot ?? path.resolve(options.appDir, "../..");
  const args = ["run", "-p", "pingnative-cli", "--", "compile", "--app", options.appDir];
  if (options.outDir) {
    args.push("--out", options.outDir);
  }
  const res = spawnSync("cargo", args, { cwd, stdio: "inherit" });
  if (res.status !== 0) {
    throw new Error(`PingCompiler failed with exit code ${res.status ?? 1}`);
  }
}
