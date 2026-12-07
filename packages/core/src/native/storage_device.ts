import { os } from "../os.js";
import { stor } from "../stor.js";
import {
  callBridgeOrFallback,
  makeNativeModule,
  NativeModuleBase,
  queryBrowserPermission,
  unavailableError,
} from "./types.js";

export interface FilesystemModule extends NativeModuleBase {
  readFile(path: string): Promise<string>;
  writeFile(path: string, data: string): Promise<void>;
  deleteFile(path: string): Promise<void>;
  exists(path: string): Promise<boolean>;
  listDir(path: string): Promise<string[]>;
}

export interface KeyValueStorageModule extends NativeModuleBase {
  get(key: string): Promise<string | null>;
  set(key: string, value: string): Promise<void>;
  remove(key: string): Promise<void>;
  clear(): Promise<void>;
  keys(): Promise<string[]>;
}

export interface DatabaseModule extends NativeModuleBase {
  execute(sql: string, params?: unknown[]): Promise<{ rowsAffected: number }>;
  query<T = Record<string, unknown>>(sql: string, params?: unknown[]): Promise<T[]>;
}

export interface CacheModule extends NativeModuleBase {
  get<T = unknown>(key: string): Promise<T | null>;
  set(key: string, value: unknown, ttlMs?: number): Promise<void>;
  remove(key: string): Promise<void>;
  clear(): Promise<void>;
}

export interface FilePickerResult {
  name: string;
  uri: string;
  mimeType: string;
  sizeBytes: number;
}

export interface FilePickerModule extends NativeModuleBase {
  pick(options?: { accept?: string[]; multiple?: boolean; directory?: boolean }): Promise<FilePickerResult[]>;
  pickFile(): Promise<FilePickerResult | null>;
  pickSaveFile(suggestedName?: string): Promise<string | null>;
  pickMultiple(options?: { accept?: string[] }): Promise<FilePickerResult[]>;
  pickDirectory(): Promise<string | null>;
}

export interface FileDownloaderModule extends NativeModuleBase {
  download(options: { url: string; fileName?: string }): Promise<{ uri: string; sizeBytes?: number }>;
}

export interface FileUploaderModule extends NativeModuleBase {
  upload(options: { url: string; fileUri: string; fieldName?: string; headers?: Record<string, string> }): Promise<{ status: number; body: string }>;
}

export interface DeviceInfoData {
  platform: string;
  osName: string;
  osVersion: string;
  model: string;
  manufacturer: string;
  isVirtual: boolean;
  architecture: string;
  appVersion: string;
  buildNumber: string;
}

export interface DeviceModule extends NativeModuleBase {
  getInfo(): Promise<DeviceInfoData>;
  getId(): Promise<string>;
}

export interface BatteryModule extends NativeModuleBase {
  getInfo(): Promise<{ level: number; isCharging: boolean; chargingTime?: number }>;
}

export interface MemoryModule extends NativeModuleBase {
  getInfo(): Promise<{ totalBytes?: number; usedBytes?: number }>;
}

export interface CpuModule extends NativeModuleBase {
  getInfo(): Promise<{ cores: number; architecture: string }>;
}

export interface GpuModule extends NativeModuleBase {
  getInfo(): Promise<{ renderer: string; vendor: string }>;
}

export interface DisplayModule extends NativeModuleBase {
  getMetrics(): Promise<{ width: number; height: number; pixelRatio: number; colorDepth: number }>;
}

export interface ThermalStateModule extends NativeModuleBase {
  getState(): Promise<"nominal" | "fair" | "serious" | "critical" | "unknown">;
}

export interface ContactsModule extends NativeModuleBase {
  getAll(): Promise<Array<{ id: string; name: string; phones: string[]; emails: string[] }>>;
}

export interface PhoneModule extends NativeModuleBase {
  dial(phoneNumber: string): Promise<void>;
}

export interface SmsModule extends NativeModuleBase {
  compose(options: { to: string; body?: string }): Promise<void>;
}

export interface EmailModule extends NativeModuleBase {
  compose(options: { to?: string[]; subject?: string; body?: string }): Promise<void>;
}

export interface ShareModule extends NativeModuleBase {
  share(options: { title?: string; text?: string; url?: string }): Promise<{ shared: boolean }>;
  canShare(): Promise<boolean>;
}

export interface ClipboardModule extends NativeModuleBase {
  write(text: string): Promise<void>;
  read(): Promise<string>;
}

export interface DeepLinksModule extends NativeModuleBase {
  getInitialUrl(): Promise<string | null>;
  openUrl(url: string): Promise<void>;
}

export interface NotificationsModule extends NativeModuleBase {
  schedule(options: { id?: string; title: string; body?: string; delayMs?: number }): Promise<string>;
  cancel(id: string): Promise<void>;
}

export interface PushNotificationsModule extends NativeModuleBase {
  register(): Promise<{ token: string }>;
}

export interface BadgeModule extends NativeModuleBase {
  setCount(count: number): Promise<void>;
  clear(): Promise<void>;
}

export interface BiometricsModule extends NativeModuleBase {
  authenticate(options?: { reason?: string; fallbackLabel?: string }): Promise<{ verified: boolean; biometryType?: "faceID" | "touchID" | "fingerprint" | "none" }>;
  getBiometryType(): Promise<"faceID" | "touchID" | "fingerprint" | "none">;
}

export interface CryptoModule extends NativeModuleBase {
  randomUUID(): Promise<string>;
  sha256(input: string): Promise<string>;
  randomBytes(length: number): Promise<number[]>;
}

export interface PermissionsModule extends NativeModuleBase {
  check(name: string): Promise<import("./types").PermissionResult>;
  request(name: string): Promise<import("./types").PermissionResult>;
}

const FS_PREFIX = "__fs__:";
const CACHE_PREFIX = "__cache__:";

export const filesystem: FilesystemModule = makeNativeModule("filesystem", {
  isAvailable: async () => true,
  readFile: (path) =>
    callBridgeOrFallback("filesystem", "readFile", { path }, async () => {
      if (!stor.has(FS_PREFIX + path)) throw unavailableError("filesystem", `File not found: ${path}`);
      return stor.getString(FS_PREFIX + path, "");
    }),
  writeFile: (path, data) =>
    callBridgeOrFallback("filesystem", "writeFile", { path, data }, async () => {
      stor.set(FS_PREFIX + path, data);
    }),
  deleteFile: (path) =>
    callBridgeOrFallback("filesystem", "deleteFile", { path }, async () => {
      stor.remove(FS_PREFIX + path);
    }),
  exists: (path) =>
    callBridgeOrFallback("filesystem", "exists", { path }, async () => stor.has(FS_PREFIX + path)),
  listDir: (path) =>
    callBridgeOrFallback("filesystem", "listDir", { path }, async () =>
      stor
        .keys()
        .filter((k) => k.startsWith(FS_PREFIX + path))
        .map((k) => k.slice(FS_PREFIX.length)),
    ),
});

export const localStorage: KeyValueStorageModule = makeNativeModule("localStorage", {
  isAvailable: async () => true,
  get: (key) => callBridgeOrFallback("localStorage", "get", { key }, async () => (stor.has(key) ? stor.getString(key) : null)),
  set: (key, value) => callBridgeOrFallback("localStorage", "set", { key, value }, async () => { stor.set(key, value); }),
  remove: (key) => callBridgeOrFallback("localStorage", "remove", { key }, async () => { stor.remove(key); }),
  clear: () => callBridgeOrFallback("localStorage", "clear", undefined, async () => { stor.clear(); }),
  keys: () => callBridgeOrFallback("localStorage", "keys", undefined, async () => stor.keys()),
});

export const secureStorage: KeyValueStorageModule = makeNativeModule("secureStorage", {
  isAvailable: async () => false,
  get: (key) =>
    callBridgeOrFallback("secureStorage", "get", { key }, async () => {
      throw unavailableError(
        "secureStorage",
        "OS Keychain/Keystore hardware encryption is unavailable on Web (do not store secrets in localStorage).",
      );
    }),
  set: (key, value) =>
    callBridgeOrFallback("secureStorage", "set", { key, value }, async () => {
      throw unavailableError(
        "secureStorage",
        "OS Keychain/Keystore hardware encryption is unavailable on Web.",
      );
    }),
  remove: (key) =>
    callBridgeOrFallback("secureStorage", "remove", { key }, async () => {
      throw unavailableError("secureStorage");
    }),
  clear: () =>
    callBridgeOrFallback("secureStorage", "clear", undefined, async () => {
      throw unavailableError("secureStorage");
    }),
  keys: () =>
    callBridgeOrFallback("secureStorage", "keys", undefined, async () => {
      throw unavailableError("secureStorage");
    }),
});

export const preferences: KeyValueStorageModule = makeNativeModule("preferences", {
  isAvailable: async () => true,
  get: (key) => localStorage.get(key),
  set: (key, value) => localStorage.set(key, value),
  remove: (key) => localStorage.remove(key),
  clear: () => localStorage.clear(),
  keys: () => localStorage.keys(),
});

export const database: DatabaseModule = makeNativeModule("database", {
  isAvailable: async () => false,
  execute: (sql, params) => callBridgeOrFallback("database", "execute", { sql, params }, async () => { throw unavailableError("database"); }),
  query: <T>(sql: string, params?: unknown[]) => callBridgeOrFallback<T[]>("database", "query", { sql, params }, async () => { throw unavailableError("database"); }),
});

export const cache: CacheModule = makeNativeModule("cache", {
  isAvailable: async () => true,
  get: <T>(key: string) =>
    callBridgeOrFallback<T | null>("cache", "get", { key }, async () => {
      const entry = stor.getJson<{ value: T; expiresAt?: number } | null>(CACHE_PREFIX + key, null);
      if (!entry) return null;
      if (entry.expiresAt && Date.now() > entry.expiresAt) {
        stor.remove(CACHE_PREFIX + key);
        return null;
      }
      return entry.value;
    }),
  set: (key, value, ttlMs) =>
    callBridgeOrFallback("cache", "set", { key, value, ttlMs }, async () => {
      stor.set(CACHE_PREFIX + key, { value, expiresAt: ttlMs ? Date.now() + ttlMs : undefined });
    }),
  remove: (key) => callBridgeOrFallback("cache", "remove", { key }, async () => { stor.remove(CACHE_PREFIX + key); }),
  clear: () => callBridgeOrFallback("cache", "clear", undefined, async () => {
    for (const k of stor.keys()) {
      if (k.startsWith(CACHE_PREFIX)) stor.remove(k);
    }
  }),
});

export const filePicker: FilePickerModule = makeNativeModule("filePicker", {
  isAvailable: async () => typeof document !== "undefined",
  pick: (options) =>
    callBridgeOrFallback("filePicker", "pick", options, async () => {
      if (typeof document === "undefined") throw unavailableError("filePicker");
      return await new Promise<FilePickerResult[]>((resolve) => {
        const input = document.createElement("input");
        input.type = "file";
        input.multiple = Boolean(options?.multiple);
        if (options?.directory) {
          (input as HTMLInputElement & { webkitdirectory?: boolean }).webkitdirectory = true;
        }
        if (options?.accept?.length) input.accept = options.accept.join(",");
        input.onchange = () => {
          resolve(
            Array.from(input.files ?? []).map((f) => ({
              name: f.name,
              uri: URL.createObjectURL(f),
              mimeType: f.type || "application/octet-stream",
              sizeBytes: f.size,
            })),
          );
        };
        input.click();
      });
    }),
  pickFile: () =>
    callBridgeOrFallback("filePicker", "pickFile", undefined, async () => {
      const list = await filePicker.pick({ multiple: false });
      return list[0] ?? null;
    }),
  pickSaveFile: (suggestedName) =>
    callBridgeOrFallback("filePicker", "pickSaveFile", { suggestedName }, async () => {
      throw unavailableError("filePicker", "Native save file dialog requires Desktop host.");
    }),
  pickMultiple: (options) =>
    callBridgeOrFallback("filePicker", "pickMultiple", options, async () =>
      filePicker.pick({ accept: options?.accept, multiple: true }),
    ),
  pickDirectory: () =>
    callBridgeOrFallback("filePicker", "pickDirectory", undefined, async () => {
      throw unavailableError("filePicker", "Directory selection requires Desktop/iOS native host.");
    }),
});

export const fileDownloader: FileDownloaderModule = makeNativeModule("fileDownloader", {
  isAvailable: async () => typeof document !== "undefined",
  download: (options) =>
    callBridgeOrFallback("fileDownloader", "download", options, async () => {
      if (typeof document === "undefined") throw unavailableError("fileDownloader");
      const res = await fetch(options.url);
      const blob = await res.blob();
      const uri = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = uri;
      a.download = options.fileName ?? "download";
      document.body.appendChild(a);
      a.click();
      a.remove();
      return { uri, sizeBytes: blob.size };
    }),
});

export const fileUploader: FileUploaderModule = makeNativeModule("fileUploader", {
  isAvailable: async () => typeof fetch !== "undefined",
  upload: (options) =>
    callBridgeOrFallback("fileUploader", "upload", options, async () => {
      if (typeof fetch === "undefined") throw unavailableError("fileUploader");
      const fileRes = await fetch(options.fileUri);
      const blob = await fileRes.blob();
      const form = new FormData();
      form.append(options.fieldName ?? "file", blob);
      const uploadRes = await fetch(options.url, { method: "POST", headers: options.headers, body: form });
      return { status: uploadRes.status, body: await uploadRes.text() };
    }),
});

const getStaticDeviceInfo = async (): Promise<DeviceInfoData> => ({
  platform: os.platform,
  osName: os.osName,
  osVersion: os.osVersion,
  model: os.deviceModel,
  manufacturer: os.deviceManufacturer,
  isVirtual: os.isEmulator || os.isSimulator,
  architecture: os.architecture,
  appVersion: os.appVersion,
  buildNumber: os.buildNumber,
});

export const device: DeviceModule = makeNativeModule("device", {
  isAvailable: async () => true,
  getInfo: () => callBridgeOrFallback("device", "getInfo", undefined, getStaticDeviceInfo),
  getId: () =>
    callBridgeOrFallback("device", "getId", undefined, async () => {
      const existing = stor.getString("__pingnative_device_id", "");
      if (existing) return existing;
      const generated = await crypto.randomUUID();
      stor.set("__pingnative_device_id", generated);
      return generated;
    }),
});

export const deviceInfo: DeviceModule = device;

export const battery: BatteryModule = makeNativeModule("battery", {
  isAvailable: async () =>
    typeof navigator !== "undefined" && Boolean((navigator as { getBattery?: unknown }).getBattery),
  getInfo: () =>
    callBridgeOrFallback("battery", "getInfo", undefined, async () => {
      const getBattery = typeof navigator !== "undefined"
        ? (navigator as { getBattery?: () => Promise<{ level: number; charging: boolean; chargingTime: number }> }).getBattery
        : undefined;
      if (!getBattery) throw unavailableError("battery");
      const b = await getBattery.call(navigator);
      return { level: b.level, isCharging: b.charging, chargingTime: b.chargingTime };
    }),
});

export const memory: MemoryModule = makeNativeModule("memory", {
  isAvailable: async () =>
    typeof navigator !== "undefined" && "deviceMemory" in navigator,
  getInfo: () =>
    callBridgeOrFallback("memory", "getInfo", undefined, async () => {
      const dm = typeof navigator !== "undefined" ? (navigator as { deviceMemory?: number }).deviceMemory : undefined;
      return { totalBytes: dm ? dm * 1024 * 1024 * 1024 : undefined };
    }),
});

export const cpu: CpuModule = makeNativeModule("cpu", {
  isAvailable: async () => typeof navigator !== "undefined",
  getInfo: () =>
    callBridgeOrFallback("cpu", "getInfo", undefined, async () => ({
      cores: typeof navigator !== "undefined" ? navigator.hardwareConcurrency || 1 : 1,
      architecture: os.architecture,
    })),
});

export const gpu: GpuModule = makeNativeModule("gpu", {
  isAvailable: async () => typeof document !== "undefined",
  getInfo: () =>
    callBridgeOrFallback("gpu", "getInfo", undefined, async () => {
      if (typeof document === "undefined") return { renderer: "unknown", vendor: "unknown" };
      const canvas = document.createElement("canvas");
      const gl = canvas.getContext("webgl");
      if (!gl) return { renderer: "software", vendor: "unknown" };
      const ext = gl.getExtension("WEBGL_debug_renderer_info");
      if (!ext) return { renderer: "webgl", vendor: "unknown" };
      return {
        renderer: String(gl.getParameter(ext.UNMASKED_RENDERER_WEBGL) ?? "unknown"),
        vendor: String(gl.getParameter(ext.UNMASKED_VENDOR_WEBGL) ?? "unknown"),
      };
    }),
});

export const display: DisplayModule = makeNativeModule("display", {
  isAvailable: async () => typeof window !== "undefined",
  getMetrics: () =>
    callBridgeOrFallback("display", "getMetrics", undefined, async () => ({
      width: os.width,
      height: os.height,
      pixelRatio: os.pixelRatio,
      colorDepth: typeof screen !== "undefined" ? screen.colorDepth : 24,
    })),
});

export const thermalState: ThermalStateModule = makeNativeModule("thermalState", {
  isAvailable: async () => false,
  getState: () =>
    callBridgeOrFallback("thermalState", "getState", undefined, async () => "unknown" as const),
});

export const contacts: ContactsModule = makeNativeModule("contacts", {
  isAvailable: async () => typeof navigator !== "undefined" && "contacts" in navigator,
  getAll: () => callBridgeOrFallback("contacts", "getAll", undefined, async () => { throw unavailableError("contacts"); }),
});

export const phone: PhoneModule = makeNativeModule("phone", {
  isAvailable: async () => typeof window !== "undefined",
  dial: (phoneNumber) =>
    callBridgeOrFallback("phone", "dial", { phoneNumber }, async () => {
      if (typeof window === "undefined") throw unavailableError("phone");
      window.location.href = `tel:${encodeURIComponent(phoneNumber)}`;
    }),
});

export const sms: SmsModule = makeNativeModule("sms", {
  isAvailable: async () => typeof window !== "undefined",
  compose: (options) =>
    callBridgeOrFallback("sms", "compose", options, async () => {
      if (typeof window === "undefined") throw unavailableError("sms");
      const body = options.body ? `?body=${encodeURIComponent(options.body)}` : "";
      window.location.href = `sms:${encodeURIComponent(options.to)}${body}`;
    }),
});

export const email: EmailModule = makeNativeModule("email", {
  isAvailable: async () => typeof window !== "undefined",
  compose: (options) =>
    callBridgeOrFallback("email", "compose", options, async () => {
      if (typeof window === "undefined") throw unavailableError("email");
      const to = (options.to ?? []).join(",");
      const qs = new URLSearchParams();
      if (options.subject) qs.set("subject", options.subject);
      if (options.body) qs.set("body", options.body);
      const query = qs.toString();
      window.location.href = `mailto:${to}${query ? `?${query}` : ""}`;
    }),
});

export const share: ShareModule = makeNativeModule("share", {
  isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.share),
  canShare: () => callBridgeOrFallback("share", "canShare", undefined, async () => typeof navigator !== "undefined" && Boolean(navigator.share)),
  share: (options) =>
    callBridgeOrFallback("share", "share", options, async () => {
      if (typeof navigator === "undefined" || !navigator.share) {
        if (typeof navigator !== "undefined" && navigator.clipboard && (options.url || options.text)) {
          await navigator.clipboard.writeText(options.url ?? options.text ?? "");
          return { shared: true };
        }
        throw unavailableError("share");
      }
      await navigator.share(options);
      return { shared: true };
    }),
});

export const clipboard: ClipboardModule = makeNativeModule("clipboard", {
  isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.clipboard),
  checkPermissions: () => queryBrowserPermission("clipboard-read" as PermissionName),
  write: (text) =>
    callBridgeOrFallback("clipboard", "write", { text }, async () => {
      if (typeof navigator === "undefined" || !navigator.clipboard?.writeText) throw unavailableError("clipboard");
      await navigator.clipboard.writeText(text);
    }),
  read: () =>
    callBridgeOrFallback("clipboard", "read", undefined, async () => {
      if (typeof navigator === "undefined" || !navigator.clipboard?.readText) throw unavailableError("clipboard");
      return await navigator.clipboard.readText();
    }),
});

export const deepLinks: DeepLinksModule = makeNativeModule("deepLinks", {
  isAvailable: async () => typeof window !== "undefined",
  getInitialUrl: () =>
    callBridgeOrFallback("deepLinks", "getInitialUrl", undefined, async () =>
      typeof window !== "undefined" ? window.location.href : null,
    ),
  openUrl: (url) =>
    callBridgeOrFallback("deepLinks", "openUrl", { url }, async () => {
      if (typeof window === "undefined") throw unavailableError("deepLinks");
      window.open(url, "_blank", "noopener,noreferrer");
    }),
});

export const notifications: NotificationsModule = makeNativeModule("notifications", {
  isAvailable: async () => typeof Notification !== "undefined",
  checkPermissions: async () => {
    if (typeof Notification === "undefined") return { state: "unavailable", granted: false, canAskAgain: false };
    const state = Notification.permission === "default" ? "prompt" : Notification.permission;
    return { state, granted: state === "granted", canAskAgain: state !== "denied" };
  },
  requestPermissions: async () => {
    if (typeof Notification === "undefined") return { state: "unavailable", granted: false, canAskAgain: false };
    const res = await Notification.requestPermission();
    const state = res === "default" ? "prompt" : res;
    return { state, granted: state === "granted", canAskAgain: state !== "denied" };
  },
  schedule: (options) =>
    callBridgeOrFallback("notifications", "schedule", options, async () => {
      if (typeof Notification === "undefined") throw unavailableError("notifications");
      const id = options.id ?? `notif-${Date.now()}`;
      if (Notification.permission !== "granted") {
        await Notification.requestPermission();
      }
      if (Notification.permission === "granted") {
        setTimeout(() => {
          new Notification(options.title, { body: options.body });
        }, options.delayMs ?? 0);
      }
      return id;
    }),
  cancel: (id) => callBridgeOrFallback("notifications", "cancel", { id }, async () => {}),
});

export const localNotifications = notifications;

export const pushNotifications: PushNotificationsModule = makeNativeModule("pushNotifications", {
  isAvailable: async () => typeof navigator !== "undefined" && "serviceWorker" in navigator && "PushManager" in window,
  register: () => callBridgeOrFallback("pushNotifications", "register", undefined, async () => {
    throw unavailableError("pushNotifications", "Push notification registration requires FCM/APNs setup or a Service Worker PushSubscription.");
  }),
});

export const badge: BadgeModule = makeNativeModule("badge", {
  isAvailable: async () =>
    typeof navigator !== "undefined" && "setAppBadge" in navigator,
  setCount: (count) =>
    callBridgeOrFallback("badge", "setCount", { count }, async () => {
      const nav = typeof navigator !== "undefined"
        ? (navigator as { setAppBadge?: (c: number) => Promise<void> })
        : undefined;
      if (nav?.setAppBadge) await nav.setAppBadge(count);
    }),
  clear: () =>
    callBridgeOrFallback("badge", "clear", undefined, async () => {
      const nav = typeof navigator !== "undefined"
        ? (navigator as { clearAppBadge?: () => Promise<void> })
        : undefined;
      if (nav?.clearAppBadge) await nav.clearAppBadge();
    }),
});

export const biometrics: BiometricsModule = makeNativeModule("biometrics", {
  isAvailable: async () =>
    typeof window !== "undefined" && "PublicKeyCredential" in window,
  authenticate: (options) =>
    callBridgeOrFallback("biometrics", "authenticate", options, async () => {
      throw unavailableError("biometrics", "Native biometric prompt requires Android BiometricPrompt, iOS LocalAuthentication, or WebAuthn server challenge.");
    }),
  getBiometryType: () =>
    callBridgeOrFallback("biometrics", "getBiometryType", undefined, async () => "none" as const),
});

export const faceID = biometrics;
export const touchID = biometrics;
export const fingerprint = biometrics;
export const keychain = secureStorage;
export const keystore = secureStorage;

export const crypto: CryptoModule = makeNativeModule("crypto", {
  isAvailable: async () => typeof globalThis.crypto !== "undefined",
  randomUUID: () =>
    callBridgeOrFallback("crypto", "randomUUID", undefined, async () => {
      if (globalThis.crypto?.randomUUID) return globalThis.crypto.randomUUID();
      return `${Date.now().toString(16)}-${Math.random().toString(16).slice(2, 10)}`;
    }),
  sha256: (input) =>
    callBridgeOrFallback("crypto", "sha256", { input }, async () => {
      if (!globalThis.crypto?.subtle) throw unavailableError("crypto");
      const data = new TextEncoder().encode(input);
      const digest = await globalThis.crypto.subtle.digest("SHA-256", data);
      return Array.from(new Uint8Array(digest))
        .map((b) => b.toString(16).padStart(2, "0"))
        .join("");
    }),
  randomBytes: (length) =>
    callBridgeOrFallback("crypto", "randomBytes", { length }, async () => {
      if (!globalThis.crypto?.getRandomValues) throw unavailableError("crypto");
      const buf = new Uint8Array(length);
      globalThis.crypto.getRandomValues(buf);
      return Array.from(buf);
    }),
});

export const permissions: PermissionsModule = makeNativeModule("permissions", {
  isAvailable: async () => true,
  check: (name) =>
    callBridgeOrFallback("permissions", "check", { name }, async () =>
      queryBrowserPermission(name as PermissionName),
    ),
  request: (name) =>
    callBridgeOrFallback("permissions", "request", { name }, async () =>
      queryBrowserPermission(name as PermissionName),
    ),
});
