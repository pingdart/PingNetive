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
export function getNativeBridge() {
    return typeof globalThis !== "undefined" ? globalThis.__PINGNATIVE_NATIVE__ : undefined;
}
export async function callBridgeOrFallback(module, method, args, webFallback) {
    const bridge = getNativeBridge();
    if (bridge?.invoke) {
        return await bridge.invoke(module, method, args);
    }
    return await webFallback();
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
    const checkPermissions = impl.checkPermissions ??
        (async () => {
            const available = await isAvailable();
            return available
                ? { state: "granted", granted: true, canAskAgain: true }
                : { state: "unavailable", granted: false, canAskAgain: false };
        });
    const requestPermissions = impl.requestPermissions ??
        (async () => {
            const available = await isAvailable();
            return available
                ? { state: "granted", granted: true, canAskAgain: true }
                : { state: "unavailable", granted: false, canAskAgain: false };
        });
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