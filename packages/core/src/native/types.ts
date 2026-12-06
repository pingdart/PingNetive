import { os } from "../os.js";
import { stor } from "../stor.js";

export type NativeSupportLevel = "supported" | "limited" | "unavailable";

export interface NativeCapabilities {
  module: string;
  method?: string;
  platform: string;
  supported: boolean;
  implemented: boolean;
  hardwareAvailable: boolean;
  available: boolean;
  support: NativeSupportLevel;
  permissionStatus: PermissionState;
  backend: string;
  limitations: string[];
}

export type NativeErrorCode =
  | "UNAVAILABLE"
  | "PERMISSION_DENIED"
  | "CANCELLED"
  | "UNSUPPORTED"
  | "TIMEOUT"
  | "INVALID_ARGUMENT"
  | "HARDWARE_ERROR";

export type PermissionState = "granted" | "denied" | "prompt" | "unavailable";

export interface PermissionResult {
  state: PermissionState;
  granted: boolean;
  canAskAgain: boolean;
  message?: string;
}

export class NativeApiError extends Error {
  readonly code: NativeErrorCode;
  readonly module: string;
  readonly platform: string;

  constructor(code: NativeErrorCode, module: string, message: string, platform = "web") {
    super(message);
    this.name = "NativeApiError";
    this.code = code;
    this.module = module;
    this.platform = platform;
  }
}

export interface NativeModuleBase {
  readonly name: string;
  isAvailable(): Promise<boolean>;
  checkPermission(): Promise<PermissionResult>;
  requestPermission(): Promise<PermissionResult>;
  checkPermissions(): Promise<PermissionResult>;
  requestPermissions(): Promise<PermissionResult>;
  getCapabilities(method?: string): Promise<NativeCapabilities>;
}

export interface PingNativeBridgeHandler {
  isAvailable?: (module: string) => Promise<boolean> | boolean;
  invoke?: <T = unknown>(
    module: string,
    method: string,
    args?: Record<string, unknown>,
  ) => Promise<T> | T;
}

declare global {
  // Injected by native runtime shells when hosting hybrid views or tests.
  // eslint-disable-next-line no-var
  var __PINGNATIVE_NATIVE__: PingNativeBridgeHandler | undefined;
}

export function getNativeBridge(): PingNativeBridgeHandler | undefined {
  return typeof globalThis !== "undefined" ? globalThis.__PINGNATIVE_NATIVE__ : undefined;
}

export async function callBridgeOrFallback<T>(
  module: string,
  method: string,
  args: Record<string, unknown> | undefined,
  webFallback: () => Promise<T>,
): Promise<T> {
  const bridge = getNativeBridge();
  if (bridge?.invoke) {
    return await bridge.invoke<T>(module, method, args);
  }
  return await webFallback();
}

export async function bridgeOrWebAvailable(
  module: string,
  webCheck: () => Promise<boolean> | boolean,
): Promise<boolean> {
  const bridge = getNativeBridge();
  if (bridge?.isAvailable) {
    return Boolean(await bridge.isAvailable(module));
  }
  return Boolean(await webCheck());
}

export function hasNavigatorPermission(): boolean {
  return typeof navigator !== "undefined" && Boolean(navigator.permissions?.query);
}

export async function queryBrowserPermission(
  name: PermissionName,
): Promise<PermissionResult> {
  if (typeof navigator === "undefined") {
    return { state: "unavailable", granted: false, canAskAgain: false };
  }
  if (!navigator.permissions?.query) {
    return { state: "prompt", granted: false, canAskAgain: true };
  }
  try {
    const status = await navigator.permissions.query({ name });
    const state = status.state as PermissionState;
    return {
      state,
      granted: state === "granted",
      canAskAgain: state !== "denied",
    };
  } catch {
    return { state: "prompt", granted: false, canAskAgain: true };
  }
}

export function unavailableError(module: string, detail?: string): NativeApiError {
  return new NativeApiError(
    "UNAVAILABLE",
    module,
    detail ??
      `native.${module} is not available in this runtime. Build with PingNative native target (Android/iOS/Desktop) or use a supported browser context.`,
  );
}

export function permissionDeniedError(module: string, detail?: string): NativeApiError {
  return new NativeApiError(
    "PERMISSION_DENIED",
    module,
    detail ?? `Permission denied for native.${module}.`,
  );
}

export function makeNativeModule<M extends NativeModuleBase>(
  name: string,
  impl: Omit<
    M,
    | "name"
    | "checkPermission"
    | "requestPermission"
    | "checkPermissions"
    | "requestPermissions"
    | "getCapabilities"
  > & {
    checkPermissions?: () => Promise<PermissionResult>;
    requestPermissions?: () => Promise<PermissionResult>;
  },
): M {
  const isAvailable = () => bridgeOrWebAvailable(name, impl.isAvailable);
  const checkPermissions =
    impl.checkPermissions ??
    (async () => {
      const available = await isAvailable();
      return available
        ? { state: "granted" as const, granted: true, canAskAgain: true }
        : { state: "unavailable" as const, granted: false, canAskAgain: false };
    });
  const requestPermissions =
    impl.requestPermissions ??
    (async () => {
      const available = await isAvailable();
      return available
        ? { state: "granted" as const, granted: true, canAskAgain: true }
        : { state: "unavailable" as const, granted: false, canAskAgain: false };
    });
  const base = {
    name,
    isAvailable,
    checkPermission: checkPermissions,
    requestPermission: requestPermissions,
    checkPermissions,
    requestPermissions,
    getCapabilities: async (method?: string): Promise<NativeCapabilities> => {
      const bridge = getNativeBridge();
      if (bridge?.invoke) {
        return await bridge.invoke<NativeCapabilities>(
          name,
          "getCapabilities",
          method ? { method } : undefined,
        );
      }
      const hwAvailable = await impl.isAvailable();
      const methodImpl =
        !method ||
        typeof (impl as Record<string, unknown>)[method] === "function";
      const perm = await checkPermissions();
      const available = Boolean(hwAvailable && methodImpl && perm.state !== "unavailable");
      return {
        module: name,
        ...(method ? { method } : {}),
        platform: os.platform,
        supported: available,
        implemented: available,
        hardwareAvailable: hwAvailable,
        available,
        support: available ? "limited" : "unavailable",
        permissionStatus: perm.state,
        backend: available ? "Web Browser API" : "Unavailable",
        limitations: available
          ? ["Subject to browser HTTPS / permission / hardware policies"]
          : [`native.${name}${method ? `.${method}` : ""} is not available in this Web/runtime environment`],
      };
    },
  };
  return Object.assign({}, impl, base) as unknown as M;
}

export function readStoredJson<T>(key: string, fallback: T): T {
  return stor.getJson<T>(key, fallback);
}

export function writeStoredJson(key: string, value: unknown): void {
  stor.set(key, value);
}
