import { os } from "../os.js";
import { stor } from "../stor.js";
import { callBridgeOrFallback, makeNativeModule, queryBrowserPermission, unavailableError, } from "./types.js";
const FS_PREFIX = "__fs__:";
const CACHE_PREFIX = "__cache__:";
export const filesystem = makeNativeModule("filesystem", {
    isAvailable: async () => true,
    readFile: (path) => callBridgeOrFallback("filesystem", "readFile", { path }, async () => {
        if (!stor.has(FS_PREFIX + path))
            throw unavailableError("filesystem", `File not found: ${path}`);
        return stor.getString(FS_PREFIX + path, "");
    }),
    writeFile: (path, data) => callBridgeOrFallback("filesystem", "writeFile", { path, data }, async () => {
        stor.set(FS_PREFIX + path, data);
    }),
    deleteFile: (path) => callBridgeOrFallback("filesystem", "deleteFile", { path }, async () => {
        stor.remove(FS_PREFIX + path);
    }),
    exists: (path) => callBridgeOrFallback("filesystem", "exists", { path }, async () => stor.has(FS_PREFIX + path)),
    listDir: (path) => callBridgeOrFallback("filesystem", "listDir", { path }, async () => stor
        .keys()
        .filter((k) => k.startsWith(FS_PREFIX + path))
        .map((k) => k.slice(FS_PREFIX.length))),
});
export const localStorage = makeNativeModule("localStorage", {
    isAvailable: async () => true,
    get: (key) => callBridgeOrFallback("localStorage", "get", { key }, async () => (stor.has(key) ? stor.getString(key) : null)),
    set: (key, value) => callBridgeOrFallback("localStorage", "set", { key, value }, async () => { stor.set(key, value); }),
    remove: (key) => callBridgeOrFallback("localStorage", "remove", { key }, async () => { stor.remove(key); }),
    clear: () => callBridgeOrFallback("localStorage", "clear", undefined, async () => { stor.clear(); }),
    keys: () => callBridgeOrFallback("localStorage", "keys", undefined, async () => stor.keys()),
});
export const secureStorage = makeNativeModule("secureStorage", {
    isAvailable: async () => false,
    get: (key) => callBridgeOrFallback("secureStorage", "get", { key }, async () => {
        throw unavailableError("secureStorage", "OS Keychain/Keystore hardware encryption is unavailable on Web (do not store secrets in localStorage).");
    }),
    set: (key, value) => callBridgeOrFallback("secureStorage", "set", { key, value }, async () => {
        throw unavailableError("secureStorage", "OS Keychain/Keystore hardware encryption is unavailable on Web.");
    }),
    remove: (key) => callBridgeOrFallback("secureStorage", "remove", { key }, async () => {
        throw unavailableError("secureStorage");
    }),
    clear: () => callBridgeOrFallback("secureStorage", "clear", undefined, async () => {
        throw unavailableError("secureStorage");
    }),
    keys: () => callBridgeOrFallback("secureStorage", "keys", undefined, async () => {
        throw unavailableError("secureStorage");
    }),
});
export const preferences = makeNativeModule("preferences", {
    isAvailable: async () => true,
    get: (key) => localStorage.get(key),
    set: (key, value) => localStorage.set(key, value),
    remove: (key) => localStorage.remove(key),
    clear: () => localStorage.clear(),
    keys: () => localStorage.keys(),
});
export const database = makeNativeModule("database", {
    isAvailable: async () => false,
    execute: (sql, params) => callBridgeOrFallback("database", "execute", { sql, params }, async () => { throw unavailableError("database"); }),
    query: (sql, params) => callBridgeOrFallback("database", "query", { sql, params }, async () => { throw unavailableError("database"); }),
});
export const cache = makeNativeModule("cache", {
    isAvailable: async () => true,
    get: (key) => callBridgeOrFallback("cache", "get", { key }, async () => {
        const entry = stor.getJson(CACHE_PREFIX + key, null);
        if (!entry)
            return null;
        if (entry.expiresAt && Date.now() > entry.expiresAt) {
            stor.remove(CACHE_PREFIX + key);
            return null;
        }
        return entry.value;
    }),
    set: (key, value, ttlMs) => callBridgeOrFallback("cache", "set", { key, value, ttlMs }, async () => {
        stor.set(CACHE_PREFIX + key, { value, expiresAt: ttlMs ? Date.now() + ttlMs : undefined });
    }),
    remove: (key) => callBridgeOrFallback("cache", "remove", { key }, async () => { stor.remove(CACHE_PREFIX + key); }),
    clear: () => callBridgeOrFallback("cache", "clear", undefined, async () => {
        for (const k of stor.keys()) {
            if (k.startsWith(CACHE_PREFIX))
                stor.remove(k);
        }
    }),
});
export const filePicker = makeNativeModule("filePicker", {
    isAvailable: async () => typeof document !== "undefined",
    pick: (options) => callBridgeOrFallback("filePicker", "pick", options, async () => {
        if (typeof document === "undefined")
            throw unavailableError("filePicker");
        return await new Promise((resolve) => {
            const input = document.createElement("input");
            input.type = "file";
            input.multiple = Boolean(options?.multiple);
            if (options?.directory) {
                input.webkitdirectory = true;
            }
            if (options?.accept?.length)
                input.accept = options.accept.join(",");
            input.onchange = () => {
                resolve(Array.from(input.files ?? []).map((f) => ({
                    name: f.name,
                    uri: URL.createObjectURL(f),
                    mimeType: f.type || "application/octet-stream",
                    sizeBytes: f.size,
                })));
            };
            input.click();
        });
    }),
    pickFile: () => callBridgeOrFallback("filePicker", "pickFile", undefined, async () => {
        const list = await filePicker.pick({ multiple: false });
        return list[0] ?? null;
    }),
    pickSaveFile: (suggestedName) => callBridgeOrFallback("filePicker", "pickSaveFile", { suggestedName }, async () => {
        throw unavailableError("filePicker", "Native save file dialog requires Desktop host.");
    }),
    pickMultiple: (options) => callBridgeOrFallback("filePicker", "pickMultiple", options, async () => filePicker.pick({ accept: options?.accept, multiple: true })),
    pickDirectory: () => callBridgeOrFallback("filePicker", "pickDirectory", undefined, async () => {
        throw unavailableError("filePicker", "Directory selection requires Desktop/iOS native host.");
    }),
});
export const fileDownloader = makeNativeModule("fileDownloader", {
    isAvailable: async () => typeof document !== "undefined",
    download: (options) => callBridgeOrFallback("fileDownloader", "download", options, async () => {
        if (typeof document === "undefined")
            throw unavailableError("fileDownloader");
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
export const fileUploader = makeNativeModule("fileUploader", {
    isAvailable: async () => typeof fetch !== "undefined",
    upload: (options) => callBridgeOrFallback("fileUploader", "upload", options, async () => {
        if (typeof fetch === "undefined")
            throw unavailableError("fileUploader");
        const fileRes = await fetch(options.fileUri);
        const blob = await fileRes.blob();
        const form = new FormData();
        form.append(options.fieldName ?? "file", blob);
        const uploadRes = await fetch(options.url, { method: "POST", headers: options.headers, body: form });
        return { status: uploadRes.status, body: await uploadRes.text() };
    }),
});
const getStaticDeviceInfo = async () => ({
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
export const device = makeNativeModule("device", {
    isAvailable: async () => true,
    getInfo: () => callBridgeOrFallback("device", "getInfo", undefined, getStaticDeviceInfo),
    getId: () => callBridgeOrFallback("device", "getId", undefined, async () => {
        const existing = stor.getString("__pingnative_device_id", "");
        if (existing)
            return existing;
        const generated = await crypto.randomUUID();
        stor.set("__pingnative_device_id", generated);
        return generated;
    }),
});
export const deviceInfo = device;
export const battery = makeNativeModule("battery", {
    isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.getBattery),
    getInfo: () => callBridgeOrFallback("battery", "getInfo", undefined, async () => {
        const getBattery = typeof navigator !== "undefined"
            ? navigator.getBattery
            : undefined;
        if (!getBattery)
            throw unavailableError("battery");
        const b = await getBattery.call(navigator);
        return { level: b.level, isCharging: b.charging, chargingTime: b.chargingTime };
    }),
});
export const memory = makeNativeModule("memory", {
    isAvailable: async () => typeof navigator !== "undefined" && "deviceMemory" in navigator,
    getInfo: () => callBridgeOrFallback("memory", "getInfo", undefined, async () => {
        const dm = typeof navigator !== "undefined" ? navigator.deviceMemory : undefined;
        return { totalBytes: dm ? dm * 1024 * 1024 * 1024 : undefined };
    }),
});
export const cpu = makeNativeModule("cpu", {
    isAvailable: async () => typeof navigator !== "undefined",
    getInfo: () => callBridgeOrFallback("cpu", "getInfo", undefined, async () => ({
        cores: typeof navigator !== "undefined" ? navigator.hardwareConcurrency || 1 : 1,
        architecture: os.architecture,
    })),
});
export const gpu = makeNativeModule("gpu", {
    isAvailable: async () => typeof document !== "undefined",
    getInfo: () => callBridgeOrFallback("gpu", "getInfo", undefined, async () => {
        if (typeof document === "undefined")
            return { renderer: "unknown", vendor: "unknown" };
        const canvas = document.createElement("canvas");
        const gl = canvas.getContext("webgl");
        if (!gl)
            return { renderer: "software", vendor: "unknown" };
        const ext = gl.getExtension("WEBGL_debug_renderer_info");
        if (!ext)
            return { renderer: "webgl", vendor: "unknown" };
        return {
            renderer: String(gl.getParameter(ext.UNMASKED_RENDERER_WEBGL) ?? "unknown"),
            vendor: String(gl.getParameter(ext.UNMASKED_VENDOR_WEBGL) ?? "unknown"),
        };
    }),
});
export const display = makeNativeModule("display", {
    isAvailable: async () => typeof window !== "undefined",
    getMetrics: () => callBridgeOrFallback("display", "getMetrics", undefined, async () => ({
        width: os.width,
        height: os.height,
        pixelRatio: os.pixelRatio,
        colorDepth: typeof screen !== "undefined" ? screen.colorDepth : 24,
    })),
});
export const thermalState = makeNativeModule("thermalState", {
    isAvailable: async () => false,
    getState: () => callBridgeOrFallback("thermalState", "getState", undefined, async () => "unknown"),
});
export const contacts = makeNativeModule("contacts", {
    isAvailable: async () => typeof navigator !== "undefined" && "contacts" in navigator,
    getAll: () => callBridgeOrFallback("contacts", "getAll", undefined, async () => { throw unavailableError("contacts"); }),
});
export const phone = makeNativeModule("phone", {
    isAvailable: async () => typeof window !== "undefined",
    dial: (phoneNumber) => callBridgeOrFallback("phone", "dial", { phoneNumber }, async () => {
        if (typeof window === "undefined")
            throw unavailableError("phone");
        window.location.href = `tel:${encodeURIComponent(phoneNumber)}`;
    }),
});
export const sms = makeNativeModule("sms", {
    isAvailable: async () => typeof window !== "undefined",
    compose: (options) => callBridgeOrFallback("sms", "compose", options, async () => {
        if (typeof window === "undefined")
            throw unavailableError("sms");
        const body = options.body ? `?body=${encodeURIComponent(options.body)}` : "";
        window.location.href = `sms:${encodeURIComponent(options.to)}${body}`;
    }),
});
export const email = makeNativeModule("email", {
    isAvailable: async () => typeof window !== "undefined",
    compose: (options) => callBridgeOrFallback("email", "compose", options, async () => {
        if (typeof window === "undefined")
            throw unavailableError("email");
        const to = (options.to ?? []).join(",");
        const qs = new URLSearchParams();
        if (options.subject)
            qs.set("subject", options.subject);
        if (options.body)
            qs.set("body", options.body);
        const query = qs.toString();
        window.location.href = `mailto:${to}${query ? `?${query}` : ""}`;
    }),
});
export const share = makeNativeModule("share", {
    isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.share),
    canShare: () => callBridgeOrFallback("share", "canShare", undefined, async () => typeof navigator !== "undefined" && Boolean(navigator.share)),
    share: (options) => callBridgeOrFallback("share", "share", options, async () => {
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
export const clipboard = makeNativeModule("clipboard", {
    isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.clipboard),
    checkPermissions: () => queryBrowserPermission("clipboard-read"),
    write: (text) => callBridgeOrFallback("clipboard", "write", { text }, async () => {
        if (typeof navigator === "undefined" || !navigator.clipboard?.writeText)
            throw unavailableError("clipboard");
        await navigator.clipboard.writeText(text);
    }),
    read: () => callBridgeOrFallback("clipboard", "read", undefined, async () => {
        if (typeof navigator === "undefined" || !navigator.clipboard?.readText)
            throw unavailableError("clipboard");
        return await navigator.clipboard.readText();
    }),
});
export const deepLinks = makeNativeModule("deepLinks", {
    isAvailable: async () => typeof window !== "undefined",
    getInitialUrl: () => callBridgeOrFallback("deepLinks", "getInitialUrl", undefined, async () => typeof window !== "undefined" ? window.location.href : null),
    openUrl: (url) => callBridgeOrFallback("deepLinks", "openUrl", { url }, async () => {
        if (typeof window === "undefined")
            throw unavailableError("deepLinks");
        window.open(url, "_blank", "noopener,noreferrer");
    }),
});
export const notifications = makeNativeModule("notifications", {
    isAvailable: async () => typeof Notification !== "undefined",
    checkPermissions: async () => {
        if (typeof Notification === "undefined")
            return { state: "unavailable", granted: false, canAskAgain: false };
        const state = Notification.permission === "default" ? "prompt" : Notification.permission;
        return { state, granted: state === "granted", canAskAgain: state !== "denied" };
    },
    requestPermissions: async () => {
        if (typeof Notification === "undefined")
            return { state: "unavailable", granted: false, canAskAgain: false };
        const res = await Notification.requestPermission();
        const state = res === "default" ? "prompt" : res;
        return { state, granted: state === "granted", canAskAgain: state !== "denied" };
    },
    schedule: (options) => callBridgeOrFallback("notifications", "schedule", options, async () => {
        if (typeof Notification === "undefined")
            throw unavailableError("notifications");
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
    cancel: (id) => callBridgeOrFallback("notifications", "cancel", { id }, async () => { }),
});
export const localNotifications = notifications;
export const pushNotifications = makeNativeModule("pushNotifications", {
    isAvailable: async () => typeof navigator !== "undefined" && "serviceWorker" in navigator && "PushManager" in window,
    register: () => callBridgeOrFallback("pushNotifications", "register", undefined, async () => {
        throw unavailableError("pushNotifications", "Push notification registration requires FCM/APNs setup or a Service Worker PushSubscription.");
    }),
});
export const badge = makeNativeModule("badge", {
    isAvailable: async () => typeof navigator !== "undefined" && "setAppBadge" in navigator,
    setCount: (count) => callBridgeOrFallback("badge", "setCount", { count }, async () => {
        const nav = typeof navigator !== "undefined"
            ? navigator
            : undefined;
        if (nav?.setAppBadge)
            await nav.setAppBadge(count);
    }),
    clear: () => callBridgeOrFallback("badge", "clear", undefined, async () => {
        const nav = typeof navigator !== "undefined"
            ? navigator
            : undefined;
        if (nav?.clearAppBadge)
            await nav.clearAppBadge();
    }),
});
export const biometrics = makeNativeModule("biometrics", {
    isAvailable: async () => typeof window !== "undefined" && "PublicKeyCredential" in window,
    authenticate: (options) => callBridgeOrFallback("biometrics", "authenticate", options, async () => {
        throw unavailableError("biometrics", "Native biometric prompt requires Android BiometricPrompt, iOS LocalAuthentication, or WebAuthn server challenge.");
    }),
    getBiometryType: () => callBridgeOrFallback("biometrics", "getBiometryType", undefined, async () => "none"),
});
export const faceID = biometrics;
export const touchID = biometrics;
export const fingerprint = biometrics;
export const keychain = secureStorage;
export const keystore = secureStorage;
export const crypto = makeNativeModule("crypto", {
    isAvailable: async () => typeof globalThis.crypto !== "undefined",
    randomUUID: () => callBridgeOrFallback("crypto", "randomUUID", undefined, async () => {
        if (globalThis.crypto?.randomUUID)
            return globalThis.crypto.randomUUID();
        return `${Date.now().toString(16)}-${Math.random().toString(16).slice(2, 10)}`;
    }),
    sha256: (input) => callBridgeOrFallback("crypto", "sha256", { input }, async () => {
        if (!globalThis.crypto?.subtle)
            throw unavailableError("crypto");
        const data = new TextEncoder().encode(input);
        const digest = await globalThis.crypto.subtle.digest("SHA-256", data);
        return Array.from(new Uint8Array(digest))
            .map((b) => b.toString(16).padStart(2, "0"))
            .join("");
    }),
    randomBytes: (length) => callBridgeOrFallback("crypto", "randomBytes", { length }, async () => {
        if (!globalThis.crypto?.getRandomValues)
            throw unavailableError("crypto");
        const buf = new Uint8Array(length);
        globalThis.crypto.getRandomValues(buf);
        return Array.from(buf);
    }),
});
export const permissions = makeNativeModule("permissions", {
    isAvailable: async () => true,
    check: (name) => callBridgeOrFallback("permissions", "check", { name }, async () => queryBrowserPermission(name)),
    request: (name) => callBridgeOrFallback("permissions", "request", { name }, async () => queryBrowserPermission(name)),
});
//# sourceMappingURL=storage_device.js.map