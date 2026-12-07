import { NativeModuleBase } from "./types.js";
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
    execute(sql: string, params?: unknown[]): Promise<{
        rowsAffected: number;
    }>;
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
    pick(options?: {
        accept?: string[];
        multiple?: boolean;
        directory?: boolean;
    }): Promise<FilePickerResult[]>;
    pickFile(): Promise<FilePickerResult | null>;
    pickSaveFile(suggestedName?: string): Promise<string | null>;
    pickMultiple(options?: {
        accept?: string[];
    }): Promise<FilePickerResult[]>;
    pickDirectory(): Promise<string | null>;
}
export interface FileDownloaderModule extends NativeModuleBase {
    download(options: {
        url: string;
        fileName?: string;
    }): Promise<{
        uri: string;
        sizeBytes?: number;
    }>;
}
export interface FileUploaderModule extends NativeModuleBase {
    upload(options: {
        url: string;
        fileUri: string;
        fieldName?: string;
        headers?: Record<string, string>;
    }): Promise<{
        status: number;
        body: string;
    }>;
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
    getInfo(): Promise<{
        level: number;
        isCharging: boolean;
        chargingTime?: number;
    }>;
}
export interface MemoryModule extends NativeModuleBase {
    getInfo(): Promise<{
        totalBytes?: number;
        usedBytes?: number;
    }>;
}
export interface CpuModule extends NativeModuleBase {
    getInfo(): Promise<{
        cores: number;
        architecture: string;
    }>;
}
export interface GpuModule extends NativeModuleBase {
    getInfo(): Promise<{
        renderer: string;
        vendor: string;
    }>;
}
export interface DisplayModule extends NativeModuleBase {
    getMetrics(): Promise<{
        width: number;
        height: number;
        pixelRatio: number;
        colorDepth: number;
    }>;
}
export interface ThermalStateModule extends NativeModuleBase {
    getState(): Promise<"nominal" | "fair" | "serious" | "critical" | "unknown">;
}
export interface ContactsModule extends NativeModuleBase {
    getAll(): Promise<Array<{
        id: string;
        name: string;
        phones: string[];
        emails: string[];
    }>>;
}
export interface PhoneModule extends NativeModuleBase {
    dial(phoneNumber: string): Promise<void>;
}
export interface SmsModule extends NativeModuleBase {
    compose(options: {
        to: string;
        body?: string;
    }): Promise<void>;
}
export interface EmailModule extends NativeModuleBase {
    compose(options: {
        to?: string[];
        subject?: string;
        body?: string;
    }): Promise<void>;
}
export interface ShareModule extends NativeModuleBase {
    share(options: {
        title?: string;
        text?: string;
        url?: string;
    }): Promise<{
        shared: boolean;
    }>;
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
    schedule(options: {
        id?: string;
        title: string;
        body?: string;
        delayMs?: number;
    }): Promise<string>;
    cancel(id: string): Promise<void>;
}
export interface PushNotificationsModule extends NativeModuleBase {
    register(): Promise<{
        token: string;
    }>;
}
export interface BadgeModule extends NativeModuleBase {
    setCount(count: number): Promise<void>;
    clear(): Promise<void>;
}
export interface BiometricsModule extends NativeModuleBase {
    authenticate(options?: {
        reason?: string;
        fallbackLabel?: string;
    }): Promise<{
        verified: boolean;
        biometryType?: "faceID" | "touchID" | "fingerprint" | "none";
    }>;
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
export declare const filesystem: FilesystemModule;
export declare const localStorage: KeyValueStorageModule;
export declare const secureStorage: KeyValueStorageModule;
export declare const preferences: KeyValueStorageModule;
export declare const database: DatabaseModule;
export declare const cache: CacheModule;
export declare const filePicker: FilePickerModule;
export declare const fileDownloader: FileDownloaderModule;
export declare const fileUploader: FileUploaderModule;
export declare const device: DeviceModule;
export declare const deviceInfo: DeviceModule;
export declare const battery: BatteryModule;
export declare const memory: MemoryModule;
export declare const cpu: CpuModule;
export declare const gpu: GpuModule;
export declare const display: DisplayModule;
export declare const thermalState: ThermalStateModule;
export declare const contacts: ContactsModule;
export declare const phone: PhoneModule;
export declare const sms: SmsModule;
export declare const email: EmailModule;
export declare const share: ShareModule;
export declare const clipboard: ClipboardModule;
export declare const deepLinks: DeepLinksModule;
export declare const notifications: NotificationsModule;
export declare const localNotifications: NotificationsModule;
export declare const pushNotifications: PushNotificationsModule;
export declare const badge: BadgeModule;
export declare const biometrics: BiometricsModule;
export declare const faceID: BiometricsModule;
export declare const touchID: BiometricsModule;
export declare const fingerprint: BiometricsModule;
export declare const keychain: KeyValueStorageModule;
export declare const keystore: KeyValueStorageModule;
export declare const crypto: CryptoModule;
export declare const permissions: PermissionsModule;
//# sourceMappingURL=storage_device.d.ts.map