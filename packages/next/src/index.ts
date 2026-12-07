import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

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

interface ParsedIconConfig {
  appName: string;
  src?: string;
  backgroundColor: string;
  foregroundColor: string;
  text?: string;
}

function loadWebIconConfig(projectDir: string): ParsedIconConfig {
  const cfg: ParsedIconConfig = {
    appName: "PingNative",
    backgroundColor: "#2563EB",
    foregroundColor: "#FFFFFF",
  };
  const cfgPath = path.join(projectDir, "pingnative.config.ts");
  if (!fs.existsSync(cfgPath)) return cfg;
  const stripped = stripTsComments(fs.readFileSync(cfgPath, "utf8"));
  const appName = extractStringProp(stripped, "appName");
  if (appName) cfg.appName = appName;
  const block = extractObjectBlock(stripped, "icon");
  if (block) {
    cfg.src = extractStringProp(block, "src");
    cfg.backgroundColor = extractStringProp(block, "backgroundColor") ?? cfg.backgroundColor;
    cfg.foregroundColor = extractStringProp(block, "foregroundColor") ?? cfg.foregroundColor;
    cfg.text = extractStringProp(block, "text");
  } else {
    cfg.src = extractStringProp(stripped, "icon");
  }
  return cfg;
}

function parseHexRgba(hex: string, fallback: [number, number, number, number]): [number, number, number, number] {
  const h = hex.trim().replace(/^#/, "");
  if (h.length === 6 || h.length === 8) {
    const r = Number.parseInt(h.slice(0, 2), 16);
    const g = Number.parseInt(h.slice(2, 4), 16);
    const b = Number.parseInt(h.slice(4, 6), 16);
    const a = h.length === 8 ? Number.parseInt(h.slice(6, 8), 16) : 255;
    if ([r, g, b, a].every((n) => Number.isFinite(n))) {
      return [r, g, b, a];
    }
  }
  return fallback;
}

function iconMonogram(cfg: ParsedIconConfig): string {
  if (cfg.text && cfg.text.trim()) {
    return Array.from(cfg.text.trim()).slice(0, 2).join("").toUpperCase();
  }
  if (cfg.appName.toLowerCase() === "pingnative") return "PN";
  const words = cfg.appName.trim().split(/\s+/).filter(Boolean);
  if (words.length >= 2) {
    return ((words[0][0] ?? "P") + (words[1][0] ?? "N")).toUpperCase();
  }
  const letters = cfg.appName.replace(/[^a-zA-Z0-9]/g, "").slice(0, 2).toUpperCase();
  return letters || "PN";
}

function segDist(px: number, py: number, ax: number, ay: number, bx: number, by: number): number {
  const vx = bx - ax;
  const vy = by - ay;
  const len2 = vx * vx + vy * vy;
  const t = len2 > 0 ? Math.max(0, Math.min(1, ((px - ax) * vx + (py - ay) * vy) / len2)) : 0;
  return Math.hypot(px - (ax + t * vx), py - (ay + t * vy));
}

const BITMAP_5X7: Record<string, number[]> = {
  A: [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
  B: [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
  C: [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
  D: [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
  E: [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
  F: [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
  G: [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
  H: [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
  I: [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
  J: [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
  K: [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
  L: [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
  M: [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
  O: [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
  Q: [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
  R: [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
  S: [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
  T: [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
  U: [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
  V: [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
  W: [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
  X: [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
  Y: [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
  Z: [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
};

function renderDefaultPng(
  size: number,
  bg: [number, number, number, number],
  fg: [number, number, number, number],
  label: string
): Buffer {
  const rowBytes = size * 4 + 1;
  const raw = Buffer.alloc(rowBytes * size);
  const cx = size * 0.5;
  const cy = size * 0.5;
  const glyphScale = 0.78;
  const chars = Array.from(label).slice(0, 2);

  for (let py = 0; py < size; py += 1) {
    const rowOff = py * rowBytes;
    raw[rowOff] = 0;
    for (let px = 0; px < size; px += 1) {
      const x = px + 0.5;
      const y = py + 0.5;
      const t = Math.max(0, Math.min(1, (x + y) / (2 * size)));
      const margin = size * 0.05;
      const rad = size * 0.22;
      const half = size * 0.5 - margin - rad;
      const dx = Math.abs(x - cx) - half;
      const dy = Math.abs(y - cy) - half;
      const d = Math.hypot(Math.max(dx, 0), Math.max(dy, 0)) + Math.min(Math.max(dx, dy), 0) - rad;
      const bgAlpha = Math.max(0, Math.min(1, 1 - d));
      if (bgAlpha <= 0) continue;

      const boost = 1.08 - t * 0.2;
      let r = Math.max(0, Math.min(255, bg[0] * boost));
      let g = Math.max(0, Math.min(255, bg[1] * boost));
      let b = Math.max(0, Math.min(255, bg[2] * boost));
      const a = Math.round(bgAlpha * 255);

      const nx = (x - cx) / (size * glyphScale);
      const ny = (y - cy) / (size * glyphScale);
      let waveCov = 0;
      const wx = nx - 0.24;
      const wy = ny + 0.24;
      if (wx >= -0.02 && wy <= 0.02) {
        const dist = Math.hypot(wx, wy);
        const aaW = Math.max(1.1 / (size * glyphScale), 0.008);
        const c1 = Math.max(0, Math.min(1, 1 - (Math.abs(dist - 0.075) - 0.012) / aaW));
        const c2 = Math.max(0, Math.min(1, 1 - (Math.abs(dist - 0.145) - 0.012) / aaW)) * 0.65;
        waveCov = Math.max(c1, c2);
      }
      if (waveCov > 0) {
        const wa = (waveCov * 175) / 255;
        r = fg[0] * wa + r * (1 - wa);
        g = fg[1] * wa + g * (1 - wa);
        b = fg[2] * wa + b * (1 - wa);
      }

      const tx = nx + 0.02;
      const ty = ny + 0.03;
      const aa = Math.max(1.15 / (size * glyphScale), 0.009) / 0.105;
      const stroke = 0.036 / 0.105;
      let textCov = 0;
      for (let idx = 0; idx < chars.length; idx += 1) {
        const ch = chars[idx].toUpperCase();
        const cxOff = chars.length === 1 ? 0 : idx === 0 ? -0.155 : 0.145;
        const gx = (tx - cxOff) / 0.105;
        const gy = ty / 0.175;
        let gd = 9;
        if (ch === "P") {
          const arc = gx >= 0.25 ? Math.abs(Math.hypot(gx - 0.25, gy + 0.475) - 0.525) : 9;
          gd = Math.min(
            segDist(gx, gy, -0.8, -1, -0.8, 1),
            segDist(gx, gy, -0.8, -1, 0.25, -1),
            segDist(gx, gy, -0.8, 0.05, 0.25, 0.05),
            arc
          );
        } else if (ch === "N") {
          gd = Math.min(
            segDist(gx, gy, -0.8, -1, -0.8, 1),
            segDist(gx, gy, -0.8, -1, 0.8, 1),
            segDist(gx, gy, 0.8, -1, 0.8, 1)
          );
        } else {
          const rows = BITMAP_5X7[ch] ?? [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110];
          for (let ri = 0; ri < 7; ri += 1) {
            for (let ci = 0; ci < 5; ci += 1) {
              if ((rows[ri] >> (4 - ci)) & 1) {
                gd = Math.min(gd, Math.hypot(gx - (-0.8 + ci * 0.4), gy - (-0.9 + ri * 0.3)) + 0.12);
              }
            }
          }
        }
        textCov = Math.max(textCov, Math.max(0, Math.min(1, 1 - (gd - stroke) / aa)));
      }
      if (textCov > 0) {
        const ta = (textCov * fg[3]) / 255;
        r = fg[0] * ta + r * (1 - ta);
        g = fg[1] * ta + g * (1 - ta);
        b = fg[2] * ta + b * (1 - ta);
      }

      const off = rowOff + 1 + px * 4;
      raw[off] = Math.round(r);
      raw[off + 1] = Math.round(g);
      raw[off + 2] = Math.round(b);
      raw[off + 3] = a;
    }
  }

  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const idat = zlib.deflateSync(raw);
  const crc = (type: string, data: Buffer) => {
    const typeBuf = Buffer.from(type, "ascii");
    const combined = Buffer.concat([typeBuf, data]);
    const c = zlib.crc32(combined) >>> 0;
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length, 0);
    const cBuf = Buffer.alloc(4);
    cBuf.writeUInt32BE(c, 0);
    return Buffer.concat([len, combined, cBuf]);
  };
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    crc("IHDR", ihdr),
    crc("IDAT", idat),
    crc("IEND", Buffer.alloc(0)),
  ]);
}

function encodeWebIco(entries: Array<{ size: number; png: Buffer }>): Buffer {
  const hdr = Buffer.alloc(6);
  hdr.writeUInt16LE(1, 2);
  hdr.writeUInt16LE(entries.length, 4);
  const dir = Buffer.alloc(entries.length * 16);
  let offset = 6 + dir.length;
  for (let i = 0; i < entries.length; i += 1) {
    const { size, png } = entries[i];
    const base = i * 16;
    const dim = size >= 256 ? 0 : size;
    dir[base] = dim;
    dir[base + 1] = dim;
    dir.writeUInt16LE(1, base + 4);
    dir.writeUInt16LE(32, base + 6);
    dir.writeUInt32LE(png.length, base + 8);
    dir.writeUInt32LE(offset, base + 12);
    offset += png.length;
  }
  return Buffer.concat([hdr, dir, ...entries.map((e) => e.png)]);
}

function sha256Hex(buf: Buffer): string {
  return crypto.createHash("sha256").update(buf).digest("hex");
}

/**
 * Generates default Next.js Web app icons (`app/icon.png`, `app/apple-icon.png`, `public/favicon.ico`)
 * from `pingnative.config.ts` when user-provided icons are absent.
 */
export function syncWebIcons(projectDir: string = process.cwd()): void {
  const appDir = ["app", "src/app"]
    .map((rel) => path.join(projectDir, rel))
    .find((dir) => fs.existsSync(dir) && fs.statSync(dir).isDirectory());
  if (!appDir) return;

  const cfg = loadWebIconConfig(projectDir);
  const outDir = path.join(projectDir, ".pingnative");
  const manifestPath = path.join(outDir, "web-icon.json");
  let managed: Record<string, string> = {};
  if (fs.existsSync(manifestPath)) {
    try {
      managed = JSON.parse(fs.readFileSync(manifestPath, "utf8"))?.hashes ?? {};
    } catch {
      managed = {};
    }
  }

  const writeManaged = (targetPath: string, bytes: Buffer): boolean => {
    const rel = path.relative(projectDir, targetPath).split(path.sep).join("/");
    if (fs.existsSync(targetPath)) {
      const currentHash = sha256Hex(fs.readFileSync(targetPath));
      if (!managed[rel] || managed[rel] !== currentHash) {
        return false; // Preserve user-supplied custom icon
      }
      if (currentHash === sha256Hex(bytes)) {
        return true;
      }
    }
    fs.mkdirSync(path.dirname(targetPath), { recursive: true });
    fs.writeFileSync(targetPath, bytes);
    managed[rel] = sha256Hex(bytes);
    return true;
  };

  // Respect existing custom SVG/ICO icons directly authored inside `app/`
  const hasUserAppSvgOrIco = ["icon.svg", "favicon.ico"].some((f) => {
    const p = path.join(appDir, f);
    return fs.existsSync(p) && !managed[path.relative(projectDir, p).split(path.sep).join("/")];
  });
  if (hasUserAppSvgOrIco) return;

  if (cfg.src) {
    const srcPath = path.resolve(projectDir, cfg.src);
    if (fs.existsSync(srcPath) && fs.statSync(srcPath).isFile()) {
      const ext = path.extname(srcPath).toLowerCase();
      const data = fs.readFileSync(srcPath);
      if (ext === ".ico") {
        writeManaged(path.join(projectDir, "public", "favicon.ico"), data);
      } else if (ext === ".png" || ext === ".jpg" || ext === ".jpeg" || ext === ".webp") {
        writeManaged(path.join(appDir, `icon${ext}`), data);
        if (ext === ".png") {
          writeManaged(path.join(appDir, "apple-icon.png"), data);
        }
      }
      fs.mkdirSync(outDir, { recursive: true });
      fs.writeFileSync(manifestPath, JSON.stringify({ hashes: managed }, null, 2) + "\n", "utf8");
      return;
    }
  }

  const bg = parseHexRgba(cfg.backgroundColor, [0x25, 0x63, 0xeb, 0xff]);
  const fg = parseHexRgba(cfg.foregroundColor, [0xff, 0xff, 0xff, 0xff]);
  const label = iconMonogram(cfg);

  writeManaged(path.join(appDir, "icon.png"), renderDefaultPng(96, bg, fg, label));
  writeManaged(path.join(appDir, "apple-icon.png"), renderDefaultPng(180, bg, fg, label));
  const ico = encodeWebIco([
    { size: 16, png: renderDefaultPng(16, bg, fg, label) },
    { size: 32, png: renderDefaultPng(32, bg, fg, label) },
  ]);
  writeManaged(path.join(projectDir, "public", "favicon.ico"), ico);

  fs.mkdirSync(outDir, { recursive: true });
  fs.writeFileSync(manifestPath, JSON.stringify({ hashes: managed }, null, 2) + "\n", "utf8");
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
  const { pingnativeDir, rewrites: userRewrites, ...restConfig } = nextConfig as T & {
    rewrites?: () => Promise<unknown> | unknown;
  };
  const resolvedDir = pingnativeDir ?? process.cwd();
  syncWebFontsCss(resolvedDir);
  syncWebIcons(resolvedDir);

  const existing = Array.isArray(restConfig.transpilePackages)
    ? restConfig.transpilePackages
    : [];

  const publicAliasRule = {
    source: "/public/:path*",
    destination: "/:path*",
  };

  return {
    ...restConfig,
    reactStrictMode: restConfig.reactStrictMode ?? true,
    rewrites: async () => {
      if (typeof userRewrites !== "function") {
        return [publicAliasRule];
      }
      const existingRewrites = await userRewrites();
      if (Array.isArray(existingRewrites)) {
        return [...existingRewrites, publicAliasRule];
      }
      if (existingRewrites && typeof existingRewrites === "object") {
        const obj = existingRewrites as {
          beforeFiles?: unknown[];
          afterFiles?: unknown[];
          fallback?: unknown[];
        };
        return {
          ...obj,
          beforeFiles: [...(obj.beforeFiles ?? []), publicAliasRule],
        };
      }
      return [publicAliasRule];
    },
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
  } as unknown as T;
}
