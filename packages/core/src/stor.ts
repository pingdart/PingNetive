export type StorPrimitive = string | number | boolean;

export interface PingStorage {
  /** Read a persisted key (falls back to `defaultValue` when absent). */
  get(key: string, defaultValue?: string): string;
  get(key: string, defaultValue: number): number;
  get(key: string, defaultValue: boolean): boolean;
  /** Read a string value from storage. */
  getString(key: string, defaultValue?: string): string;
  /** Read a numeric value from storage. */
  getNumber(key: string, defaultValue?: number): number;
  /** Read a boolean value from storage. */
  getBool(key: string, defaultValue?: boolean): boolean;
  /** Read and JSON-parse an object/array value from storage. */
  getJson<T>(key: string, defaultValue: T): T;
  /** Persist a string, number, boolean, or JSON-serializable value across app restarts. */
  set(key: string, value: unknown): void;
  /** Remove a stored key. */
  remove(key: string): void;
  /** Clear all stored PingNative keys. */
  clear(): void;
  /** Return true if a key exists in storage. */
  has(key: string): boolean;
  /** List all stored keys. */
  keys(): string[];
}

const KEY_PREFIX = "pingnative:";
const memoryFallback = new Map<string, string>();

function browserStorage(): Storage | null {
  try {
    if (typeof window !== "undefined" && typeof window.localStorage !== "undefined") {
      return window.localStorage;
    }
  } catch {
    // Ignore restricted/private-mode storage errors and fall back to memory.
  }
  return null;
}

function readRaw(key: string): string | null {
  const ls = browserStorage();
  if (ls) {
    try {
      return ls.getItem(KEY_PREFIX + key);
    } catch {
      return memoryFallback.get(key) ?? null;
    }
  }
  return memoryFallback.get(key) ?? null;
}

function writeRaw(key: string, value: string): void {
  memoryFallback.set(key, value);
  const ls = browserStorage();
  if (ls) {
    try {
      ls.setItem(KEY_PREFIX + key, value);
    } catch {
      // Ignore quota errors in restricted webviews.
    }
  }
}

function storGet(key: string, defaultValue?: string): string;
function storGet(key: string, defaultValue: number): number;
function storGet(key: string, defaultValue: boolean): boolean;
function storGet(key: string, defaultValue?: StorPrimitive): StorPrimitive {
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

export const stor: PingStorage = {
  get: storGet,

  getString(key: string, defaultValue = ""): string {
    return readRaw(key) ?? defaultValue;
  },

  getNumber(key: string, defaultValue = 0): number {
    const raw = readRaw(key);
    if (raw === null) return defaultValue;
    const parsed = Number(raw);
    return Number.isNaN(parsed) ? defaultValue : parsed;
  },

  getBool(key: string, defaultValue = false): boolean {
    const raw = readRaw(key);
    if (raw === null) return defaultValue;
    return raw === "true" || raw === "1";
  },

  getJson<T>(key: string, defaultValue: T): T {
    const raw = readRaw(key);
    if (raw === null) return defaultValue;
    try {
      return JSON.parse(raw) as T;
    } catch {
      return defaultValue;
    }
  },

  set(key: string, value: unknown): void {
    const serialized =
      typeof value === "string"
        ? value
        : typeof value === "number" || typeof value === "boolean"
          ? String(value)
          : JSON.stringify(value);
    writeRaw(key, serialized);
  },

  remove(key: string): void {
    memoryFallback.delete(key);
    const ls = browserStorage();
    if (ls) {
      try {
        ls.removeItem(KEY_PREFIX + key);
      } catch {
        // Ignore storage errors.
      }
    }
  },

  clear(): void {
    memoryFallback.clear();
    const ls = browserStorage();
    if (ls) {
      try {
        const toDelete: string[] = [];
        for (let i = 0; i < ls.length; i += 1) {
          const k = ls.key(i);
          if (k && k.startsWith(KEY_PREFIX)) {
            toDelete.push(k);
          }
        }
        for (const k of toDelete) {
          ls.removeItem(k);
        }
      } catch {
        // Ignore storage errors.
      }
    }
  },

  has(key: string): boolean {
    return readRaw(key) !== null;
  },

  keys(): string[] {
    const ls = browserStorage();
    if (ls) {
      try {
        const out: string[] = [];
        for (let i = 0; i < ls.length; i += 1) {
          const k = ls.key(i);
          if (k && k.startsWith(KEY_PREFIX)) {
            out.push(k.slice(KEY_PREFIX.length));
          }
        }
        return out;
      } catch {
        // Fallback below.
      }
    }
    return Array.from(memoryFallback.keys());
  },
};

export const storage = stor;
