const KEY_PREFIX = "pingnative:";
const memoryFallback = new Map();
function browserStorage() {
    try {
        if (typeof window !== "undefined" && typeof window.localStorage !== "undefined") {
            return window.localStorage;
        }
    }
    catch {
        // Ignore restricted/private-mode storage errors and fall back to memory.
    }
    return null;
}
function readRaw(key) {
    const ls = browserStorage();
    if (ls) {
        try {
            return ls.getItem(KEY_PREFIX + key);
        }
        catch {
            return memoryFallback.get(key) ?? null;
        }
    }
    return memoryFallback.get(key) ?? null;
}
function writeRaw(key, value) {
    memoryFallback.set(key, value);
    const ls = browserStorage();
    if (ls) {
        try {
            ls.setItem(KEY_PREFIX + key, value);
        }
        catch {
            // Ignore quota errors in restricted webviews.
        }
    }
}
function storGet(key, defaultValue) {
    const raw = readRaw(key);
    if (raw === null) {
        return defaultValue ?? "";
    }
    if (typeof defaultValue === "number") {
        const n = Number(raw);
        return Number.isNaN(n) ? defaultValue : n;
    }
    if (typeof defaultValue === "boolean") {
        return raw === "true" || raw === "1";
    }
    return raw;
}
export const stor = {
    get: storGet,
    getString(key, defaultValue = "") {
        return readRaw(key) ?? defaultValue;
    },
    getNumber(key, defaultValue = 0) {
        const raw = readRaw(key);
        if (raw === null)
            return defaultValue;
        const parsed = Number(raw);
        return Number.isNaN(parsed) ? defaultValue : parsed;
    },
    getBool(key, defaultValue = false) {
        const raw = readRaw(key);
        if (raw === null)
            return defaultValue;
        return raw === "true" || raw === "1";
    },
    getJson(key, defaultValue) {
        const raw = readRaw(key);
        if (raw === null)
            return defaultValue;
        try {
            return JSON.parse(raw);
        }
        catch {
            return defaultValue;
        }
    },
    set(key, value) {
        const serialized = typeof value === "string"
            ? value
            : typeof value === "number" || typeof value === "boolean"
                ? String(value)
                : JSON.stringify(value);
        writeRaw(key, serialized);
    },
    remove(key) {
        memoryFallback.delete(key);
        const ls = browserStorage();
        if (ls) {
            try {
                ls.removeItem(KEY_PREFIX + key);
            }
            catch {
                // Ignore storage errors.
            }
        }
    },
    clear() {
        memoryFallback.clear();
        const ls = browserStorage();
        if (ls) {
            try {
                const toDelete = [];
                for (let i = 0; i < ls.length; i += 1) {
                    const k = ls.key(i);
                    if (k && k.startsWith(KEY_PREFIX)) {
                        toDelete.push(k);
                    }
                }
                for (const k of toDelete) {
                    ls.removeItem(k);
                }
            }
            catch {
                // Ignore storage errors.
            }
        }
    },
    has(key) {
        return readRaw(key) !== null;
    },
    keys() {
        const ls = browserStorage();
        if (ls) {
            try {
                const out = [];
                for (let i = 0; i < ls.length; i += 1) {
                    const k = ls.key(i);
                    if (k && k.startsWith(KEY_PREFIX)) {
                        out.push(k.slice(KEY_PREFIX.length));
                    }
                }
                return out;
            }
            catch {
                // Fallback below.
            }
        }
        return Array.from(memoryFallback.keys());
    },
};
export const storage = stor;
//# sourceMappingURL=stor.js.map