export type TargetPlatform = "web" | "desktop" | "android" | "ios";

export interface DashboardMetric {
  id: string;
  label: string;
  value: string;
  detail: string;
}

export interface CompilationTargetModel {
  platform: TargetPlatform;
  runtime: string;
  renderer: string;
  jsEngineUsed: boolean;
  status: "ready" | "preview";
}

export interface ActivityModel {
  id: string;
  title: string;
  target: TargetPlatform;
  timestamp: string;
}

export const DASHBOARD_METRICS: DashboardMetric[] = [
  {
    id: "m_routes",
    label: "App Router Pages",
    value: "3",
    detail: "/, /dashboard, /login",
  },
  {
    id: "m_aot",
    label: "Native JS VM Overhead",
    value: "0 MB",
    detail: "AOT compiled via PingCompiler",
  },
  {
    id: "m_ssr",
    label: "Web SSR & SEO",
    value: "Enabled",
    detail: "Next.js App Router + React 19",
  },
  {
    id: "m_targets",
    label: "Target Platforms",
    value: "4",
    detail: "Web, Windows, Android, iOS",
  },
];

export const COMPILATION_TARGETS: CompilationTargetModel[] = [
  {
    platform: "web",
    runtime: "Next.js SSR + React DOM",
    renderer: "HTML / Tailwind CSS",
    jsEngineUsed: true,
    status: "ready",
  },
  {
    platform: "desktop",
    runtime: "PingCompiler Rust/LLVM AOT",
    renderer: "Win32 PingEngine",
    jsEngineUsed: false,
    status: "ready",
  },
  {
    platform: "android",
    runtime: "Rust AOT + JNI C ABI",
    renderer: "SurfaceView / Skia Bridge",
    jsEngineUsed: false,
    status: "preview",
  },
  {
    platform: "ios",
    runtime: "Rust AOT + Swift C ABI",
    renderer: "UIKit / Metal Bridge",
    jsEngineUsed: false,
    status: "preview",
  },
];

export const RECENT_ACTIVITY: ActivityModel[] = [
  {
    id: "act_1",
    title: "Compiled app/page.tsx to HomeNativeApp",
    target: "desktop",
    timestamp: "Just now",
  },
  {
    id: "act_2",
    title: "Hydrated App Router SSR bundle",
    target: "web",
    timestamp: "2 mins ago",
  },
  {
    id: "act_3",
    title: "Synced C ABI header pingnative_engine.h",
    target: "ios",
    timestamp: "5 mins ago",
  },
];
