import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const currentDir = path.dirname(fileURLToPath(import.meta.url));

export function syncIosHostTemplate(projectDir: string): string {
  const iosOut = path.join(projectDir, ".pingnative", "ios");
  const templateDir = path.resolve(currentDir, "../template");
  fs.mkdirSync(iosOut, { recursive: true });
  fs.cpSync(templateDir, iosOut, { recursive: true, force: true });
  return iosOut;
}
