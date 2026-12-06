export interface PingStyle {
  displayFlex: boolean;
  displayGrid?: boolean;
  displayNone?: boolean;
  gridCols?: number;
  flexDirection: "row" | "column";
  flexWrap?: boolean;
  alignItems: "stretch" | "flex-start" | "center" | "flex-end";
  justifyContent:
    | "flex-start"
    | "center"
    | "flex-end"
    | "space-between"
    | "space-around"
    | "space-evenly";
  padding: number;
  paddingHorizontal?: number;
  paddingVertical?: number;
  gap: number;
  fontSize?: number;
  fontWeight?: "normal" | "bold";
  textAlign?: "left" | "center" | "right";
  backgroundColor?: string;
  textColor?: string;
  borderColor?: string;
  borderRadius?: number;
  borderWidth?: number;
  opacity?: number;
}

const SHADES = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950] as const;

const PALETTE: Record<string, readonly string[]> = {
  slate: ["#f8fafc", "#f1f5f9", "#e2e8f0", "#cbd5e1", "#94a3b8", "#64748b", "#475569", "#334155", "#1e293b", "#0f172a", "#020617"],
  gray: ["#f9fafb", "#f3f4f6", "#e5e7eb", "#d1d5db", "#9ca3af", "#6b7280", "#4b5563", "#374151", "#1f2937", "#111827", "#030712"],
  zinc: ["#fafafa", "#f4f4f5", "#e4e4e7", "#d4d4d8", "#a1a1aa", "#71717a", "#52525b", "#3f3f46", "#27272a", "#18181b", "#09090b"],
  neutral: ["#fafafa", "#f5f5f5", "#e5e5e5", "#d4d4d4", "#a3a3a3", "#737373", "#525252", "#404040", "#262626", "#171717", "#0a0a0a"],
  stone: ["#fafaf9", "#f5f5f4", "#e7e5e4", "#d6d3d1", "#a8a29e", "#78716c", "#57534e", "#44403c", "#292524", "#1c1917", "#0c0a09"],
  red: ["#fef2f2", "#fee2e2", "#fecaca", "#fca5a5", "#f87171", "#ef4444", "#dc2626", "#b91c1c", "#991b1b", "#7f1d1d", "#450a0a"],
  orange: ["#fff7ed", "#ffedd5", "#fed7aa", "#fdba74", "#fb923c", "#f97316", "#ea580c", "#c2410c", "#9a3412", "#7c2d12", "#431407"],
  amber: ["#fffbeb", "#fef3c7", "#fde68a", "#fcd34d", "#fbbf24", "#f59e0b", "#d97706", "#b45309", "#92400e", "#78350f", "#451a03"],
  yellow: ["#fefce8", "#fef9c3", "#fef08a", "#fde047", "#facc15", "#eab308", "#ca8a04", "#a16207", "#854d0e", "#713f12", "#422006"],
  lime: ["#f7fee7", "#ecfccb", "#d9f99d", "#bef264", "#a3e635", "#84cc16", "#65a30d", "#4d7c0f", "#3f6212", "#365314", "#1a2e05"],
  green: ["#f0fdf4", "#dcfce7", "#bbf7d0", "#86efac", "#4ade80", "#22c55e", "#16a34a", "#15803d", "#166534", "#14532d", "#052e16"],
  emerald: ["#ecfdf5", "#d1fae5", "#a7f3d0", "#6ee7b7", "#34d399", "#10b981", "#059669", "#047857", "#065f46", "#064e3b", "#022c22"],
  teal: ["#f0fdfa", "#ccfbf1", "#99f6e4", "#5eead4", "#2dd4bf", "#14b8a6", "#0d9488", "#0f766e", "#115e59", "#134e4a", "#042f2e"],
  cyan: ["#ecfeff", "#cffafe", "#a5f3fc", "#67e8f9", "#22d3ee", "#06b6d4", "#0891b2", "#0e7490", "#155e75", "#164e63", "#083344"],
  sky: ["#f0f9ff", "#e0f2fe", "#bae6fd", "#7dd3fc", "#38bdf8", "#0ea5e9", "#0284c7", "#0369a1", "#075985", "#0c4a6e", "#082f49"],
  blue: ["#eff6ff", "#dbeafe", "#bfdbfe", "#93c5fd", "#60a5fa", "#3b82f6", "#2563eb", "#1d4ed8", "#1e40af", "#1e3a8a", "#172554"],
  indigo: ["#eef2ff", "#e0e7ff", "#c7d2fe", "#a5b4fc", "#818cf8", "#6366f1", "#4f46e5", "#4338ca", "#3730a3", "#312e81", "#1e1b4b"],
  violet: ["#f5f3ff", "#ede9fe", "#ddd6fe", "#c4b5fd", "#a78bfa", "#8b5cf6", "#7c3aed", "#6d28d9", "#5b21b6", "#4c1d95", "#2e1065"],
  purple: ["#faf5ff", "#f3e8ff", "#e9d5ff", "#d8b4fe", "#c084fc", "#a855f7", "#9333ea", "#7e22ce", "#6b21a8", "#581c87", "#3b0764"],
  fuchsia: ["#fdf4ff", "#fae8ff", "#f5d0fe", "#f0abfc", "#e879f9", "#d946ef", "#c026d3", "#a21caf", "#86198f", "#701a75", "#4a044e"],
  pink: ["#fdf2f8", "#fce7f3", "#fbcfe8", "#f9a8d4", "#f472b6", "#ec4899", "#db2777", "#be185d", "#9d174d", "#831843", "#500724"],
  rose: ["#fff1f2", "#ffe4e6", "#fecdd3", "#fda4af", "#fb7185", "#f43f5e", "#e11d48", "#be123c", "#9f1239", "#881337", "#4c0519"],
};

const TEXT_SIZES: Record<string, number> = {
  xs: 12,
  sm: 14,
  base: 16,
  lg: 18,
  xl: 20,
  "2xl": 24,
  "3xl": 30,
  "4xl": 36,
  "5xl": 48,
  "6xl": 60,
  "7xl": 72,
  "8xl": 96,
  "9xl": 128,
};

const RADII: Record<string, number> = {
  none: 0,
  xs: 2,
  sm: 2,
  md: 6,
  lg: 8,
  xl: 12,
  "2xl": 16,
  "3xl": 24,
  full: 9999,
};

function parseArbitraryPx(raw: string): number | undefined {
  if (!raw.startsWith("[") || !raw.endsWith("]")) return undefined;
  const inner = raw.slice(1, -1);
  if (inner.endsWith("px")) return Number(inner.slice(0, -2));
  if (inner.endsWith("rem") || inner.endsWith("em")) {
    const unitLen = inner.endsWith("rem") ? 3 : 2;
    return Number(inner.slice(0, -unitLen)) * 16;
  }
  const n = Number(inner);
  return Number.isNaN(n) ? undefined : n;
}

function parseSpacing(raw: string): number | undefined {
  if (raw === "px") return 1;
  const arb = parseArbitraryPx(raw);
  if (arb !== undefined) return arb;
  const n = Number(raw);
  return Number.isNaN(n) ? undefined : n * 4;
}

function applyHexAlpha(hex: string, alphaPct: number): string {
  const clean = hex.slice(1);
  if (clean.length !== 6 && clean.length !== 8) return hex;
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  const a = Math.max(0, Math.min(1, alphaPct / 100));
  return `rgba(${r}, ${g}, ${b}, ${Number(a.toFixed(3))})`;
}

function parseColorToken(raw: string): string | undefined {
  const slashIdx = raw.indexOf("/");
  const baseName = slashIdx >= 0 ? raw.slice(0, slashIdx) : raw;
  const alphaRaw = slashIdx >= 0 ? raw.slice(slashIdx + 1) : undefined;

  let hex: string | undefined;
  if (baseName.startsWith("[#") && baseName.endsWith("]")) {
    hex = baseName.slice(1, -1);
  } else if (baseName === "white") {
    hex = "#ffffff";
  } else if (baseName === "black") {
    hex = "#000000";
  } else if (baseName === "transparent") {
    return "transparent";
  } else {
    const dash = baseName.lastIndexOf("-");
    if (dash > 0) {
      const family = baseName.slice(0, dash);
      const shade = Number(baseName.slice(dash + 1));
      const idx = SHADES.indexOf(shade as (typeof SHADES)[number]);
      if (idx >= 0 && PALETTE[family]) {
        hex = PALETTE[family][idx];
      }
    }
  }

  if (!hex) return undefined;
  if (alphaRaw !== undefined) {
    const pct = Number(alphaRaw);
    if (!Number.isNaN(pct) && hex.startsWith("#")) {
      return applyHexAlpha(hex, pct);
    }
  }
  return hex;
}

export function parsePingClasses(className: string): PingStyle {
  const style: PingStyle = {
    displayFlex: false,
    flexDirection: "column",
    alignItems: "stretch",
    justifyContent: "flex-start",
    padding: 0,
    gap: 0,
  };

  for (const rawToken of className.trim().split(/\s+/)) {
    if (!rawToken || rawToken.includes(":")) continue;
    const token = rawToken.startsWith("!") ? rawToken.slice(1) : rawToken;

    if (token === "hidden") style.displayNone = true;
    else if (token === "flex" || token === "flex-row" || token === "inline-flex") {
      style.displayNone = false;
      style.displayFlex = true;
      style.displayGrid = false;
      style.flexDirection = "row";
    } else if (token === "flex-col" || token === "block") {
      style.displayNone = false;
      style.displayFlex = true;
      style.displayGrid = false;
      style.flexDirection = "column";
    } else if (token === "grid") {
      style.displayNone = false;
      style.displayGrid = true;
      style.displayFlex = false;
      style.gridCols = style.gridCols ?? 1;
    } else if (token.startsWith("grid-cols-")) {
      const n = Number(token.slice(10));
      if (!Number.isNaN(n) && n > 0) style.gridCols = n;
    } else if (token === "flex-wrap") style.flexWrap = true;
    else if (token === "items-start") style.alignItems = "flex-start";
    else if (token === "items-center") style.alignItems = "center";
    else if (token === "items-end") style.alignItems = "flex-end";
    else if (token === "items-stretch") style.alignItems = "stretch";
    else if (token === "justify-start") style.justifyContent = "flex-start";
    else if (token === "justify-center") style.justifyContent = "center";
    else if (token === "justify-end") style.justifyContent = "flex-end";
    else if (token === "justify-between") style.justifyContent = "space-between";
    else if (token === "justify-around") style.justifyContent = "space-around";
    else if (token === "justify-evenly") style.justifyContent = "space-evenly";
    else if (token === "text-left") style.textAlign = "left";
    else if (token === "text-center") style.textAlign = "center";
    else if (token === "text-right") style.textAlign = "right";
    else if (token === "font-bold" || token === "font-semibold" || token === "font-extrabold" || token === "font-black") {
      style.fontWeight = "bold";
    } else if (token === "font-normal" || token === "font-medium" || token === "font-light" || token === "font-thin") {
      style.fontWeight = "normal";
    } else if (token.startsWith("p-")) {
      const px = parseSpacing(token.slice(2));
      if (px !== undefined) style.padding = px;
    } else if (token.startsWith("px-")) {
      const px = parseSpacing(token.slice(3));
      if (px !== undefined) style.paddingHorizontal = px;
    } else if (token.startsWith("py-")) {
      const px = parseSpacing(token.slice(3));
      if (px !== undefined) style.paddingVertical = px;
    } else if (token.startsWith("gap-") || token.startsWith("space-x-") || token.startsWith("space-y-")) {
      const raw = token.startsWith("gap-") ? token.slice(4) : token.slice(8);
      const px = parseSpacing(raw);
      if (px !== undefined) style.gap = px;
    } else if (token.startsWith("opacity-")) {
      const op = Number(token.slice(8));
      if (!Number.isNaN(op)) style.opacity = Math.max(0, Math.min(1, op / 100));
    } else if (token.startsWith("bg-")) {
      const c = parseColorToken(token.slice(3));
      if (c) style.backgroundColor = c;
    } else if (token.startsWith("text-")) {
      const rest = token.slice(5);
      const sizeKey = rest.split("/")[0];
      const sz = TEXT_SIZES[sizeKey] ?? parseArbitraryPx(sizeKey);
      if (sz !== undefined) {
        style.fontSize = sz;
      } else {
        const c = parseColorToken(rest);
        if (c) style.textColor = c;
      }
    } else if (token === "rounded") {
      style.borderRadius = 4;
    } else if (token.startsWith("rounded-")) {
      const raw = token.slice(8);
      style.borderRadius = RADII[raw] ?? parseArbitraryPx(raw) ?? style.borderRadius;
    } else if (token === "border" || token === "border-b" || token === "border-t" || token === "border-l" || token === "border-r") {
      style.borderWidth = 1;
      style.borderColor = style.borderColor ?? "#cbd5e1";
    } else if (token.startsWith("border-")) {
      const rest = token.slice(7);
      const w = parseArbitraryPx(rest) ?? (rest === "0" || rest === "2" || rest === "4" || rest === "8" ? Number(rest) : undefined);
      if (w !== undefined) style.borderWidth = w;
      else {
        const c = parseColorToken(rest);
        if (c) style.borderColor = c;
      }
    }
  }

  return style;
}
