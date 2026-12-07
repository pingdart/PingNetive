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
export type NativeErrorCode = "UNAVAILABLE" | "PERMISSION_DENIED" | "CANCELLED" | "UNSUPPORTED" | "TIMEOUT" | "INVALID_ARGUMENT" | "HARDWARE_ERROR";
export type PermissionState = "granted" | "denied" | "prompt" | "unavailable";
export interface PermissionResult {
    state: PermissionState;
    granted: boolean;
    canAskAgain: boolean;
    message?: string;
}
export declare class NativeApiError extends Error {
    readonly code: NativeErrorCode;
    readonly module: string;
    readonly platform: string;
    constructor(code: NativeErrorCode, module: string, message: string, platform?: string);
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
    invoke?: <T = unknown>(module: string, method: string, args?: Record<string, unknown>) => Promise<T> | T;
    cancel?: (requestId: string, module: string, method: string) => Promise<void> | void;
}
declare global {
    var __PINGNATIVE_NATIVE__: PingNativeBridgeHandler | undefined;
}
export declare function getNativeBridge(): PingNativeBridgeHandler | undefined;
export declare function callBridgeOrFallback<T>(module: string, method: string, args: Record<string, unknown> | undefined, webFallback: () => Promise<T>): Promise<T>;
export declare function bridgeOrWebAvailable(module: string, webCheck: () => Promise<boolean> | boolean): Promise<boolean>;
export declare function hasNavigatorPermission(): boolean;
export declare function queryBrowserPermission(name: PermissionName): Promise<PermissionResult>;
export declare function unavailableError(module: string, detail?: string): NativeApiError;
export declare function permissionDeniedError(module: string, detail?: string): NativeApiError;
export declare function makeNativeModule<M extends NativeModuleBase>(name: string, impl: Omit<M, "name" | "checkPermission" | "requestPermission" | "checkPermissions" | "requestPermissions" | "getCapabilities"> & {
    checkPermissions?: () => Promise<PermissionResult>;
    requestPermissions?: () => Promise<PermissionResult>;
}): M;
export declare function readStoredJson<T>(key: string, fallback: T): T;
export declare function writeStoredJson(key: string, value: unknown): void;
//# sourceMappingURL=types.d.ts.map