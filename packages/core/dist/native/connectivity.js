import { callBridgeOrFallback, makeNativeModule, NativeApiError, permissionDeniedError, queryBrowserPermission, unavailableError, } from "./types.js";
async function scanWebBluetooth(options) {
    const nav = typeof navigator !== "undefined" ? navigator : undefined;
    if (!nav?.bluetooth?.requestDevice) {
        throw unavailableError("bluetoothLE", "Web Bluetooth requires Chromium over HTTPS and user gesture, or a native build.");
    }
    try {
        const reqOpts = options?.services?.length
            ? { filters: [{ services: options.services }] }
            : { acceptAllDevices: true, optionalServices: [] };
        const device = await nav.bluetooth.requestDevice(reqOpts);
        return [{ id: device.id, name: device.name, connected: Boolean(device.gatt?.connected) }];
    }
    catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        if (/cancelled|canceled/i.test(msg)) {
            throw new NativeApiError("CANCELLED", "bluetoothLE", msg);
        }
        throw new NativeApiError("HARDWARE_ERROR", "bluetoothLE", msg);
    }
}
export const bluetooth = makeNativeModule("bluetooth", {
    isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.bluetooth),
    isEnabled: () => callBridgeOrFallback("bluetooth", "isEnabled", undefined, async () => {
        const nav = typeof navigator !== "undefined"
            ? navigator
            : undefined;
        if (!nav?.bluetooth?.getAvailability)
            return false;
        return await nav.bluetooth.getAvailability();
    }),
    scan: (options) => callBridgeOrFallback("bluetooth", "scan", options, () => scanWebBluetooth(options)),
    connect: (deviceId) => callBridgeOrFallback("bluetooth", "connect", { deviceId }, async () => {
        throw unavailableError("bluetooth", "Classic Bluetooth RFCOMM sockets require Android/iOS/Desktop native build.");
    }),
    disconnect: (deviceId) => callBridgeOrFallback("bluetooth", "disconnect", { deviceId }, async () => { }),
});
export const bluetoothLE = makeNativeModule("bluetoothLE", {
    isAvailable: async () => bluetooth.isAvailable(),
    scan: (options) => callBridgeOrFallback("bluetoothLE", "scan", options, () => scanWebBluetooth(options)),
    connect: (deviceId) => callBridgeOrFallback("bluetoothLE", "connect", { deviceId }, async () => {
        throw unavailableError("bluetoothLE");
    }),
    disconnect: (deviceId) => callBridgeOrFallback("bluetoothLE", "disconnect", { deviceId }, async () => { }),
    readCharacteristic: (deviceId, serviceUuid, characteristicUuid) => callBridgeOrFallback("bluetoothLE", "readCharacteristic", { deviceId, serviceUuid, characteristicUuid }, async () => {
        throw unavailableError("bluetoothLE");
    }),
    writeCharacteristic: (deviceId, serviceUuid, characteristicUuid, value) => callBridgeOrFallback("bluetoothLE", "writeCharacteristic", { deviceId, serviceUuid, characteristicUuid, value }, async () => {
        throw unavailableError("bluetoothLE");
    }),
});
export const wifi = makeNativeModule("wifi", {
    isAvailable: async () => false,
    isEnabled: () => callBridgeOrFallback("wifi", "isEnabled", undefined, async () => true),
    getSSID: () => callBridgeOrFallback("wifi", "getSSID", undefined, async () => null),
    scan: () => callBridgeOrFallback("wifi", "scan", undefined, async () => []),
});
export const network = makeNativeModule("network", {
    isAvailable: async () => typeof navigator !== "undefined",
    getStatus: () => callBridgeOrFallback("network", "getStatus", undefined, async () => {
        if (typeof navigator === "undefined") {
            return { connected: false, connectionType: "unknown" };
        }
        const conn = navigator.connection;
        const connected = navigator.onLine !== false;
        const rawType = conn?.type;
        const connectionType = !connected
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
        if (typeof window === "undefined")
            return () => { };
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
export const hotspot = makeNativeModule("hotspot", {
    isAvailable: async () => false,
    isEnabled: () => callBridgeOrFallback("hotspot", "isEnabled", undefined, async () => false),
});
export const nfc = makeNativeModule("nfc", {
    isAvailable: async () => typeof window !== "undefined" && "NDEFReader" in window,
    isEnabled: () => callBridgeOrFallback("nfc", "isEnabled", undefined, async () => false),
    scan: () => callBridgeOrFallback("nfc", "scan", undefined, async () => {
        if (typeof window === "undefined" || !("NDEFReader" in window)) {
            throw unavailableError("nfc");
        }
        const NDEFReaderCtor = window.NDEFReader;
        const reader = new NDEFReaderCtor();
        await reader.scan();
        return await new Promise((resolve) => {
            reader.onreading = (ev) => {
                resolve({
                    serialNumber: ev.serialNumber ?? "",
                    records: [],
                });
            };
        });
    }),
    write: (text) => callBridgeOrFallback("nfc", "write", { text }, async () => {
        throw unavailableError("nfc");
    }),
});
export const usb = makeNativeModule("usb", {
    isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.usb),
    getDevices: () => callBridgeOrFallback("usb", "getDevices", undefined, async () => {
        const usbApi = typeof navigator !== "undefined"
            ? navigator.usb
            : undefined;
        if (!usbApi?.getDevices)
            return [];
        const devs = await usbApi.getDevices();
        return devs.map((d) => ({ vendorId: d.vendorId, productId: d.productId, productName: d.productName }));
    }),
    requestDevice: (options) => callBridgeOrFallback("usb", "requestDevice", options, async () => {
        const usbApi = typeof navigator !== "undefined"
            ? navigator.usb
            : undefined;
        if (!usbApi?.requestDevice)
            throw unavailableError("usb");
        const dev = await usbApi.requestDevice({ filters: options?.filters ?? [] });
        return { vendorId: dev.vendorId, productId: dev.productId, productName: dev.productName };
    }),
});
export const ethernet = makeNativeModule("ethernet", {
    isAvailable: async () => false,
    isConnected: () => callBridgeOrFallback("ethernet", "isConnected", undefined, async () => {
        const status = await network.getStatus();
        return status.connectionType === "ethernet";
    }),
});
export const nearby = makeNativeModule("nearby", {
    isAvailable: async () => false,
    startAdvertising: (name) => callBridgeOrFallback("nearby", "startAdvertising", { name }, async () => { throw unavailableError("nearby"); }),
    startDiscovery: () => callBridgeOrFallback("nearby", "startDiscovery", undefined, async () => []),
    stop: () => callBridgeOrFallback("nearby", "stop", undefined, async () => { }),
});
export const wifiDirect = makeNativeModule("wifiDirect", {
    isAvailable: async () => false,
    discoverPeers: () => callBridgeOrFallback("wifiDirect", "discoverPeers", undefined, async () => []),
});
export const geolocation = makeNativeModule("geolocation", {
    isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.geolocation),
    checkPermissions: () => queryBrowserPermission("geolocation"),
    requestPermissions: async () => {
        try {
            await geolocation.getCurrentPosition({ timeout: 5000 });
            return { state: "granted", granted: true, canAskAgain: true };
        }
        catch {
            return await queryBrowserPermission("geolocation");
        }
    },
    getCurrentPosition: (options) => callBridgeOrFallback("geolocation", "getCurrentPosition", options, async () => {
        if (typeof navigator === "undefined" || !navigator.geolocation) {
            throw unavailableError("geolocation");
        }
        return await new Promise((resolve, reject) => {
            navigator.geolocation.getCurrentPosition((pos) => resolve({
                latitude: pos.coords.latitude,
                longitude: pos.coords.longitude,
                accuracy: pos.coords.accuracy,
                altitude: pos.coords.altitude,
                altitudeAccuracy: pos.coords.altitudeAccuracy,
                heading: pos.coords.heading,
                speed: pos.coords.speed,
                timestamp: pos.timestamp,
            }), (err) => {
                if (err.code === err.PERMISSION_DENIED) {
                    reject(permissionDeniedError("geolocation", err.message));
                }
                else {
                    reject(new NativeApiError("HARDWARE_ERROR", "geolocation", err.message));
                }
            }, options);
        });
    }),
    watchPosition: (callback, options) => {
        if (typeof navigator === "undefined" || !navigator.geolocation)
            return () => { };
        const id = navigator.geolocation.watchPosition((pos) => callback({
            latitude: pos.coords.latitude,
            longitude: pos.coords.longitude,
            accuracy: pos.coords.accuracy,
            altitude: pos.coords.altitude,
            altitudeAccuracy: pos.coords.altitudeAccuracy,
            heading: pos.coords.heading,
            speed: pos.coords.speed,
            timestamp: pos.timestamp,
        }), () => { }, options);
        return () => navigator.geolocation.clearWatch(id);
    },
});
export const geofencing = makeNativeModule("geofencing", {
    isAvailable: async () => false,
    addRegion: (region) => callBridgeOrFallback("geofencing", "addRegion", region, async () => { throw unavailableError("geofencing"); }),
    removeRegion: (id) => callBridgeOrFallback("geofencing", "removeRegion", { id }, async () => { }),
});
export const compass = makeNativeModule("compass", {
    isAvailable: async () => typeof window !== "undefined" && "DeviceOrientationEvent" in window,
    getHeading: () => callBridgeOrFallback("compass", "getHeading", undefined, async () => {
        if (typeof window === "undefined" || !("DeviceOrientationEvent" in window)) {
            throw unavailableError("compass");
        }
        return await new Promise((resolve, reject) => {
            const timer = setTimeout(() => {
                window.removeEventListener("deviceorientation", onOrient);
                reject(unavailableError("compass", "No compass reading received."));
            }, 1500);
            const onOrient = (ev) => {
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
export const maps = makeNativeModule("maps", {
    isAvailable: async () => typeof window !== "undefined",
    open: (options) => callBridgeOrFallback("maps", "open", options, async () => {
        if (typeof window === "undefined")
            throw unavailableError("maps");
        const q = encodeURIComponent(options.label ? `${options.latitude},${options.longitude}(${options.label})` : `${options.latitude},${options.longitude}`);
        window.open(`https://maps.google.com/?q=${q}`, "_blank", "noopener,noreferrer");
    }),
});
function createMotionSensor(name, eventSource) {
    return makeNativeModule(name, {
        isAvailable: async () => typeof window !== "undefined" && ("DeviceMotionEvent" in window || "DeviceOrientationEvent" in window),
        getCurrent: () => callBridgeOrFallback(name, "getCurrent", undefined, async () => {
            if (typeof window === "undefined")
                throw unavailableError(name);
            return await new Promise((resolve, reject) => {
                const timeout = setTimeout(() => reject(unavailableError(name)), 1000);
                if (eventSource === "orient") {
                    const onOrient = (e) => {
                        clearTimeout(timeout);
                        window.removeEventListener("deviceorientation", onOrient);
                        resolve({ x: e.beta ?? 0, y: e.gamma ?? 0, z: e.alpha ?? 0, timestamp: Date.now() });
                    };
                    window.addEventListener("deviceorientation", onOrient, { once: true });
                }
                else {
                    const onMotion = (e) => {
                        clearTimeout(timeout);
                        window.removeEventListener("devicemotion", onMotion);
                        if (eventSource === "gyro") {
                            resolve({
                                x: e.rotationRate?.alpha ?? 0,
                                y: e.rotationRate?.beta ?? 0,
                                z: e.rotationRate?.gamma ?? 0,
                                timestamp: Date.now(),
                            });
                        }
                        else {
                            const a = e.accelerationIncludingGravity ?? e.acceleration;
                            resolve({ x: a?.x ?? 0, y: a?.y ?? 0, z: a?.z ?? 0, timestamp: Date.now() });
                        }
                    };
                    window.addEventListener("devicemotion", onMotion, { once: true });
                }
            });
        }),
        subscribe: (callback) => {
            if (typeof window === "undefined")
                return () => { };
            if (eventSource === "orient") {
                const handler = (e) => callback({ x: e.beta ?? 0, y: e.gamma ?? 0, z: e.alpha ?? 0, timestamp: Date.now() });
                window.addEventListener("deviceorientation", handler);
                return () => window.removeEventListener("deviceorientation", handler);
            }
            const handler = (e) => {
                if (eventSource === "gyro") {
                    callback({
                        x: e.rotationRate?.alpha ?? 0,
                        y: e.rotationRate?.beta ?? 0,
                        z: e.rotationRate?.gamma ?? 0,
                        timestamp: Date.now(),
                    });
                }
                else {
                    const a = e.accelerationIncludingGravity ?? e.acceleration;
                    callback({ x: a?.x ?? 0, y: a?.y ?? 0, z: a?.z ?? 0, timestamp: Date.now() });
                }
            };
            window.addEventListener("devicemotion", handler);
            return () => window.removeEventListener("devicemotion", handler);
        },
    });
}
function createNativeOnlySensor(name) {
    return makeNativeModule(name, {
        isAvailable: async () => false,
        getCurrent: () => callBridgeOrFallback(name, "getCurrent", undefined, async () => { throw unavailableError(name); }),
        subscribe: () => () => { },
    });
}
export const accelerometer = createMotionSensor("accelerometer", "accel");
export const gyroscope = createMotionSensor("gyroscope", "gyro");
export const magnetometer = createNativeOnlySensor("magnetometer");
export const barometer = createNativeOnlySensor("barometer");
export const proximity = createNativeOnlySensor("proximity");
export const ambientLight = createNativeOnlySensor("ambientLight");
export const motion = createMotionSensor("motion", "accel");
export const pedometer = createNativeOnlySensor("pedometer");
export const orientation = createMotionSensor("orientation", "orient");
//# sourceMappingURL=connectivity.js.map