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
  cancel?: (requestId: string, module: string, method: string) => Promise<void> | void;
}

let bridgeReqSeq = 1;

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
  const signal =
    args && typeof args === "object" && "signal" in args
      ? (args.signal as AbortSignal | undefined)
      : undefined;
  const timeoutMs =
    args && typeof args === "object" && typeof args.timeoutMs === "number" && args.timeoutMs > 0
      ? args.timeoutMs
      : args && typeof args === "object" && typeof args.timeout === "number" && args.timeout > 0
        ? args.timeout
        : undefined;

  if (signal?.aborted) {
    throw new NativeApiError("CANCELLED", module, `Operation native.${module}.${method} aborted.`);
  }

  const reqId = `pn_req_${bridgeReqSeq++}`;
  const forwardedArgs =
    args && typeof args === "object" ? { ...args, _requestId: reqId } : { _requestId: reqId };

  const execPromise = (async () => {
    const bridge = getNativeBridge();
    if (bridge?.invoke) {
      return await bridge.invoke<T>(module, method, forwardedArgs);
    }
    return await webFallback();
  })();

  if (!signal && !timeoutMs) {
    return await execPromise;
  }

  return await new Promise<T>((resolve, reject) => {
    let settled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const cancelNative = () => {
      const bridge = getNativeBridge();
      try {
        if (bridge?.cancel) {
          void Promise.resolve(bridge.cancel(reqId, module, method)).catch(() => {});
        } else if (bridge?.invoke && method !== "cancel") {
          void Promise.resolve(bridge.invoke(module, "cancel", { requestId: reqId })).catch(() => {});
        }
      } catch {
        // Ignore bridge cleanup error after cancellation
      }
    };
    const onAbort = () => {
      if (settled) return;
      settled = true;
      if (timer) clearTimeout(timer);
      cancelNative();
      reject(new NativeApiError("CANCELLED", module, `Operation native.${module}.${method} aborted.`));
    };
    signal?.addEventListener("abort", onAbort, { once: true });
    if (timeoutMs) {
      timer = setTimeout(() => {
        if (settled) return;
        settled = true;
        signal?.removeEventListener("abort", onAbort);
        cancelNative();
        reject(new NativeApiError("TIMEOUT", module, `Operation native.${module}.${method} timed out after ${timeoutMs}ms.`));
      }, timeoutMs);
    }
    execPromise.then(
      (res) => {
        if (settled) return;
        settled = true;
        if (timer) clearTimeout(timer);
        signal?.removeEventListener("abort", onAbort);
        resolve(res);
      },
      (err) => {
        if (settled) return;
        settled = true;
        if (timer) clearTimeout(timer);
        signal?.removeEventListener("abort", onAbort);
        reject(err);
      },
    );
  });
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
  const checkPermissions = async (): Promise<PermissionResult> => {
    const bridge = getNativeBridge();
    if (bridge?.invoke) {
      const res = await bridge.invoke<PermissionResult | string>(name, "checkPermissions");
      if (typeof res === "string") {
        const st = (res === "granted" || res === "denied" || res === "prompt" ? res : "unavailable") as PermissionState;
        return { state: st, granted: st === "granted", canAskAgain: st !== "denied" && st !== "unavailable" };
      }
      return res;
    }
    if (impl.checkPermissions) {
      return await impl.checkPermissions();
    }
    const available = await isAvailable();
    return available
      ? { state: "granted" as const, granted: true, canAskAgain: true }
      : { state: "unavailable" as const, granted: false, canAskAgain: false };
  };
  const requestPermissions = async (): Promise<PermissionResult> => {
    const bridge = getNativeBridge();
    if (bridge?.invoke) {
      const res = await bridge.invoke<PermissionResult | string>(name, "requestPermissions");
      if (typeof res === "string") {
        const st = (res === "granted" || res === "denied" || res === "prompt" ? res : "unavailable") as PermissionState;
        return { state: st, granted: st === "granted", canAskAgain: st !== "denied" && st !== "unavailable" };
      }
      return res;
    }
    if (impl.requestPermissions) {
      return await impl.requestPermissions();
    }
    const available = await isAvailable();
    return available
      ? { state: "granted" as const, granted: true, canAskAgain: true }
      : { state: "unavailable" as const, granted: false, canAskAgain: false };
  };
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
