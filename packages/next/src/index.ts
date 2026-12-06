import fs from "node:fs";
import path from "node:path";

export interface NextConfigLike {
  reactStrictMode?: boolean;
  transpilePackages?: string[];
  pingnativeDir?: string;
  [key: string]: unknown;
}

interface ParsedFontsConfig {
  dir: string;
  family?: string;
  regular?: string;
  bold?: string;
}

const FONT_EXT_FORMATS: Record<string, string> = {
  ".ttf": "truetype",
  ".otf": "opentype",
  ".woff2": "woff2",
  ".woff": "woff",
};

function stripTsComments(src: string): string {
  let out = "";
  let i = 0;
  let quote: string | null = null;
  while (i < src.length) {
    const ch = src[i];
    if (quote) {
      if (ch === "\\" && i + 1 < src.length) {
        out += ch + src[i + 1];
        i += 2;
        continue;
      }
      if (ch === quote) quote = null;
      out += ch;
      i += 1;
      continue;
    }
    if (src.startsWith("//", i)) {
      while (i < src.length && src[i] !== "\n") i += 1;
      continue;
    }
    if (src.startsWith("/*", i)) {
      const end = src.indexOf("*/", i + 2);
      i = end === -1 ? src.length : end + 2;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") quote = ch;
    out += ch;
    i += 1;
  }
  return out;
}

function extractObjectBlock(src: string, key: string): string | undefined {
  const re = new RegExp(`(?:^|[^\\w])${key}\\s*:\\s*\\{`);
  const match = re.exec(src);
  if (!match) return undefined;
  const openIdx = src.indexOf("{", match.index);
  let depth = 0;
  for (let i = openIdx; i < src.length; i += 1) {
    if (src[i] === "{") depth += 1;
    else if (src[i] === "}") {
      depth -= 1;
      if (depth === 0) return src.slice(openIdx, i + 1);
    }
  }
  return undefined;
}

function extractStringProp(src: string, key: string): string | undefined {
  const re = new RegExp(`(?:^|[^\\w])${key}\\s*:\\s*(["'])((?:\\\\.|(?!\\1).)*)\\1`);
  const m = re.exec(src);
  return m ? m[2] : undefined;
}

function loadFontsConfig(projectDir: string): ParsedFontsConfig {
  const cfg: ParsedFontsConfig = { dir: "./public/fonts" };
  const cfgPath = path.join(projectDir, "pingnative.config.ts");
  if (!fs.existsSync(cfgPath)) return cfg;
  const stripped = stripTsComments(fs.readFileSync(cfgPath, "utf8"));
  const block = extractObjectBlock(stripped, "fonts");
  if (!block) return cfg;
  const dir = extractStringProp(block, "dir");
  if (dir) cfg.dir = dir;
  cfg.family = extractStringProp(block, "family");
  cfg.regular = extractStringProp(block, "regular");
  cfg.bold = extractStringProp(block, "bold");
  return cfg;
}

function readSfntFamily(filePath: string): string | undefined {
  try {
    const data = fs.readFileSync(filePath);
    if (data.length < 12) return undefined;
    const numTables = data.readUInt16BE(4);
    let nameOff = -1;
    let nameLen = 0;
    for (let i = 0; i < numTables; i += 1) {
      const rec = 12 + i * 16;
      if (rec + 16 > data.length) break;
      if (data.toString("ascii", rec, rec + 4) === "name") {
        nameOff = data.readUInt32BE(rec + 8);
        nameLen = data.readUInt32BE(rec + 12);
        break;
      }
    }
    if (nameOff < 0 || nameOff + nameLen > data.length || nameLen < 6) return undefined;
    const table = data.subarray(nameOff, nameOff + nameLen);
    const count = table.readUInt16BE(2);
    const storageOff = table.readUInt16BE(4);
    let bestId1: { prio: number; value: string } | undefined;
    let bestId16: { prio: number; value: string } | undefined;

    for (let i = 0; i < count; i += 1) {
      const rec = 6 + i * 12;
      if (rec + 12 > table.length) break;
      const platformId = table.readUInt16BE(rec);
      const nameId = table.readUInt16BE(rec + 6);
      const length = table.readUInt16BE(rec + 8);
      const offset = table.readUInt16BE(rec + 10);
      const start = storageOff + offset;
      if (start + length > table.length) continue;
      const slice = table.subarray(start, start + length);
      let decoded = "";
      if (platformId === 0 || platformId === 3) {
        const swapped = Buffer.alloc(slice.length);
        for (let j = 0; j + 1 < slice.length; j += 2) {
          swapped[j] = slice[j + 1];
          swapped[j + 1] = slice[j];
        }
        decoded = swapped.toString("utf16le").trim();
      } else {
        decoded = slice.toString("utf8").trim();
      }
      if (!decoded) continue;
      const prio = platformId === 3 ? 2 : platformId === 0 ? 1 : 0;
      if (nameId === 16 && (!bestId16 || prio > bestId16.prio)) {
        bestId16 = { prio, value: decoded };
      } else if (nameId === 1 && (!bestId1 || prio > bestId1.prio)) {
        bestId1 = { prio, value: decoded };
      }
    }
    return bestId16?.value ?? bestId1?.value;
  } catch {
    return undefined;
  }
}

function inferWeightAndStyle(filePath: string): { weight: number; style: "normal" | "italic" } {
  const stem = path.basename(filePath, path.extname(filePath)).toLowerCase();
  const style = stem.includes("italic") || stem.includes("oblique") ? "italic" : "normal";
  if (stem.includes("thin")) return { weight: 100, style };
  if (stem.includes("extralight") || stem.includes("ultralight")) return { weight: 200, style };
  if (stem.includes("light")) return { weight: 300, style };
  if (stem.includes("medium")) return { weight: 500, style };
  if (stem.includes("semibold") || stem.includes("demibold")) return { weight: 600, style };
  if (stem.includes("extrabold") || stem.includes("ultrabold")) return { weight: 800, style };
  if (stem.includes("black") || stem.includes("heavy")) return { weight: 900, style };
  if (stem.includes("bold")) return { weight: 700, style };
  return { weight: 400, style };
}

function resolveWebFontUrl(projectDir: string, filePath: string): string {
  const publicDir = path.resolve(projectDir, "public");
  const absFile = path.resolve(filePath);
  const relToPublic = path.relative(publicDir, absFile);
  if (relToPublic && !relToPublic.startsWith("..") && !path.isAbsolute(relToPublic)) {
    return "/" + relToPublic.split(path.sep).join("/");
  }
  const destDir = path.join(publicDir, ".pingnative-fonts");
  fs.mkdirSync(destDir, { recursive: true });
  const fileName = path.basename(absFile);
  const destPath = path.join(destDir, fileName);
  fs.copyFileSync(absFile, destPath);
  return `/.pingnative-fonts/${fileName}`;
}

/**
 * Generates `.pingnative/web-fonts.css` from `pingnative.config.ts` (`fonts`) and `./public/fonts`
 * so Web shares the exact same font configuration as Android, iOS, and Desktop.
 */
export function syncWebFontsCss(projectDir: string = process.cwd()): string {
  const cfg = loadFontsConfig(projectDir);
  const configuredDir = path.resolve(projectDir, cfg.dir);
  const fallbackDir = path.resolve(projectDir, "fonts");
  const scanDir = fs.existsSync(configuredDir)
    ? configuredDir
    : fs.existsSync(fallbackDir)
      ? fallbackDir
      : configuredDir;

  const files: string[] = [];
  if (fs.existsSync(scanDir) && fs.statSync(scanDir).isDirectory()) {
    for (const entry of fs.readdirSync(scanDir).sort()) {
      const full = path.join(scanDir, entry);
      const ext = path.extname(entry).toLowerCase();
      if (ext in FONT_EXT_FORMATS && fs.statSync(full).isFile()) {
        files.push(full);
      }
    }
  }

  const resolveExplicit = (raw?: string): string | undefined => {
    if (!raw) return undefined;
    const direct = path.resolve(projectDir, raw);
    if (fs.existsSync(direct) && fs.statSync(direct).isFile()) return direct;
    const inDir = path.resolve(scanDir, raw);
    if (fs.existsSync(inDir) && fs.statSync(inDir).isFile()) return inDir;
    return undefined;
  };

  const explicitReg = resolveExplicit(cfg.regular);
  const explicitBold = resolveExplicit(cfg.bold);
  for (const p of [explicitReg, explicitBold]) {
    if (p && !files.includes(p)) files.push(p);
  }

  const outDir = path.join(projectDir, ".pingnative");
  const outCssPath = path.join(outDir, "web-fonts.css");

  let cssContent = "/* Auto-generated by PingNative from pingnative.config.ts & public/fonts */\n";
  if (files.length > 0) {
    const regularFile =
      explicitReg ??
      files.find((f) => path.basename(f).toLowerCase().includes("regular")) ??
      files.find((f) => {
        const s = path.basename(f).toLowerCase();
        return !s.includes("bold") && !s.includes("light") && !s.includes("italic");
      }) ??
      files[0];

    const family =
      cfg.family ??
      readSfntFamily(regularFile) ??
      path.basename(regularFile, path.extname(regularFile));

    const blocks: string[] = [
      "/* Auto-generated by PingNative from pingnative.config.ts & public/fonts */",
    ];
    for (const file of files) {
      const ext = path.extname(file).toLowerCase();
      const format = FONT_EXT_FORMATS[ext] ?? "opentype";
      const url = resolveWebFontUrl(projectDir, file);
      const { weight, style } =
        explicitBold && path.resolve(file) === path.resolve(explicitBold)
          ? { weight: 700, style: "normal" as const }
          : explicitReg && path.resolve(file) === path.resolve(explicitReg)
            ? { weight: 400, style: "normal" as const }
            : inferWeightAndStyle(file);

      blocks.push(
        `@font-face {\n  font-family: ${JSON.stringify(family)};\n  src: url(${JSON.stringify(url)}) format(${JSON.stringify(format)});\n  font-weight: ${weight};\n  font-style: ${style};\n  font-display: swap;\n}`
      );
    }
    const slug = (family.toLowerCase().match(/[a-z0-9]+/)?.[0] ?? "custom");
    blocks.push(
      `body,\n.font-display,\n.font-custom,\n.font-${slug} {\n  font-family: ${JSON.stringify(family)}, system-ui, -apple-system, sans-serif;\n}`
    );
    cssContent = blocks.join("\n\n") + "\n";
  }

  fs.mkdirSync(outDir, { recursive: true });
  const prev = fs.existsSync(outCssPath) ? fs.readFileSync(outCssPath, "utf8") : null;
  if (prev !== cssContent) {
    fs.writeFileSync(outCssPath, cssContent, "utf8");
  }
  ensureGlobalsCssFontImport(projectDir, outCssPath);
  return outCssPath;
}

const GLOBALS_CSS_CANDIDATES = [
  "styles/globals.css",
  "app/globals.css",
  "src/styles/globals.css",
  "src/app/globals.css",
];

/**
 * Automatically adds `@import "<rel>/.pingnative/web-fonts.css";` to the Next.js app's `globals.css`
 * if it is not already present.
 */
export function ensureGlobalsCssFontImport(
  projectDir: string = process.cwd(),
  webFontsCssPath: string = path.join(projectDir, ".pingnative", "web-fonts.css")
): string | undefined {
  for (const relCandidate of GLOBALS_CSS_CANDIDATES) {
    const globalsPath = path.join(projectDir, relCandidate);
    if (!fs.existsSync(globalsPath) || !fs.statSync(globalsPath).isFile()) {
      continue;
    }
    const content = fs.readFileSync(globalsPath, "utf8");
    if (content.includes("web-fonts.css")) {
      return globalsPath;
    }
    const relImport = path
      .relative(path.dirname(globalsPath), webFontsCssPath)
      .split(path.sep)
      .join("/");
    const importLine = `@import ${JSON.stringify(relImport.startsWith(".") ? relImport : `./${relImport}`)};`;
    const eol = content.includes("\r\n") ? "\r\n" : "\n";
    const lines = content.split(/\r?\n/);

    let insertAt = 0;
    const twIdx = lines.findIndex((l) => /^@import\s+["']tailwindcss["']\s*;?\s*$/i.test(l.trim()));
    if (twIdx >= 0) {
      insertAt = twIdx + 1;
    } else {
      for (let i = 0; i < lines.length; i += 1) {
        const trimmed = lines[i].trim();
        if (trimmed.startsWith("@charset") || trimmed.startsWith("@import")) {
          insertAt = i + 1;
        } else if (trimmed !== "") {
          break;
        }
      }
    }

    lines.splice(insertAt, 0, importLine);
    const updated = lines.join(eol);
    fs.writeFileSync(globalsPath, updated, "utf8");
    return globalsPath;
  }
  return undefined;
}

/**
 * Wraps a Next.js config so PingNative packages and single-source fonts work seamlessly with App Router SSR & SEO.
 */
export function withPingNative<T extends NextConfigLike>(nextConfig: T): T {
  const { pingnativeDir, ...restConfig } = nextConfig;
  syncWebFontsCss(pingnativeDir ?? process.cwd());

  const existing = Array.isArray(restConfig.transpilePackages)
    ? restConfig.transpilePackages
    : [];

  return {
    ...restConfig,
    reactStrictMode: restConfig.reactStrictMode ?? true,
    transpilePackages: Array.from(
      new Set([
        ...existing,
        "@pingnative/core",
        "@pingnative/runtime",
        "@pingnative/renderer",
        "@pingnative/css",
        "@pingnative/router",
      ])
    ),
  } as T;
}
