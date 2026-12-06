import {
  callBridgeOrFallback,
  makeNativeModule,
  NativeApiError,
  NativeModuleBase,
  permissionDeniedError,
  queryBrowserPermission,
  unavailableError,
} from "./types.js";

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
  scan(options?: { timeout?: number; services?: string[] }): Promise<BluetoothDevice[]>;
  connect(deviceId: string): Promise<void>;
  disconnect(deviceId: string): Promise<void>;
}

export interface BluetoothLEModule extends NativeModuleBase {
  scan(options?: { timeout?: number; services?: string[] }): Promise<BluetoothDevice[]>;
  connect(deviceId: string): Promise<void>;
  disconnect(deviceId: string): Promise<void>;
  readCharacteristic(deviceId: string, serviceUuid: string, characteristicUuid: string): Promise<number[]>;
  writeCharacteristic(deviceId: string, serviceUuid: string, characteristicUuid: string, value: number[]): Promise<void>;
}

export interface WifiModule extends NativeModuleBase {
  isEnabled(): Promise<boolean>;
  getSSID(): Promise<string | null>;
  scan(): Promise<Array<{ ssid: string; bssid?: string; rssi?: number }>>;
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
  scan(): Promise<{ serialNumber: string; records: string[] }>;
  write(text: string): Promise<void>;
}

export interface UsbModule extends NativeModuleBase {
  getDevices(): Promise<Array<{ vendorId: number; productId: number; productName?: string }>>;
  requestDevice(options?: { filters?: Array<{ vendorId?: number; productId?: number }> }): Promise<{ vendorId: number; productId: number; productName?: string }>;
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
  discoverPeers(): Promise<Array<{ deviceName: string; deviceAddress: string }>>;
}

export interface GeolocationModule extends NativeModuleBase {
  getCurrentPosition(options?: { enableHighAccuracy?: boolean; timeout?: number; maximumAge?: number }): Promise<GeoCoordinates>;
  watchPosition(callback: (pos: GeoCoordinates) => void, options?: { enableHighAccuracy?: boolean }): () => void;
}

export interface GeofencingModule extends NativeModuleBase {
  addRegion(region: { id: string; latitude: number; longitude: number; radiusMeters: number }): Promise<void>;
  removeRegion(id: string): Promise<void>;
}

export interface CompassModule extends NativeModuleBase {
  getHeading(): Promise<{ magneticHeading: number; trueHeading?: number; timestamp: number }>;
}

export interface MapsModule extends NativeModuleBase {
  open(options: { latitude: number; longitude: number; label?: string }): Promise<void>;
}

export interface SensorModule<T = Vector3Reading> extends NativeModuleBase {
  getCurrent(): Promise<T>;
  subscribe(callback: (reading: T) => void): () => void;
}

async function scanWebBluetooth(options?: { timeout?: number; services?: string[] }): Promise<BluetoothDevice[]> {
  type WebBluetoothNavigator = Navigator & {
    bluetooth?: {
      getAvailability?: () => Promise<boolean>;
      requestDevice?: (opts: Record<string, unknown>) => Promise<{ id: string; name?: string; gatt?: { connected?: boolean } }>;
    };
  };
  const nav = typeof navigator !== "undefined" ? (navigator as WebBluetoothNavigator) : undefined;
  if (!nav?.bluetooth?.requestDevice) {
    throw unavailableError("bluetoothLE", "Web Bluetooth requires Chromium over HTTPS and user gesture, or a native build.");
  }
  try {
    const reqOpts = options?.services?.length
      ? { filters: [{ services: options.services }] }
      : { acceptAllDevices: true, optionalServices: [] };
    const device = await nav.bluetooth.requestDevice(reqOpts);
    return [{ id: device.id, name: device.name, connected: Boolean(device.gatt?.connected) }];
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    if (/cancelled|canceled/i.test(msg)) {
      throw new NativeApiError("CANCELLED", "bluetoothLE", msg);
    }
    throw new NativeApiError("HARDWARE_ERROR", "bluetoothLE", msg);
  }
}

export const bluetooth: BluetoothModule = makeNativeModule("bluetooth", {
  isAvailable: async () =>
    typeof navigator !== "undefined" && Boolean((navigator as { bluetooth?: unknown }).bluetooth),
  isEnabled: () =>
    callBridgeOrFallback("bluetooth", "isEnabled", undefined, async () => {
      const nav = typeof navigator !== "undefined"
        ? (navigator as { bluetooth?: { getAvailability?: () => Promise<boolean> } })
        : undefined;
      if (!nav?.bluetooth?.getAvailability) return false;
      return await nav.bluetooth.getAvailability();
    }),
  scan: (options) =>
    callBridgeOrFallback("bluetooth", "scan", options, () => scanWebBluetooth(options)),
  connect: (deviceId) =>
    callBridgeOrFallback("bluetooth", "connect", { deviceId }, async () => {
      throw unavailableError("bluetooth", "Classic Bluetooth RFCOMM sockets require Android/iOS/Desktop native build.");
    }),
  disconnect: (deviceId) =>
    callBridgeOrFallback("bluetooth", "disconnect", { deviceId }, async () => {}),
});

export const bluetoothLE: BluetoothLEModule = makeNativeModule("bluetoothLE", {
  isAvailable: async () => bluetooth.isAvailable(),
  scan: (options) =>
    callBridgeOrFallback("bluetoothLE", "scan", options, () => scanWebBluetooth(options)),
  connect: (deviceId) =>
    callBridgeOrFallback("bluetoothLE", "connect", { deviceId }, async () => {
      throw unavailableError("bluetoothLE");
    }),
  disconnect: (deviceId) =>
    callBridgeOrFallback("bluetoothLE", "disconnect", { deviceId }, async () => {}),
  readCharacteristic: (deviceId, serviceUuid, characteristicUuid) =>
    callBridgeOrFallback("bluetoothLE", "readCharacteristic", { deviceId, serviceUuid, characteristicUuid }, async () => {
      throw unavailableError("bluetoothLE");
    }),
  writeCharacteristic: (deviceId, serviceUuid, characteristicUuid, value) =>
    callBridgeOrFallback("bluetoothLE", "writeCharacteristic", { deviceId, serviceUuid, characteristicUuid, value }, async () => {
      throw unavailableError("bluetoothLE");
    }),
});

export const wifi: WifiModule = makeNativeModule("wifi", {
  isAvailable: async () => false,
  isEnabled: () => callBridgeOrFallback("wifi", "isEnabled", undefined, async () => true),
  getSSID: () => callBridgeOrFallback("wifi", "getSSID", undefined, async () => null),
  scan: () => callBridgeOrFallback("wifi", "scan", undefined, async () => []),
});

export const network: NetworkModule = makeNativeModule("network", {
  isAvailable: async () => typeof navigator !== "undefined",
  getStatus: () =>
    callBridgeOrFallback("network", "getStatus", undefined, async () => {
      if (typeof navigator === "undefined") {
        return { connected: false, connectionType: "unknown" as const };
      }
      const conn = (navigator as Navigator & {
        connection?: { type?: string; effectiveType?: string; downlink?: number };
      }).connection;
      const connected = navigator.onLine !== false;
      const rawType = conn?.type;
      const connectionType: NetworkStatus["connectionType"] = !connected
        ? "none"
        : rawType === "wifi" || rawType === "cellular" || rawType === "ethernet"
          ? rawType
          : "unknown";
      return {
        connected,
        connectionType,
        effectiveType: conn?.effectiveType,
        downlinkMbps: conn?.downlink,
      };
    }),
  addListener: (callback) => {
    if (typeof window === "undefined") return () => {};
    const emit = () => {
      void network.getStatus().then(callback);
    };
    window.addEventListener("online", emit);
    window.addEventListener("offline", emit);
    return () => {
      window.removeEventListener("online", emit);
      window.removeEventListener("offline", emit);
    };
  },
});

export const hotspot: HotspotModule = makeNativeModule("hotspot", {
  isAvailable: async () => false,
  isEnabled: () => callBridgeOrFallback("hotspot", "isEnabled", undefined, async () => false),
});

export const nfc: NfcModule = makeNativeModule("nfc", {
  isAvailable: async () => typeof window !== "undefined" && "NDEFReader" in window,
  isEnabled: () => callBridgeOrFallback("nfc", "isEnabled", undefined, async () => false),
  scan: () =>
    callBridgeOrFallback("nfc", "scan", undefined, async () => {
      if (typeof window === "undefined" || !("NDEFReader" in window)) {
        throw unavailableError("nfc");
      }
      const NDEFReaderCtor = (window as unknown as {
        NDEFReader: new () => {
          scan: () => Promise<void>;
          onreading: ((ev: { serialNumber?: string; message?: { records?: Array<{ data?: ArrayBuffer }> } }) => void) | null;
        };
      }).NDEFReader;
      const reader = new NDEFReaderCtor();
      await reader.scan();
      return await new Promise<{ serialNumber: string; records: string[] }>((resolve) => {
        reader.onreading = (ev) => {
          resolve({
            serialNumber: ev.serialNumber ?? "",
            records: [],
          });
        };
      });
    }),
  write: (text) =>
    callBridgeOrFallback("nfc", "write", { text }, async () => {
      throw unavailableError("nfc");
    }),
});

export const usb: UsbModule = makeNativeModule("usb", {
  isAvailable: async () =>
    typeof navigator !== "undefined" && Boolean((navigator as { usb?: unknown }).usb),
  getDevices: () =>
    callBridgeOrFallback("usb", "getDevices", undefined, async () => {
      const usbApi = typeof navigator !== "undefined"
        ? (navigator as { usb?: { getDevices?: () => Promise<Array<{ vendorId: number; productId: number; productName?: string }>> } }).usb
        : undefined;
      if (!usbApi?.getDevices) return [];
      const devs = await usbApi.getDevices();
      return devs.map((d) => ({ vendorId: d.vendorId, productId: d.productId, productName: d.productName }));
    }),
  requestDevice: (options) =>
    callBridgeOrFallback("usb", "requestDevice", options, async () => {
      const usbApi = typeof navigator !== "undefined"
        ? (navigator as { usb?: { requestDevice?: (opts: Record<string, unknown>) => Promise<{ vendorId: number; productId: number; productName?: string }> } }).usb
        : undefined;
      if (!usbApi?.requestDevice) throw unavailableError("usb");
      const dev = await usbApi.requestDevice({ filters: options?.filters ?? [] });
      return { vendorId: dev.vendorId, productId: dev.productId, productName: dev.productName };
    }),
});

export const ethernet: EthernetModule = makeNativeModule("ethernet", {
  isAvailable: async () => false,
  isConnected: () =>
    callBridgeOrFallback("ethernet", "isConnected", undefined, async () => {
      const status = await network.getStatus();
      return status.connectionType === "ethernet";
    }),
});

export const nearby: NearbyModule = makeNativeModule("nearby", {
  isAvailable: async () => false,
  startAdvertising: (name) => callBridgeOrFallback("nearby", "startAdvertising", { name }, async () => { throw unavailableError("nearby"); }),
  startDiscovery: () => callBridgeOrFallback("nearby", "startDiscovery", undefined, async () => []),
  stop: () => callBridgeOrFallback("nearby", "stop", undefined, async () => {}),
});

export const wifiDirect: WifiDirectModule = makeNativeModule("wifiDirect", {
  isAvailable: async () => false,
  discoverPeers: () => callBridgeOrFallback("wifiDirect", "discoverPeers", undefined, async () => []),
});

export const geolocation: GeolocationModule = makeNativeModule("geolocation", {
  isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.geolocation),
  checkPermissions: () => queryBrowserPermission("geolocation"),
  requestPermissions: async () => {
    try {
      await geolocation.getCurrentPosition({ timeout: 5000 });
      return { state: "granted", granted: true, canAskAgain: true };
    } catch {
      return await queryBrowserPermission("geolocation");
    }
  },
  getCurrentPosition: (options) =>
    callBridgeOrFallback("geolocation", "getCurrentPosition", options, async () => {
      if (typeof navigator === "undefined" || !navigator.geolocation) {
        throw unavailableError("geolocation");
      }
      return await new Promise<GeoCoordinates>((resolve, reject) => {
        navigator.geolocation.getCurrentPosition(
          (pos) =>
            resolve({
              latitude: pos.coords.latitude,
              longitude: pos.coords.longitude,
              accuracy: pos.coords.accuracy,
              altitude: pos.coords.altitude,
              altitudeAccuracy: pos.coords.altitudeAccuracy,
              heading: pos.coords.heading,
              speed: pos.coords.speed,
              timestamp: pos.timestamp,
            }),
          (err) => {
            if (err.code === err.PERMISSION_DENIED) {
              reject(permissionDeniedError("geolocation", err.message));
            } else {
              reject(new NativeApiError("HARDWARE_ERROR", "geolocation", err.message));
            }
          },
          options,
        );
      });
    }),
  watchPosition: (callback, options) => {
    if (typeof navigator === "undefined" || !navigator.geolocation) return () => {};
    const id = navigator.geolocation.watchPosition(
      (pos) =>
        callback({
          latitude: pos.coords.latitude,
          longitude: pos.coords.longitude,
          accuracy: pos.coords.accuracy,
          altitude: pos.coords.altitude,
          altitudeAccuracy: pos.coords.altitudeAccuracy,
          heading: pos.coords.heading,
          speed: pos.coords.speed,
          timestamp: pos.timestamp,
        }),
      () => {},
      options,
    );
    return () => navigator.geolocation.clearWatch(id);
  },
});

export const geofencing: GeofencingModule = makeNativeModule("geofencing", {
  isAvailable: async () => false,
  addRegion: (region) => callBridgeOrFallback("geofencing", "addRegion", region, async () => { throw unavailableError("geofencing"); }),
  removeRegion: (id) => callBridgeOrFallback("geofencing", "removeRegion", { id }, async () => {}),
});

export const compass: CompassModule = makeNativeModule("compass", {
  isAvailable: async () => typeof window !== "undefined" && "DeviceOrientationEvent" in window,
  getHeading: () =>
    callBridgeOrFallback("compass", "getHeading", undefined, async () => {
      if (typeof window === "undefined" || !("DeviceOrientationEvent" in window)) {
        throw unavailableError("compass");
      }
      return await new Promise<{ magneticHeading: number; trueHeading?: number; timestamp: number }>((resolve, reject) => {
        const timer = setTimeout(() => {
          window.removeEventListener("deviceorientation", onOrient);
          reject(unavailableError("compass", "No compass reading received."));
        }, 1500);
        const onOrient = (ev: DeviceOrientationEvent) => {
          clearTimeout(timer);
          window.removeEventListener("deviceorientation", onOrient);
          resolve({
            magneticHeading: typeof ev.alpha === "number" ? (360 - ev.alpha) % 360 : 0,
            timestamp: Date.now(),
          });
        };
        window.addEventListener("deviceorientation", onOrient, { once: true });
      });
    }),
});

export const maps: MapsModule = makeNativeModule("maps", {
  isAvailable: async () => typeof window !== "undefined",
  open: (options) =>
    callBridgeOrFallback("maps", "open", options, async () => {
      if (typeof window === "undefined") throw unavailableError("maps");
      const q = encodeURIComponent(options.label ? `${options.latitude},${options.longitude}(${options.label})` : `${options.latitude},${options.longitude}`);
      window.open(`https://maps.google.com/?q=${q}`, "_blank", "noopener,noreferrer");
    }),
});

function createMotionSensor(name: string, eventSource: "accel" | "gyro" | "orient"): SensorModule {
  return makeNativeModule(name, {
    isAvailable: async () =>
      typeof window !== "undefined" && ("DeviceMotionEvent" in window || "DeviceOrientationEvent" in window),
    getCurrent: () =>
      callBridgeOrFallback(name, "getCurrent", undefined, async () => {
        if (typeof window === "undefined") throw unavailableError(name);
        return await new Promise<Vector3Reading>((resolve, reject) => {
          const timeout = setTimeout(() => reject(unavailableError(name)), 1000);
          if (eventSource === "orient") {
            const onOrient = (e: DeviceOrientationEvent) => {
              clearTimeout(timeout);
              window.removeEventListener("deviceorientation", onOrient);
              resolve({ x: e.beta ?? 0, y: e.gamma ?? 0, z: e.alpha ?? 0, timestamp: Date.now() });
            };
            window.addEventListener("deviceorientation", onOrient, { once: true });
          } else {
            const onMotion = (e: DeviceMotionEvent) => {
              clearTimeout(timeout);
              window.removeEventListener("devicemotion", onMotion);
              if (eventSource === "gyro") {
                resolve({
                  x: e.rotationRate?.alpha ?? 0,
                  y: e.rotationRate?.beta ?? 0,
                  z: e.rotationRate?.gamma ?? 0,
                  timestamp: Date.now(),
                });
              } else {
                const a = e.accelerationIncludingGravity ?? e.acceleration;
                resolve({ x: a?.x ?? 0, y: a?.y ?? 0, z: a?.z ?? 0, timestamp: Date.now() });
              }
            };
            window.addEventListener("devicemotion", onMotion, { once: true });
          }
        });
      }),
    subscribe: (callback) => {
      if (typeof window === "undefined") return () => {};
      if (eventSource === "orient") {
        const handler = (e: DeviceOrientationEvent) =>
          callback({ x: e.beta ?? 0, y: e.gamma ?? 0, z: e.alpha ?? 0, timestamp: Date.now() });
        window.addEventListener("deviceorientation", handler);
        return () => window.removeEventListener("deviceorientation", handler);
      }
      const handler = (e: DeviceMotionEvent) => {
        if (eventSource === "gyro") {
          callback({
            x: e.rotationRate?.alpha ?? 0,
            y: e.rotationRate?.beta ?? 0,
            z: e.rotationRate?.gamma ?? 0,
            timestamp: Date.now(),
          });
        } else {
          const a = e.accelerationIncludingGravity ?? e.acceleration;
          callback({ x: a?.x ?? 0, y: a?.y ?? 0, z: a?.z ?? 0, timestamp: Date.now() });
        }
      };
      window.addEventListener("devicemotion", handler);
      return () => window.removeEventListener("devicemotion", handler);
    },
  });
}

function createNativeOnlySensor<T>(name: string): SensorModule<T> {
  return makeNativeModule(name, {
    isAvailable: async () => false,
    getCurrent: () => callBridgeOrFallback(name, "getCurrent", undefined, async () => { throw unavailableError(name); }),
    subscribe: () => () => {},
  });
}

export const accelerometer = createMotionSensor("accelerometer", "accel");
export const gyroscope = createMotionSensor("gyroscope", "gyro");
export const magnetometer = createNativeOnlySensor<Vector3Reading>("magnetometer");
export const barometer = createNativeOnlySensor<{ pressureHpa: number; relativeAltitudeMeters?: number; timestamp: number }>("barometer");
export const proximity = createNativeOnlySensor<{ isNear: boolean; distanceCm?: number; timestamp: number }>("proximity");
export const ambientLight = createNativeOnlySensor<{ lux: number; timestamp: number }>("ambientLight");
export const motion = createMotionSensor("motion", "accel");
export const pedometer = createNativeOnlySensor<{ steps: number; distanceMeters?: number; timestamp: number }>("pedometer");
export const orientation = createMotionSensor("orientation", "orient");
