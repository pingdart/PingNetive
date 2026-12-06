# `@pingnative/core` Documentation

Universal APIs for **Web (Next.js)**, **Android**, **iOS**, and **Desktop (Windows / macOS / Linux)** from one TypeScript import:

```tsx
import {
  stor,
  storage,
  os,
  native,
  SafeArea,
  defineConfig,
  NativeApiError,
} from "@pingnative/core";
```

---

## Table of Contents

1. [`stor` / `storage` — Persistent Storage](#1-stor--storage--persistent-storage)
2. [`os` — Universal Platform & Device Detection](#2-os--universal-platform--device-detection)
3. [`native` — Device Hardware & OS APIs](#3-native--device-hardware--os-apis)
4. [`SafeArea` — Screen Status-Bar & Inset Wrapper](#4-safearea--screen-status-bar--inset-wrapper)
5. [`defineConfig` — `pingnative.config.ts` Configuration](#5-defineconfig--pingnativeconfigts-configuration)
6. [Web vs Native AOT Compatibility Notes](#6-web-vs-native-aot-compatibility-notes)

---

## 1. `stor` / `storage` — Persistent Storage

`stor` (also aliased as `storage`) stores key-value data persistently across app restarts on **Web** (`window.localStorage` under `pingnative:<key>`), **Android** (`filesDir/pingnative_storage.dat`), **iOS** (`Application Support/PingNative/pingnative_storage.dat`), and **Desktop** (`%LOCALAPPDATA%/PingNative/...`).

### Methods

| Function | Signature | Description |
| --- | --- | --- |
| `stor.get` | `get(key, defaultValue?)` | Reads a string, number, or boolean (`defaultValue` infers the return type). |
| `stor.getString` | `getString(key, defaultValue = "")` | Always returns a `string`. |
| `stor.getNumber` | `getNumber(key, defaultValue = 0)` | Parses numeric value or returns `defaultValue`. |
| `stor.getBool` | `getBool(key, defaultValue = false)` | Parses boolean (`"true"` / `"1"`) or returns `defaultValue`. |
| `stor.getJson` | `getJson<T>(key, defaultValue: T)` | Reads and `JSON.parse`s structured objects/arrays (Web/TS runtime). |
| `stor.set` | `set(key, value)` | Persists a string, number, boolean, or JSON-serializable object. |
| `stor.has` | `has(key)` | Returns `true` if the key exists in storage. |
| `stor.remove` | `remove(key)` | Deletes a single key. |
| `stor.clear` | `clear()` | Clears all PingNative stored keys. |
| `stor.keys` | `keys()` | Returns `string[]` of all stored keys. |

### Example

```tsx
"use client";
import { useState } from "react";
import { stor } from "@pingnative/core";

export default function ThemeSwitcher() {
  const [font, setFont] = useState(stor.get("font", "magettas"));

  const toggleFont = () => {
    const next = stor.get("font", "magettas") === "magettas" ? "sans" : "magettas";
    stor.set("font", next);
    setFont(next);
  };

  return (
    <div className={`font-${font}`}>
      <p>Stored font: {stor.get("font", "magettas")}</p>
      <p>Has key: {stor.has("font") ? "Yes" : "No"}</p>
      <button onClick={toggleFont}>Switch Font</button>
      <button onClick={() => stor.remove("font")}>Reset Key</button>
    </div>
  );
}
```

> **Next.js SSR Tip**: Because initial SSR renders before client `localStorage` is available, add `suppressHydrationWarning` on elements whose initial text/class reads directly from `stor.get(...)`.

---

## 2. `os` — Universal Platform & Device Detection

`os` (`PingOS`) provides OS, device type, platform variant, application environment, CPU architecture, and device metadata flags. On native AOT builds (`android`, `ios`, `windows`, `macos`, `linux`), deterministic `os.<flag>` checks like `if (os.isIOS)` or `{os.isAndroid && ...}` are eliminated at compile time (dead-code elimination).

### Properties

#### 1. Operating Systems
`isAndroid`, `isIOS`, `isIPadOS`, `isWindows`, `isMacOS`, `isLinux`, `isChromeOS`, `isHarmonyOS`, `isFreeBSD`, `isWeb`

#### 2. Device Types
`isMobile`, `isDesktop`, `isTablet`, `isPhone`, `isTV`, `isWearable`, `isWatch`, `isFoldable`, `isAutomotive`, `isEmbedded`, `isXR`, `isConsole`, `isServer`, `isIoT`

#### 3. Platform Variants
`isAndroidTV`, `isAndroidAuto`, `isAndroidAutomotive`, `isWearOS`, `isFireOS`, `isFireTV`, `isAppleTV`, `isWatchOS`, `isVisionOS`, `isCarPlay`, `isWindowsDesktop`, `isWindowsServer`

#### 4. Application Environments
`isNative`, `isBrowser`, `isWebView`, `isPWA`, `isMainApp`, `isAppExtension`, `isIOSMainApp`, `isIOSExtension`, `isAndroidMainApp`, `isSimulator`, `isEmulator`, `isPhysicalDevice`, `isDevelopment`, `isProduction`, `isDebug`, `isRelease`, `isSSR`, `isClient`, `isHeadless`

#### 5. CPU Architectures
`isARM`, `isARM64`, `isARM32`, `isX86`, `isX64`, `isRISCV64`, `isWASM`, `is32Bit`, `is64Bit`

#### 6. Platform Strings & Runtime Metrics
`platform`, `platformVersion`, `osName`, `osVersion`, `architecture`, `deviceType`, `deviceModel`, `deviceManufacturer`, `sdkVersion`, `runtime`, `runtimeVersion`, `appVersion`, `buildNumber`, `width`, `height`, `pixelRatio`

### Example

```tsx
import { os } from "@pingnative/core";

export function PlatformBanner() {
  const { isAndroid, isIOS, isWindows, isWeb, osName, deviceModel } = os;

  return (
    <div className="p-4">
      {isAndroid && <h1>Running on Android</h1>}
      {isIOS && <h1>Running on iOS</h1>}
      {isWindows && <h1>Running on Windows</h1>}
      {isWeb && <h1>Running on Web</h1>}
      <p>
        {osName} ({deviceModel})
      </p>
    </div>
  );
}
```

---

## 3. `native` — Device Hardware & OS APIs

`native` exposes unified hardware, sensor, storage, notification, security, communication, and UI modules.

### Universal Interface on Every Module

Every module under `native.<module>` provides these common methods:

```tsx
const {
  isAvailable,
  checkPermission,
  requestPermission,
  getCapabilities,
} = native.camera;
```

| Method | Return Type | Description |
| --- | --- | --- |
| `isAvailable()` | `Promise<boolean>` | Checks whether the feature is supported on the current OS/hardware. |
| `checkPermission()` / `checkPermissions()` | `Promise<PermissionResult>` | Checks current OS permission state (`"granted" \| "denied" \| "prompt" \| "unavailable"`). |
| `requestPermission()` / `requestPermissions()` | `Promise<PermissionResult>` | Requests OS permission from the user when supported. |
| `getCapabilities()` | `Promise<NativeCapabilities>` | Returns `{ module, platform, support, available, backendApi }`. |

### Error Handling (`NativeApiError`)

When a hardware module is unavailable, denied, or cancelled, calls throw `NativeApiError`:

```tsx
import { native, NativeApiError } from "@pingnative/core";

async function takePhoto() {
  try {
    if (!(await native.camera.isAvailable())) {
      return;
    }
    const photo = await native.camera.capture({ quality: 90, facing: "back" });
    console.log(photo.uri, photo.width, photo.height);
  } catch (err) {
    if (err instanceof NativeApiError) {
      // err.code: "UNAVAILABLE" | "PERMISSION_DENIED" | "CANCELLED" | "UNSUPPORTED" | "TIMEOUT" | "INVALID_ARGUMENT" | "HARDWARE_ERROR"
      console.warn(err.module, err.code, err.message);
    }
  }
}
```

### Complete Module Reference

#### Camera & Media
- `native.camera` — `capture(options?)`, `hasFlash()`
- `native.microphone` — `record(options?)`, `stop()`
- `native.photoLibrary` — `pick(options?)`, `save(uri)`
- `native.videoRecorder` — `start(options?)`, `stop()`
- `native.audioRecorder` — `start(options?)`, `stop()`
- `native.audioPlayer` — `play(source)`, `pause()`, `stop()`, `seek(positionMs)`, `setVolume(volume)`
- `native.videoPlayer` — `play(source)`, `pause()`, `stop()`, `seek(positionMs)`
- `native.mediaSession` — `setMetadata(metadata)`, `setPlaybackState(state)`
- `native.screenRecorder` — `start(options?)`, `stop()`
- `native.screenshot` — `capture()`
- `native.screenCapture` — `prevent(prevent)`

#### Connectivity
- `native.bluetooth` — `isEnabled()`, `scan(options?)`, `connect(deviceId)`, `disconnect(deviceId)`
- `native.bluetoothLE` — `scan(options?)`, `connect(deviceId)`, `disconnect(deviceId)`, `readCharacteristic(...)`, `writeCharacteristic(...)`
- `native.wifi` — `isEnabled()`, `getSSID()`, `scan()`
- `native.network` — `getStatus()`, `addListener(cb)`
- `native.hotspot` — `isEnabled()`
- `native.nfc` — `isEnabled()`, `scan()`, `write(text)`
- `native.usb` — `getDevices()`, `requestDevice(options?)`
- `native.ethernet` — `isConnected()`
- `native.nearby` — `startAdvertising(name)`, `startDiscovery()`, `stop()`
- `native.wifiDirect` — `discoverPeers()`

#### Location & Sensors
- `native.geolocation` — `getCurrentPosition(options?)`, `watchPosition(cb, options?)`
- `native.geofencing` — `addRegion(region)`, `removeRegion(id)`
- `native.compass` — `getHeading()`
- `native.maps` — `open({ latitude, longitude, label? })`
- `native.accelerometer`, `native.gyroscope`, `native.magnetometer`, `native.barometer`, `native.proximity`, `native.ambientLight`, `native.motion`, `native.pedometer`, `native.orientation` — `getCurrent()`, `subscribe(cb)`

#### Storage & Files
- `native.filesystem` — `readFile(path)`, `writeFile(path, data)`, `deleteFile(path)`, `exists(path)`, `listDir(path)`
- `native.localStorage`, `native.secureStorage`, `native.preferences`, `native.keychain`, `native.keystore` — `get(key)`, `set(key, value)`, `remove(key)`, `clear()`, `keys()`
- `native.database` — `execute(sql, params?)`, `query<T>(sql, params?)`
- `native.cache` — `get<T>(key)`, `set(key, value, ttlMs?)`, `remove(key)`, `clear()`
- `native.filePicker` — `pick({ accept?, multiple? })`
- `native.fileDownloader` — `download({ url, fileName? })`
- `native.fileUploader` — `upload({ url, fileUri, fieldName?, headers? })`

#### Device Info & System Integration
- `native.device` / `native.deviceInfo` — `getInfo()`, `getId()`
- `native.battery` — `getInfo()`
- `native.memory` — `getInfo()`
- `native.cpu` — `getInfo()`
- `native.gpu` — `getInfo()`
- `native.display` — `getMetrics()`
- `native.thermalState` — `getState()`
- `native.contacts` — `getAll()`
- `native.phone` — `dial(phoneNumber)`
- `native.sms` — `compose({ to, body? })`
- `native.email` — `compose({ to?, subject?, body? })`
- `native.share` — `share({ title?, text?, url? })`, `canShare()`
- `native.clipboard` — `write(text)`, `read()`
- `native.deepLinks` — `getInitialUrl()`, `openUrl(url)`

#### Notifications & Security
- `native.notifications` / `native.localNotifications` — `schedule({ id?, title, body?, delayMs? })`, `cancel(id)`
- `native.pushNotifications` — `register()`
- `native.badge` — `setCount(count)`, `clear()`
- `native.biometrics` / `native.faceID` / `native.touchID` / `native.fingerprint` — `authenticate({ reason?, fallbackLabel? })`, `getBiometryType()`
- `native.crypto` — `randomUUID()`, `sha256(input)`, `randomBytes(length)`
- `native.permissions` — `check(name)`, `request(name)`

#### Application, Screen, UI & Hardware
- `native.app` — `getInfo()`, `exit()`, `openSettings()`
- `native.appLifecycle` — `addStateListener(cb)`
- `native.appUpdate` — `checkForUpdate()`
- `native.appReview` — `requestReview()`
- `native.backgroundTask` — `register(taskId)`, `finish(taskId)`
- `native.statusBar` — `setStyle("dark" | "light" | "auto")`, `setBackgroundColor(color)`, `hide()`, `show()`
- `native.navigationBar` — `setBackgroundColor(color)`, `setIconStyle("dark" | "light")`
- `native.splashScreen` — `show()`, `hide()`
- `native.keyboard` — `show()`, `hide()`
- `native.haptics` — `impact("light" | "medium" | "heavy")`, `notification("success" | "warning" | "error")`, `selectionChanged()`
- `native.vibration` — `vibrate(durationMs?)`, `pattern(patternMs)`, `cancel()`
- `native.screenOrientation` — `lock("portrait" | "landscape" | "any")`, `unlock()`, `getCurrent()`
- `native.brightness` — `get()`, `set(value)`
- `native.fullscreen` — `enter()`, `exit()`, `isFullscreen()`
- `native.safeArea` — `getInsets()`
- `native.systemTheme` — `getTheme()`, `addListener(cb)`
- `native.window` — `setTitle(title)`
- `native.dialog` — `alert(...)`, `confirm(...)`, `prompt(...)`
- `native.toast` — `show({ text, duration? })`
- `native.flashlight` — `turnOn()`, `turnOff()`, `toggle()`, `isOn()`
- `native.printer` — `print()`
- `native.barcodeScanner` / `native.qrScanner` — `scan()`
- `native.gamepad` — `getGamepads()`
- `native.speechRecognition` — `start({ lang? })`, `stop()`
- `native.textToSpeech` — `speak({ text, lang?, rate?, pitch? })`, `stop()`
- `native.inAppPurchase` / `native.applePay` / `native.googlePay` — `canMakePayments()`, `requestPayment(...)`

Additional platform-bridge namespaces implementing the `NativeModuleBase` contract (`isAvailable`, `checkPermission`, `requestPermission`, `getCapabilities`): `foregroundService`, `backgroundFetch`, `backgroundLocation`, `externalDisplay`, `mouse`, `stylus`, `calendar`, `reminders`, `alarms`, `widgets`, `shortcuts`, `accessibility`, `augmentedReality`, `virtualReality`, `pictureInPicture`, `dragAndDrop`, `fileAssociation`, `systemTray`, `multiWindow`, `appExtensions`, `carPlay`, `androidAuto`, `wearable`, `health`, `cloudStorage`.

### Quick Native Usage Example (Works in Web & PingNative AOT)

```tsx
"use client";
import { native } from "@pingnative/core";

export function HardwareButtons() {
  const triggerToastAndHaptics = async () => {
    await native.haptics.impact("medium");
    await native.toast.show({ text: "Saved on device!" });
  };

  return (
    <div className="p-4 flex gap-3">
      {native.camera.isAvailable() && <p>Camera supported on this target</p>}
      <button onClick={triggerToastAndHaptics}>Test Haptics + Toast</button>
    </div>
  );
}
```

---

## 4. `SafeArea` — Screen Status-Bar & Inset Wrapper

Controls status-bar & navigation-bar background colors, safe-area insets, and icon styles on Android/iOS per screen (renders children directly on Web).

```tsx
import { SafeArea } from "@pingnative/core";

export default function DashboardScreen() {
  return (
    <SafeArea
      top={true}
      bottom={true}
      backgroundColor="#0F172A"
      bottomBackgroundColor="#FFFFFF"
      iconStyle="light"
    >
      <div className="p-4">Screen content</div>
    </SafeArea>
  );
}
```

---

## 5. `defineConfig` — `pingnative.config.ts` Configuration

Configures app name, bundle/package IDs, icons, custom fonts, SafeArea defaults, Firebase, and OS permissions across Android (`AndroidManifest.xml`), iOS (`Info.plist`), Desktop, and Web.

```ts
import { defineConfig } from "@pingnative/core";

export default defineConfig({
  appName: "MyApp",
  packageName: "com.example.myapp",
  bundleId: "com.example.myapp",
  version: "0.1.0",
  versionCode: 1,
  icon: {
    backgroundColor: "#2563EB",
    foregroundColor: "#FFFFFF",
    // src: "./assets/icon.png",
  },
  fonts: {
    dir: "./public/fonts",
  },
  targets: ["web", "desktop", "android", "ios"],
  native: {
    renderer: "platform",
    strictAot: true,
    safeArea: {
      enabled: true,
      top: true,
      bottom: true,
      backgroundColor: "#FFFFFF",
      bottomBackgroundColor: "#FFFFFF",
      iconStyle: "dark",
    },
    // Auto-generates Android <uses-permission> and iOS Info.plist keys:
    permissions: ["camera", "bluetooth", "location", "biometrics", "notifications"],
  },
});
```

Valid `NativePermissionName` values:
`"camera" | "microphone" | "photos" | "bluetooth" | "location" | "backgroundLocation" | "notifications" | "biometrics" | "nfc" | "contacts" | "calendar" | "storage" | "phone" | "sms"`.

---

## 6. Web vs Native AOT Compatibility Notes

- **Web**: Uses standard browser APIs (`localStorage`, `MediaDevices`, `Web Bluetooth`, `Geolocation`, `Clipboard`, `Notification`, `Web Audio`, `Vibration`, `SpeechSynthesis`, `SpeechRecognition`, etc.). Hardware modules without browser support resolve `isAvailable()` as `false` and throw `NativeApiError("UNAVAILABLE")`.
- **AOT Compiler (`pingnative dev android` / `ios` / `desktop`)**: Compiles a strict React/TSX subset (`useState`, `stor`, `os`, `native.<module>.<method>(...)`, destructuring `const { ... } = os` / `const { ... } = native`, local `const fn = async () => { ... }` handlers) into native machine code without a JS VM.
