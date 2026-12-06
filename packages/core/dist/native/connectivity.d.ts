import { NativeModuleBase } from "./types.js";
export interface BluetoothDevice {
    id: string;
    name?: string;
    rssi?: number;
    connected?: boolean;
    uuids?: string[];
}
export interface NetworkStatus {
    connected: boolean;
    connectionType: "wifi" | "cellular" | "ethernet" | "none" | "unknown";
    effectiveType?: string;
    downlinkMbps?: number;
}
export interface GeoCoordinates {
    latitude: number;
    longitude: number;
    accuracy: number;
    altitude?: number | null;
    altitudeAccuracy?: number | null;
    heading?: number | null;
    speed?: number | null;
    timestamp: number;
}
export interface Vector3Reading {
    x: number;
    y: number;
    z: number;
    timestamp: number;
}
export interface BluetoothModule extends NativeModuleBase {
    isEnabled(): Promise<boolean>;
    scan(options?: {
        timeout?: number;
        services?: string[];
    }): Promise<BluetoothDevice[]>;
    connect(deviceId: string): Promise<void>;
    disconnect(deviceId: string): Promise<void>;
}
export interface BluetoothLEModule extends NativeModuleBase {
    scan(options?: {
        timeout?: number;
        services?: string[];
    }): Promise<BluetoothDevice[]>;
    connect(deviceId: string): Promise<void>;
    disconnect(deviceId: string): Promise<void>;
    readCharacteristic(deviceId: string, serviceUuid: string, characteristicUuid: string): Promise<number[]>;
    writeCharacteristic(deviceId: string, serviceUuid: string, characteristicUuid: string, value: number[]): Promise<void>;
}
export interface WifiModule extends NativeModuleBase {
    isEnabled(): Promise<boolean>;
    getSSID(): Promise<string | null>;
    scan(): Promise<Array<{
        ssid: string;
        bssid?: string;
        rssi?: number;
    }>>;
}
export interface NetworkModule extends NativeModuleBase {
    getStatus(): Promise<NetworkStatus>;
    addListener(callback: (status: NetworkStatus) => void): () => void;
}
export interface HotspotModule extends NativeModuleBase {
    isEnabled(): Promise<boolean>;
}
export interface NfcModule extends NativeModuleBase {
    isEnabled(): Promise<boolean>;
    scan(): Promise<{
        serialNumber: string;
        records: string[];
    }>;
    write(text: string): Promise<void>;
}
export interface UsbModule extends NativeModuleBase {
    getDevices(): Promise<Array<{
        vendorId: number;
        productId: number;
        productName?: string;
    }>>;
    requestDevice(options?: {
        filters?: Array<{
            vendorId?: number;
            productId?: number;
        }>;
    }): Promise<{
        vendorId: number;
        productId: number;
        productName?: string;
    }>;
}
export interface EthernetModule extends NativeModuleBase {
    isConnected(): Promise<boolean>;
}
export interface NearbyModule extends NativeModuleBase {
    startAdvertising(name: string): Promise<void>;
    startDiscovery(): Promise<BluetoothDevice[]>;
    stop(): Promise<void>;
}
export interface WifiDirectModule extends NativeModuleBase {
    discoverPeers(): Promise<Array<{
        deviceName: string;
        deviceAddress: string;
    }>>;
}
export interface GeolocationModule extends NativeModuleBase {
    getCurrentPosition(options?: {
        enableHighAccuracy?: boolean;
        timeout?: number;
        maximumAge?: number;
    }): Promise<GeoCoordinates>;
    watchPosition(callback: (pos: GeoCoordinates) => void, options?: {
        enableHighAccuracy?: boolean;
    }): () => void;
}
export interface GeofencingModule extends NativeModuleBase {
    addRegion(region: {
        id: string;
        latitude: number;
        longitude: number;
        radiusMeters: number;
    }): Promise<void>;
    removeRegion(id: string): Promise<void>;
}
export interface CompassModule extends NativeModuleBase {
    getHeading(): Promise<{
        magneticHeading: number;
        trueHeading?: number;
        timestamp: number;
    }>;
}
export interface MapsModule extends NativeModuleBase {
    open(options: {
        latitude: number;
        longitude: number;
        label?: string;
    }): Promise<void>;
}
export interface SensorModule<T = Vector3Reading> extends NativeModuleBase {
    getCurrent(): Promise<T>;
    subscribe(callback: (reading: T) => void): () => void;
}
export declare const bluetooth: BluetoothModule;
export declare const bluetoothLE: BluetoothLEModule;
export declare const wifi: WifiModule;
export declare const network: NetworkModule;
export declare const hotspot: HotspotModule;
export declare const nfc: NfcModule;
export declare const usb: UsbModule;
export declare const ethernet: EthernetModule;
export declare const nearby: NearbyModule;
export declare const wifiDirect: WifiDirectModule;
export declare const geolocation: GeolocationModule;
export declare const geofencing: GeofencingModule;
export declare const compass: CompassModule;
export declare const maps: MapsModule;
export declare const accelerometer: SensorModule<Vector3Reading>;
export declare const gyroscope: SensorModule<Vector3Reading>;
export declare const magnetometer: SensorModule<Vector3Reading>;
export declare const barometer: SensorModule<{
    pressureHpa: number;
    relativeAltitudeMeters?: number;
    timestamp: number;
}>;
export declare const proximity: SensorModule<{
    isNear: boolean;
    distanceCm?: number;
    timestamp: number;
}>;
export declare const ambientLight: SensorModule<{
    lux: number;
    timestamp: number;
}>;
export declare const motion: SensorModule<Vector3Reading>;
export declare const pedometer: SensorModule<{
    steps: number;
    distanceMeters?: number;
    timestamp: number;
}>;
export declare const orientation: SensorModule<Vector3Reading>;
//# sourceMappingURL=connectivity.d.ts.map