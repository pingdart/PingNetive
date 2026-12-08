import type { ReactNode } from "react";

export { os, type PingOS } from "./os.js";
export { stor, storage, type PingStorage, type StorPrimitive } from "./stor.js";
export {
  computeVirtualWindow,
  VirtualList,
  VirtualGrid,
  SectionList,
  type VirtualListProps,
  type VirtualGridProps,
  type SectionListProps,
  type VirtualSection,
  type VirtualWindowSlice,
} from "./virtual.js";
export {
  native,
  NativeApiError,
  type NativeCapabilities,
  type NativeErrorCode,
  type NativeModuleBase,
  type NativeSupportLevel,
  type PermissionResult,
  type PermissionState,
  type PingNativeBridgeHandler,
  type PingNativeModules,
} from "./native/index.js";

export type NativePermissionName =
  | "camera"
  | "microphone"
  | "photos"
  | "bluetooth"
  | "location"
  | "backgroundLocation"
  | "notifications"
  | "biometrics"
  | "nfc"
  | "contacts"
  | "calendar"
  | "storage"
  | "phone"
  | "sms";

export type PingTarget = "web" | "desktop" | "macos" | "windows" | "linux" | "android" | "ios";

export type AndroidAbi = "arm64-v8a" | "armeabi-v7a" | "x86_64";

export type SafeAreaIconStyle = "dark" | "light" | "auto";

export interface AppIconConfig {
  /** Path relative to project root to a custom app icon PNG/WebP (e.g. "./assets/icon.png"). */
  src?: string;
  /** Background hex color used for Android adaptive icon background when customized (defaults to corner color of the default icon). */
  backgroundColor?: string;
  /** Optional foreground tint metadata (retained for backwards config compatibility). */
  foregroundColor?: string;
  /** Optional legacy monogram metadata (retained for backwards config compatibility). */
  text?: string;
  /** Generate Android 8+ adaptive launcher icon layers (default true). */
  adaptive?: boolean;
}

export interface AppFontsConfig {
  /** Custom font family override (auto-detected from font metadata when omitted). */
  family?: string;
  /** Directory containing `.ttf`/`.otf` fonts relative to project root (default "./public/fonts"). */
  dir?: string;
  /** Explicit regular font file path (auto-detected from `dir` when omitted). */
  regular?: string;
  /** Explicit bold font file path (auto-detected from `dir` when omitted). */
  bold?: string;
}

export interface SafeAreaConfig {
  enabled?: boolean;
  top?: boolean;
  bottom?: boolean;
  /** Top safe-area / status-bar background color in hex (default "#FFFFFF"). */
  backgroundColor?: string;
  /** Bottom safe-area / navigation-bar background color in hex (defaults to backgroundColor). */
  bottomBackgroundColor?: string;
  /** Status-bar & navigation-bar icon color: "dark" (black icons, default), "light" (white icons), or "auto". */
  iconStyle?: SafeAreaIconStyle;
}

export interface FirebaseConfig {
  enabled?: boolean;
  /** Path relative to project root for Android `google-services.json` */
  googleServicesJson?: string;
  /** Path relative to project root for iOS `GoogleService-Info.plist` */
  googleServiceInfoPlist?: string;
  /** Optional Web Firebase config for Next.js */
  web?: {
    apiKey?: string;
    authDomain?: string;
    projectId?: string;
    storageBucket?: string;
    messagingSenderId?: string;
    appId?: string;
  };
}

export interface PingNativeConfig {
  /** Human-readable application display name (used on Android, iOS, Desktop, Web). */
  appName: string;
  /** Android package / applicationId (e.g. "com.company.myapp"). Falls back to `bundleId`. */
  packageName?: string;
  /** iOS CFBundleIdentifier (e.g. "com.company.myapp"). */
  bundleId?: string;
  version?: string;
  versionCode?: number;
  /** App launcher icon: path string ("./assets/icon.png") or icon options. Defaults to the official PingNative logo PNG (`docs/icon.png`). */
  icon?: string | AppIconConfig;
  /** Custom fonts configuration. Defaults to auto-discovering `.ttf`/`.otf` files in `./public/fonts`. */
  fonts?: AppFontsConfig;
  targets: PingTarget[];
  web?: {
    ssr?: boolean;
    basePath?: string;
  };
  native?: {
    renderer?: "skia" | "wgpu" | "platform";
    strictAot?: boolean;
    /** Controls status-bar / notch / home-indicator safe area insets on Android & iOS. */
    safeArea?: boolean | SafeAreaConfig;
    /** Declared native device capabilities & OS permissions for AndroidManifest / iOS Info.plist. */
    permissions?: NativePermissionName[];
  };
  android?: {
    minSdk?: number;
    targetSdk?: number;
    compileSdk?: number;
    abis?: AndroidAbi[];
  };
  ios?: {
    deploymentTarget?: string;
  };
  firebase?: FirebaseConfig;
}

export function defineConfig(config: PingNativeConfig): PingNativeConfig {
  const safeArea =
    typeof config.native?.safeArea === "boolean"
      ? {
          enabled: config.native.safeArea,
          top: config.native.safeArea,
          bottom: config.native.safeArea,
          backgroundColor: "#FFFFFF",
          bottomBackgroundColor: "#FFFFFF",
          iconStyle: "dark" as SafeAreaIconStyle,
        }
      : {
          enabled: true,
          top: true,
          bottom: true,
          backgroundColor: "#FFFFFF",
          bottomBackgroundColor: config.native?.safeArea?.backgroundColor ?? "#FFFFFF",
          iconStyle: "dark" as SafeAreaIconStyle,
          ...config.native?.safeArea,
        };

  const resolvedIcon =
    typeof config.icon === "string"
      ? {
          src: config.icon,
          backgroundColor: "#2563EB",
          foregroundColor: "#FFFFFF",
          adaptive: true,
        }
      : {
          backgroundColor: "#2563EB",
          foregroundColor: "#FFFFFF",
          adaptive: true,
          ...config.icon,
        };

  const resolvedFonts = {
    dir: "./public/fonts",
    ...config.fonts,
  };

  return {
    version: "0.1.0",
    versionCode: 1,
    icon: resolvedIcon,
    fonts: resolvedFonts,
    packageName: config.packageName ?? config.bundleId ?? "dev.pingnative.app",
    bundleId: config.bundleId ?? config.packageName ?? "dev.pingnative.app",
    web: { ssr: true, ...config.web },
    native: {
      renderer: "platform",
      strictAot: true,
      ...config.native,
      safeArea,
    },
    android: {
      minSdk: 24,
      targetSdk: 35,
      compileSdk: 35,
      ...config.android,
    },
    ios: {
      deploymentTarget: "15.0",
      ...config.ios,
    },
    firebase: {
      enabled: false,
      googleServicesJson: "./google-services.json",
      googleServiceInfoPlist: "./GoogleService-Info.plist",
      ...config.firebase,
    },
    ...config,
  };
}

export interface SafeAreaProps {
  top?: boolean;
  bottom?: boolean;
  backgroundColor?: string;
  bottomBackgroundColor?: string;
  iconStyle?: SafeAreaIconStyle;
  className?: string;
  children?: ReactNode;
}

/**
 * Screen-level SafeArea & status-bar wrapper.
 * On Web, renders its children directly; on Android/iOS, controls system bar insets, colors, and icon style for the active screen.
 */
export function SafeArea(props: SafeAreaProps): ReactNode {
  return props.children ?? null;
}
