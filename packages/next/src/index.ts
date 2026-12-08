import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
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

function loadDefaultIconPng(): Buffer | null {
  const here = path.dirname(fileURLToPath(import.meta.url));
  const candidates = [
    path.resolve(here, "..", "assets", "default-icon.png"),
    path.resolve(here, "..", "..", "..", "docs", "icon.png"),
  ];
  for (const cand of candidates) {
    if (fs.existsSync(cand) && fs.statSync(cand).isFile()) {
      return fs.readFileSync(cand);
    }
  }
  return null;
}

function paethPredictor(a: number, b: number, c: number): number {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  return pb <= pc ? b : c;
}

function decodePngRgba(data: Buffer): { width: number; height: number; rgba: Uint8Array } | null {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  if (data.length < 33 || !data.subarray(0, 8).equals(sig)) return null;

  let pos = 8;
  let width = 0;
  let height = 0;
  let bitDepth = 0;
  let colorType = 0;
  let seenIhdr = false;
  const plteParts: Buffer[] = [];
  const trnsParts: Buffer[] = [];
  const idatParts: Buffer[] = [];

  while (pos + 12 <= data.length) {
    const len = data.readUInt32BE(pos);
    const kind = data.subarray(pos + 4, pos + 8).toString("ascii");
    const payloadStart = pos + 8;
    const payloadEnd = payloadStart + len;
    if (payloadEnd + 4 > data.length) return null;
    const payload = data.subarray(payloadStart, payloadEnd);
    pos = payloadEnd + 4;

    if (kind === "IHDR") {
      if (payload.length !== 13) return null;
      width = payload.readUInt32BE(0);
      height = payload.readUInt32BE(4);
      bitDepth = payload[8];
      colorType = payload[9];
      if (!width || !height || bitDepth !== 8 || payload[10] !== 0 || payload[11] !== 0 || payload[12] !== 0) {
        return null;
      }
      seenIhdr = true;
    } else if (kind === "PLTE") {
      plteParts.push(payload);
    } else if (kind === "tRNS") {
      trnsParts.push(payload);
    } else if (kind === "IDAT") {
      idatParts.push(payload);
    } else if (kind === "IEND") {
      break;
    }
  }

  if (!seenIhdr || idatParts.length === 0) return null;
  const bppMap: Record<number, number> = { 0: 1, 2: 3, 3: 1, 4: 2, 6: 4 };
  const bpp = bppMap[colorType];
  if (!bpp) return null;

  const raw = zlib.inflateSync(Buffer.concat(idatParts));
  const stride = width * bpp;
  if (raw.length < height * (stride + 1)) return null;

  const unfiltered = new Uint8Array(height * stride);
  for (let y = 0; y < height; y += 1) {
    const rowStart = y * (stride + 1);
    const filter = raw[rowStart];
    const dstOff = y * stride;
    const prevOff = (y - 1) * stride;
    for (let i = 0; i < stride; i += 1) {
      const x = raw[rowStart + 1 + i];
      const a = i >= bpp ? unfiltered[dstOff + i - bpp] : 0;
      const b = y > 0 ? unfiltered[prevOff + i] : 0;
      const c = y > 0 && i >= bpp ? unfiltered[prevOff + i - bpp] : 0;
      let val = x;
      if (filter === 1) val = (x + a) & 0xff;
      else if (filter === 2) val = (x + b) & 0xff;
      else if (filter === 3) val = (x + ((a + b) >> 1)) & 0xff;
      else if (filter === 4) val = (x + paethPredictor(a, b, c)) & 0xff;
      else if (filter !== 0) return null;
      unfiltered[dstOff + i] = val;
    }
  }

  const rgba = new Uint8Array(width * height * 4);
  if (colorType === 6) {
    rgba.set(unfiltered);
  } else if (colorType === 2) {
    for (let i = 0; i < width * height; i += 1) {
      rgba[i * 4] = unfiltered[i * 3];
      rgba[i * 4 + 1] = unfiltered[i * 3 + 1];
      rgba[i * 4 + 2] = unfiltered[i * 3 + 2];
      rgba[i * 4 + 3] = 255;
    }
  } else if (colorType === 0) {
    for (let i = 0; i < width * height; i += 1) {
      const g = unfiltered[i];
      rgba[i * 4] = g;
      rgba[i * 4 + 1] = g;
      rgba[i * 4 + 2] = g;
      rgba[i * 4 + 3] = 255;
    }
  } else if (colorType === 4) {
    for (let i = 0; i < width * height; i += 1) {
      const g = unfiltered[i * 2];
      rgba[i * 4] = g;
      rgba[i * 4 + 1] = g;
      rgba[i * 4 + 2] = g;
      rgba[i * 4 + 3] = unfiltered[i * 2 + 1];
    }
  } else if (colorType === 3) {
    const plte = Buffer.concat(plteParts);
    const trns = Buffer.concat(trnsParts);
    for (let i = 0; i < width * height; i += 1) {
      const pi = unfiltered[i];
      if (pi * 3 + 2 >= plte.length) return null;
      rgba[i * 4] = plte[pi * 3];
      rgba[i * 4 + 1] = plte[pi * 3 + 1];
      rgba[i * 4 + 2] = plte[pi * 3 + 2];
      rgba[i * 4 + 3] = pi < trns.length ? trns[pi] : 255;
    }
  }
  return { width, height, rgba };
}

function resizeRgbaBox(src: Uint8Array, sw: number, sh: number, dw: number, dh: number): Uint8Array {
  const out = new Uint8Array(dw * dh * 4);
  if (dw === sw && dh === sh) {
    out.set(src.subarray(0, dw * dh * 4));
    return out;
  }
  const scaleX = sw / dw;
  const scaleY = sh / dh;
  for (let dy = 0; dy < dh; dy += 1) {
    const sy0 = dy * scaleY;
    const sy1 = (dy + 1) * scaleY;
    const iy0 = Math.min(sh - 1, Math.floor(sy0));
    const iy1 = Math.min(sh - 1, Math.max(iy0, Math.ceil(sy1) - 1));
    for (let dx = 0; dx < dw; dx += 1) {
      const sx0 = dx * scaleX;
      const sx1 = (dx + 1) * scaleX;
      const ix0 = Math.min(sw - 1, Math.floor(sx0));
      const ix1 = Math.min(sw - 1, Math.max(ix0, Math.ceil(sx1) - 1));
      let sr = 0;
      let sg = 0;
      let sb = 0;
      let sa = 0;
      let tw = 0;
      for (let sy = iy0; sy <= iy1; sy += 1) {
        const wy = Math.max(0, Math.min(sy1, sy + 1) - Math.max(sy0, sy));
        for (let sx = ix0; sx <= ix1; sx += 1) {
          const wx = Math.max(0, Math.min(sx1, sx + 1) - Math.max(sx0, sx));
          const w = wx * wy;
          const p = (sy * sw + sx) * 4;
          const a = src[p + 3] / 255;
          sr += src[p] * a * w;
          sg += src[p + 1] * a * w;
          sb += src[p + 2] * a * w;
          sa += src[p + 3] * w;
          tw += w;
        }
      }
      const di = (dy * dw + dx) * 4;
      if (tw > 0 && sa > 0) {
        const an = sa / 255;
        out[di] = Math.min(255, Math.max(0, Math.round(sr / an)));
        out[di + 1] = Math.min(255, Math.max(0, Math.round(sg / an)));
        out[di + 2] = Math.min(255, Math.max(0, Math.round(sb / an)));
        out[di + 3] = Math.min(255, Math.max(0, Math.round(sa / tw)));
      }
    }
  }
  return out;
}

function encodePngRgba(width: number, height: number, rgba: Uint8Array): Buffer {
  const rowBytes = width * 4 + 1;
  const raw = Buffer.alloc(rowBytes * height);
  for (let py = 0; py < height; py += 1) {
    const rowOff = py * rowBytes;
    raw[rowOff] = 0;
    raw.set(rgba.subarray(py * width * 4, (py + 1) * width * 4), rowOff + 1);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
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

function buildIcoFromPng(pngBytes: Buffer): Buffer | null {
  const decoded = decodePngRgba(pngBytes);
  if (!decoded) return null;
  const entries = [16, 32].map((size) => ({
    size,
    png: encodePngRgba(size, size, resizeRgbaBox(decoded.rgba, decoded.width, decoded.height, size, size)),
  }));
  return encodeWebIco(entries);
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
          const ico = buildIcoFromPng(data);
          if (ico) {
            writeManaged(path.join(projectDir, "public", "favicon.ico"), ico);
          }
        }
      }
      fs.mkdirSync(outDir, { recursive: true });
      fs.writeFileSync(manifestPath, JSON.stringify({ hashes: managed }, null, 2) + "\n", "utf8");
      return;
    }
  }

  const defaultIconPng = loadDefaultIconPng();
  if (!defaultIconPng) return;

  writeManaged(path.join(appDir, "icon.png"), defaultIconPng);
  writeManaged(path.join(appDir, "apple-icon.png"), defaultIconPng);
  const ico = buildIcoFromPng(defaultIconPng);
  if (ico) {
    writeManaged(path.join(projectDir, "public", "favicon.ico"), ico);
  }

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
