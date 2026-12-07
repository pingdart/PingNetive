import { os } from "../os.js";
import { stor } from "../stor.js";
export class NativeApiError extends Error {
    code;
    module;
    platform;
    constructor(code, module, message, platform = "web") {
        super(message);
        this.name = "NativeApiError";
        this.code = code;
        this.module = module;
        this.platform = platform;
    }
}
let bridgeReqSeq = 1;
export function getNativeBridge() {
    return typeof globalThis !== "undefined" ? globalThis.__PINGNATIVE_NATIVE__ : undefined;
}
export async function callBridgeOrFallback(module, method, args, webFallback) {
    const signal = args && typeof args === "object" && "signal" in args
        ? args.signal
        : undefined;
    const timeoutMs = args && typeof args === "object" && typeof args.timeoutMs === "number" && args.timeoutMs > 0
        ? args.timeoutMs
        : args && typeof args === "object" && typeof args.timeout === "number" && args.timeout > 0
            ? args.timeout
            : undefined;
    if (signal?.aborted) {
        throw new NativeApiError("CANCELLED", module, `Operation native.${module}.${method} aborted.`);
    }
    const reqId = `pn_req_${bridgeReqSeq++}`;
    const forwardedArgs = args && typeof args === "object" ? { ...args, _requestId: reqId } : { _requestId: reqId };
    const execPromise = (async () => {
        const bridge = getNativeBridge();
        if (bridge?.invoke) {
            return await bridge.invoke(module, method, forwardedArgs);
        }
        return await webFallback();
    })();
    if (!signal && !timeoutMs) {
        return await execPromise;
    }
    return await new Promise((resolve, reject) => {
        let settled = false;
        let timer;
        const cancelNative = () => {
            const bridge = getNativeBridge();
            try {
                if (bridge?.cancel) {
                    void Promise.resolve(bridge.cancel(reqId, module, method)).catch(() => { });
                }
                else if (bridge?.invoke && method !== "cancel") {
                    void Promise.resolve(bridge.invoke(module, "cancel", { requestId: reqId })).catch(() => { });
                }
            }
            catch {
                // Ignore bridge cleanup error after cancellation
            }
        };
        const onAbort = () => {
            if (settled)
                return;
            settled = true;
            if (timer)
                clearTimeout(timer);
            cancelNative();
            reject(new NativeApiError("CANCELLED", module, `Operation native.${module}.${method} aborted.`));
        };
        signal?.addEventListener("abort", onAbort, { once: true });
        if (timeoutMs) {
            timer = setTimeout(() => {
                if (settled)
                    return;
                settled = true;
                signal?.removeEventListener("abort", onAbort);
                cancelNative();
                reject(new NativeApiError("TIMEOUT", module, `Operation native.${module}.${method} timed out after ${timeoutMs}ms.`));
            }, timeoutMs);
        }
        execPromise.then((res) => {
            if (settled)
                return;
            settled = true;
            if (timer)
                clearTimeout(timer);
            signal?.removeEventListener("abort", onAbort);
            resolve(res);
        }, (err) => {
            if (settled)
                return;
            settled = true;
            if (timer)
                clearTimeout(timer);
            signal?.removeEventListener("abort", onAbort);
            reject(err);
        });
    });
}
export async function bridgeOrWebAvailable(module, webCheck) {
    const bridge = getNativeBridge();
    if (bridge?.isAvailable) {
        return Boolean(await bridge.isAvailable(module));
    }
    return Boolean(await webCheck());
}
export function hasNavigatorPermission() {
    return typeof navigator !== "undefined" && Boolean(navigator.permissions?.query);
}
export async function queryBrowserPermission(name) {
    if (typeof navigator === "undefined") {
        return { state: "unavailable", granted: false, canAskAgain: false };
    }
    if (!navigator.permissions?.query) {
        return { state: "prompt", granted: false, canAskAgain: true };
    }
    try {
        const status = await navigator.permissions.query({ name });
        const state = status.state;
        return {
            state,
            granted: state === "granted",
            canAskAgain: state !== "denied",
        };
    }
    catch {
        return { state: "prompt", granted: false, canAskAgain: true };
    }
}
export function unavailableError(module, detail) {
    return new NativeApiError("UNAVAILABLE", module, detail ??
        `native.${module} is not available in this runtime. Build with PingNative native target (Android/iOS/Desktop) or use a supported browser context.`);
}
export function permissionDeniedError(module, detail) {
    return new NativeApiError("PERMISSION_DENIED", module, detail ?? `Permission denied for native.${module}.`);
}
export function makeNativeModule(name, impl) {
    const isAvailable = () => bridgeOrWebAvailable(name, impl.isAvailable);
    const checkPermissions = async () => {
        const bridge = getNativeBridge();
        if (bridge?.invoke) {
            const res = await bridge.invoke(name, "checkPermissions");
            if (typeof res === "string") {
                const st = (res === "granted" || res === "denied" || res === "prompt" ? res : "unavailable");
                return { state: st, granted: st === "granted", canAskAgain: st !== "denied" && st !== "unavailable" };
            }
            return res;
        }
        if (impl.checkPermissions) {
            return await impl.checkPermissions();
        }
        const available = await isAvailable();
        return available
            ? { state: "granted", granted: true, canAskAgain: true }
            : { state: "unavailable", granted: false, canAskAgain: false };
    };
    const requestPermissions = async () => {
        const bridge = getNativeBridge();
        if (bridge?.invoke) {
            const res = await bridge.invoke(name, "requestPermissions");
            if (typeof res === "string") {
                const st = (res === "granted" || res === "denied" || res === "prompt" ? res : "unavailable");
                return { state: st, granted: st === "granted", canAskAgain: st !== "denied" && st !== "unavailable" };
            }
            return res;
        }
        if (impl.requestPermissions) {
            return await impl.requestPermissions();
        }
        const available = await isAvailable();
        return available
            ? { state: "granted", granted: true, canAskAgain: true }
            : { state: "unavailable", granted: false, canAskAgain: false };
    };
    const base = {
        name,
        isAvailable,
        checkPermission: checkPermissions,
        requestPermission: requestPermissions,
        checkPermissions,
        requestPermissions,
        getCapabilities: async (method) => {
            const bridge = getNativeBridge();
            if (bridge?.invoke) {
                return await bridge.invoke(name, "getCapabilities", method ? { method } : undefined);
            }
            const hwAvailable = await impl.isAvailable();
            const methodImpl = !method ||
                typeof impl[method] === "function";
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
    return Object.assign({}, impl, base);
}
export function readStoredJson(key, fallback) {
    return stor.getJson(key, fallback);
}
export function writeStoredJson(key, value) {
    stor.set(key, value);
}
//# sourceMappingURL=types.js.map