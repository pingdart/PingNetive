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
export declare const stor: PingStorage;
export declare const storage: PingStorage;
//# sourceMappingURL=stor.d.ts.map