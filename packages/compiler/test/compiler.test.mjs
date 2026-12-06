import assert from "node:assert/strict";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import {
  inspectAotSourceCompatibility,
  validateAppTypeScriptSemantics,
} from "../dist/index.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const exampleAppDir = path.resolve(__dirname, "../../../examples/my-app");

test("validateAppTypeScriptSemantics validates examples/my-app via official TypeScript API", () => {
  const report = validateAppTypeScriptSemantics(exampleAppDir);
  assert.equal(report.typescriptApiAvailable, true);
  assert.ok(report.checkedFiles >= 5, `expected >= 5 app TS/TSX files, got ${report.checkedFiles}`);
  const errors = report.diagnostics.filter((d) => d.severity === "error");
  assert.deepEqual(errors, []);
});

test("inspectAotSourceCompatibility flags browser DOM access, classes, and eval", () => {
  const src = `
    export class LegacyWidget {}
    export function Bad() {
      eval("1+1");
      return document.title;
    }
  `;
  const diags = inspectAotSourceCompatibility(src, "bad.tsx", exampleAppDir);
  const codes = new Set(diags.map((d) => d.code));
  assert.ok(codes.has("PING-TS001"), "expected class error");
  assert.ok(codes.has("PING-TS002"), "expected eval error");
  assert.ok(codes.has("PING-TS003"), "expected browser DOM warning");
});
