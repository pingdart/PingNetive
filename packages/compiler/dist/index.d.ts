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
/**
 * Inspects TSX source via the official TypeScript AST for browser-only DOM APIs or unsupported
 * class components/eval constructs that have no Native AOT equivalent.
 */
export declare function inspectAotSourceCompatibility(sourceText: string, filePath: string, appDir?: string): SemanticDiagnostic[];
/**
 * Runs official TypeScript Compiler API semantic validation (`ts.createProgram`) on an app
 * before invoking the Rust AOT compiler, preserving the Rust IR -> LLVM AOT backend unchanged.
 */
export declare function validateAppTypeScriptSemantics(appDir: string): ValidationReport;
export declare function compileToNativeCrate(options: CompileOptions): void;
//# sourceMappingURL=index.d.ts.map