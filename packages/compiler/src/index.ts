import { spawnSync } from "node:child_process";
import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";

export interface CompileOptions {
  appDir: string;
  outDir?: string;
  workspaceRoot?: string;
  skipTypeCheck?: boolean;
}

export interface SemanticDiagnostic {
  code: string;
  file: string;
  line: number;
  column: number;
  message: string;
  severity: "error" | "warning";
}

export interface ValidationReport {
  checkedFiles: number;
  typescriptApiAvailable: boolean;
  diagnostics: SemanticDiagnostic[];
}

function loadTypeScriptApi(appDir: string): any | null {
  const candidates = [
    path.join(appDir, "package.json"),
    path.join(process.cwd(), "package.json"),
    import.meta.url,
  ];
  for (const anchor of candidates) {
    try {
      const req = createRequire(anchor);
      return req("typescript");
    } catch {
      // try next resolution anchor
    }
  }
  return null;
}

/**
 * Inspects TSX source via the official TypeScript AST for browser-only DOM APIs or unsupported
 * class components/eval constructs that have no Native AOT equivalent.
 */
export function inspectAotSourceCompatibility(
  sourceText: string,
  filePath: string,
  appDir = process.cwd()
): SemanticDiagnostic[] {
  const ts = loadTypeScriptApi(appDir);
  if (!ts) return [];

  const sf = ts.createSourceFile(filePath, sourceText, ts.ScriptTarget.Latest, true);
  const out: SemanticDiagnostic[] = [];

  const pushDiag = (node: any, code: string, message: string, severity: "error" | "warning") => {
    const pos = sf.getLineAndCharacterOfPosition(node.getStart(sf));
    out.push({
      code,
      file: filePath,
      line: pos.line + 1,
      column: pos.character + 1,
      message,
      severity,
    });
  };

  function visit(node: any) {
    if (ts.isClassDeclaration(node)) {
      pushDiag(node, "PING-TS001", "Class components/classes are unsupported in Native AOT; use function components and hooks.", "error");
    } else if (ts.isCallExpression(node) && ts.isIdentifier(node.expression) && node.expression.text === "eval") {
      pushDiag(node, "PING-TS002", "Dynamic eval() is forbidden in Native AOT.", "error");
    } else if (
      ts.isPropertyAccessExpression(node) &&
      ts.isIdentifier(node.expression) &&
      (node.expression.text === "document" || node.expression.text === "window")
    ) {
      pushDiag(
        node,
        "PING-TS003",
        `Direct browser DOM access via \`${node.expression.text}.${node.name.text}\` requires a native or os.isWeb guard.`,
        "warning"
      );
    }
    ts.forEachChild(node, visit);
  }
  visit(sf);
  return out;
}

/**
 * Runs official TypeScript Compiler API semantic validation (`ts.createProgram`) on an app
 * before invoking the Rust AOT compiler, preserving the Rust IR -> LLVM AOT backend unchanged.
 */
export function validateAppTypeScriptSemantics(appDir: string): ValidationReport {
  const ts = loadTypeScriptApi(appDir);
  const tsconfigPath = path.join(appDir, "tsconfig.json");
  if (!ts || !fs.existsSync(tsconfigPath)) {
    return { checkedFiles: 0, typescriptApiAvailable: Boolean(ts), diagnostics: [] };
  }

  const readRes = ts.readConfigFile(tsconfigPath, ts.sys.readFile);
  if (readRes.error) {
    return {
      checkedFiles: 0,
      typescriptApiAvailable: true,
      diagnostics: [
        {
          code: `TS${readRes.error.code}`,
          file: tsconfigPath,
          line: 1,
          column: 1,
          message: ts.flattenDiagnosticMessageText(readRes.error.messageText, "\n"),
          severity: "error",
        },
      ],
    };
  }

  const parsed = ts.parseJsonConfigFileContent(readRes.config, ts.sys, appDir);
  const compilerOptions = {
    ...parsed.options,
    noEmit: true,
    incremental: false,
    tsBuildInfoFile: undefined,
  };
  const program = ts.createProgram({ rootNames: parsed.fileNames, options: compilerOptions });
  const preEmit = ts.getPreEmitDiagnostics(program);
  const diagnostics: SemanticDiagnostic[] = preEmit.map((d: any) => {
    const file = d.file?.fileName ?? tsconfigPath;
    const lc =
      d.file && typeof d.start === "number"
        ? d.file.getLineAndCharacterOfPosition(d.start)
        : { line: 0, character: 0 };
    return {
      code: `TS${d.code}`,
      file,
      line: lc.line + 1,
      column: lc.character + 1,
      message: ts.flattenDiagnosticMessageText(d.messageText, "\n"),
      severity: d.category === ts.DiagnosticCategory.Error ? "error" : "warning",
    };
  });

  for (const sf of program.getSourceFiles()) {
    if (!sf.isDeclarationFile && !sf.fileName.includes("node_modules")) {
      diagnostics.push(...inspectAotSourceCompatibility(sf.getText(), sf.fileName, appDir));
    }
  }

  const appSourceFiles = program
    .getSourceFiles()
    .filter((sf: any) => !sf.isDeclarationFile && !sf.fileName.includes("node_modules"));
  return {
    checkedFiles: appSourceFiles.length,
    typescriptApiAvailable: true,
    diagnostics,
  };
}

export function compileToNativeCrate(options: CompileOptions): void {
  if (!options.skipTypeCheck) {
    const report = validateAppTypeScriptSemantics(options.appDir);
    const errors = report.diagnostics.filter((d) => d.severity === "error");
    if (errors.length > 0) {
      const formatted = errors
        .slice(0, 10)
        .map((e) => `${e.code} ${e.file}:${e.line}:${e.column}: ${e.message}`)
        .join("\n");
      throw new Error(`TypeScript semantic pre-validation failed:\n${formatted}`);
    }
  }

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
