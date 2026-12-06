import fs from "node:fs";
import path from "node:path";

export interface PingRouteEntry {
  routePath: string;
  pageFile: string;
  layoutFiles: string[];
}

export function scanAppRoutes(appDir: string): PingRouteEntry[] {
  const routes: PingRouteEntry[] = [];
  if (!fs.existsSync(appDir)) {
    return routes;
  }

  function walk(dir: string, layouts: string[]) {
    const layoutFile = path.join(dir, "layout.tsx");
    const nextLayouts = fs.existsSync(layoutFile) ? [...layouts, layoutFile] : layouts;

    const pageFile = path.join(dir, "page.tsx");
    if (fs.existsSync(pageFile)) {
      routes.push({
        routePath: toRoutePath(appDir, dir),
        pageFile,
        layoutFiles: nextLayouts,
      });
    }

    for (const entry of fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
      if (entry.isDirectory()) {
        walk(path.join(dir, entry.name), nextLayouts);
      }
    }
  }

  walk(appDir, []);
  return routes.sort((a, b) => a.routePath.localeCompare(b.routePath));
}

function toRoutePath(rootDir: string, dir: string): string {
  const rel = path.relative(rootDir, dir);
  if (!rel) return "/";
  const segments = rel
    .split(path.sep)
    .filter((s) => !(s.startsWith("(") && s.endsWith(")")))
    .map((s) => (s.startsWith("[") && s.endsWith("]") ? `:${s.slice(1, -1)}` : s));
  return segments.length === 0 ? "/" : `/${segments.join("/")}`;
}
