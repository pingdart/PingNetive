import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const currentDir = path.dirname(fileURLToPath(import.meta.url));

export function syncAndroidHostTemplate(projectDir: string): string {
  const androidOut = path.join(projectDir, ".pingnative", "android");
  const templateDir = path.resolve(currentDir, "../template");
  fs.mkdirSync(androidOut, { recursive: true });
  fs.cpSync(templateDir, androidOut, { recursive: true, force: true });
  return androidOut;
}
