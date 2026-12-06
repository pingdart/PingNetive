import { os } from "../os.js";
import {
  callBridgeOrFallback,
  makeNativeModule,
  NativeModuleBase,
  unavailableError,
} from "./types.js";

export interface AppModule extends NativeModuleBase {
  getInfo(): Promise<{ name: string; version: string; buildNumber: string }>;
  exit(): Promise<void>;
  openSettings(): Promise<void>;
}

export interface AppLifecycleModule extends NativeModuleBase {
  addStateListener(callback: (state: "active" | "background" | "inactive") => void): () => void;
}

export interface AppUpdateModule extends NativeModuleBase {
  checkForUpdate(): Promise<{ available: boolean; latestVersion?: string }>;
}

export interface AppReviewModule extends NativeModuleBase {
  requestReview(): Promise<void>;
}

export interface BackgroundTaskModule extends NativeModuleBase {
  register(taskId: string): Promise<void>;
  finish(taskId: string): Promise<void>;
}

export interface HapticsModule extends NativeModuleBase {
  impact(style?: "light" | "medium" | "heavy"): Promise<void>;
  notification(type?: "success" | "warning" | "error"): Promise<void>;
  selectionChanged(): Promise<void>;
}

export interface VibrationModule extends NativeModuleBase {
  vibrate(durationMs?: number): Promise<void>;
  pattern(patternMs: number[]): Promise<void>;
  cancel(): Promise<void>;
}

export interface StatusBarModule extends NativeModuleBase {
  setStyle(style: "dark" | "light" | "auto"): Promise<void>;
  setBackgroundColor(color: string): Promise<void>;
  hide(): Promise<void>;
  show(): Promise<void>;
}

export interface NavigationBarModule extends NativeModuleBase {
  setBackgroundColor(color: string): Promise<void>;
  setIconStyle(style: "dark" | "light"): Promise<void>;
}

export interface SplashScreenModule extends NativeModuleBase {
  show(): Promise<void>;
  hide(): Promise<void>;
}

export interface KeyboardModule extends NativeModuleBase {
  show(): Promise<void>;
  hide(): Promise<void>;
}

export interface ScreenOrientationModule extends NativeModuleBase {
  lock(orientation: "portrait" | "landscape" | "any"): Promise<void>;
  unlock(): Promise<void>;
  getCurrent(): Promise<string>;
}

export interface BrightnessModule extends NativeModuleBase {
  get(): Promise<number>;
  set(value: number): Promise<void>;
}

export interface FullscreenModule extends NativeModuleBase {
  enter(): Promise<void>;
  exit(): Promise<void>;
  isFullscreen(): Promise<boolean>;
}

export interface SystemThemeModule extends NativeModuleBase {
  getTheme(): Promise<"light" | "dark">;
  addListener(callback: (theme: "light" | "dark") => void): () => void;
}

export interface DialogModule extends NativeModuleBase {
  alert(options: { title?: string; message: string; buttonText?: string }): Promise<void>;
  confirm(options: { title?: string; message: string; okText?: string; cancelText?: string }): Promise<boolean>;
  prompt(options: { title?: string; message: string; defaultValue?: string }): Promise<string | null>;
}

export interface ToastModule extends NativeModuleBase {
  show(options: { text: string; duration?: "short" | "long" }): Promise<void>;
}

export interface FlashlightModule extends NativeModuleBase {
  turnOn(): Promise<void>;
  turnOff(): Promise<void>;
  toggle(): Promise<boolean>;
  isOn(): Promise<boolean>;
}

export interface PrinterModule extends NativeModuleBase {
  print(): Promise<void>;
}

export interface ScannerModule extends NativeModuleBase {
  scan(): Promise<{ value: string; format: string }>;
}

export interface SpeechRecognitionModule extends NativeModuleBase {
  start(options?: { lang?: string }): Promise<{ transcript: string }>;
  stop(): Promise<void>;
}

export interface TextToSpeechModule extends NativeModuleBase {
  speak(options: { text: string; lang?: string; rate?: number; pitch?: number }): Promise<void>;
  stop(): Promise<void>;
}

export interface PaymentModule extends NativeModuleBase {
  canMakePayments(): Promise<boolean>;
  requestPayment(options: { amount: number; currency: string; label?: string }): Promise<{ token: string }>;
}

function createBridgeOnlyModule(name: string): NativeModuleBase {
  return makeNativeModule<NativeModuleBase>(name, {
    isAvailable: async () => false,
  });
}

let flashlightState = false;

export const app: AppModule = makeNativeModule("app", {
  isAvailable: async () => true,
  getInfo: () =>
    callBridgeOrFallback("app", "getInfo", undefined, async () => ({
      name: "PingNative",
      version: os.appVersion,
      buildNumber: os.buildNumber,
    })),
  exit: () =>
    callBridgeOrFallback("app", "exit", undefined, async () => {
      if (typeof window !== "undefined") window.close();
    }),
  openSettings: () =>
    callBridgeOrFallback("app", "openSettings", undefined, async () => {
      throw unavailableError("app", "Opening OS app settings requires Android/iOS/Desktop native build.");
    }),
});

export const appLifecycle: AppLifecycleModule = makeNativeModule("appLifecycle", {
  isAvailable: async () => typeof document !== "undefined",
  addStateListener: (callback) => {
    if (typeof document === "undefined") return () => {};
    const onVisibility = () => {
      callback(document.visibilityState === "hidden" ? "background" : "active");
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  },
});

export const appUpdate: AppUpdateModule = makeNativeModule("appUpdate", {
  isAvailable: async () => false,
  checkForUpdate: () => callBridgeOrFallback("appUpdate", "checkForUpdate", undefined, async () => ({ available: false })),
});

export const appReview: AppReviewModule = makeNativeModule("appReview", {
  isAvailable: async () => false,
  requestReview: () => callBridgeOrFallback("appReview", "requestReview", undefined, async () => {
    throw unavailableError("appReview");
  }),
});

export const backgroundTask: BackgroundTaskModule = makeNativeModule("backgroundTask", {
  isAvailable: async () => false,
  register: (taskId) => callBridgeOrFallback("backgroundTask", "register", { taskId }, async () => {
    throw unavailableError("backgroundTask");
  }),
  finish: (taskId) => callBridgeOrFallback("backgroundTask", "finish", { taskId }, async () => {}),
});

export const foregroundService = createBridgeOnlyModule("foregroundService");
export const backgroundFetch = createBridgeOnlyModule("backgroundFetch");
export const backgroundLocation = createBridgeOnlyModule("backgroundLocation");

export const statusBar: StatusBarModule = makeNativeModule("statusBar", {
  isAvailable: async () => typeof document !== "undefined",
  setStyle: (style) =>
    callBridgeOrFallback("statusBar", "setStyle", { style }, async () => {
      if (typeof document === "undefined") return;
      const meta = document.querySelector('meta[name="theme-color"]');
      if (meta && style === "dark") meta.setAttribute("content", "#FFFFFF");
      if (meta && style === "light") meta.setAttribute("content", "#0F172A");
    }),
  setBackgroundColor: (color) =>
    callBridgeOrFallback("statusBar", "setBackgroundColor", { color }, async () => {
      if (typeof document === "undefined") return;
      let meta = document.querySelector('meta[name="theme-color"]');
      if (!meta) {
        meta = document.createElement("meta");
        meta.setAttribute("name", "theme-color");
        document.head.appendChild(meta);
      }
      meta.setAttribute("content", color);
    }),
  hide: () => callBridgeOrFallback("statusBar", "hide", undefined, async () => {}),
  show: () => callBridgeOrFallback("statusBar", "show", undefined, async () => {}),
});

export const navigationBar: NavigationBarModule = makeNativeModule("navigationBar", {
  isAvailable: async () => false,
  setBackgroundColor: (color) => callBridgeOrFallback("navigationBar", "setBackgroundColor", { color }, async () => {}),
  setIconStyle: (style) => callBridgeOrFallback("navigationBar", "setIconStyle", { style }, async () => {}),
});

export const splashScreen: SplashScreenModule = makeNativeModule("splashScreen", {
  isAvailable: async () => false,
  show: () => callBridgeOrFallback("splashScreen", "show", undefined, async () => {}),
  hide: () => callBridgeOrFallback("splashScreen", "hide", undefined, async () => {}),
});

export const keyboard: KeyboardModule = makeNativeModule("keyboard", {
  isAvailable: async () => typeof document !== "undefined",
  show: () => callBridgeOrFallback("keyboard", "show", undefined, async () => {}),
  hide: () =>
    callBridgeOrFallback("keyboard", "hide", undefined, async () => {
      if (typeof document !== "undefined" && document.activeElement instanceof HTMLElement) {
        document.activeElement.blur();
      }
    }),
});

export const haptics: HapticsModule = makeNativeModule("haptics", {
  isAvailable: async () => typeof navigator !== "undefined" && typeof navigator.vibrate === "function",
  impact: (style = "medium") =>
    callBridgeOrFallback("haptics", "impact", { style }, async () => {
      if (typeof navigator !== "undefined" && typeof navigator.vibrate === "function") {
        navigator.vibrate(style === "heavy" ? 30 : style === "medium" ? 18 : 10);
      }
    }),
  notification: (type = "success") =>
    callBridgeOrFallback("haptics", "notification", { type }, async () => {
      if (typeof navigator !== "undefined" && typeof navigator.vibrate === "function") {
        navigator.vibrate(type === "error" ? [25, 40, 25] : type === "warning" ? [20, 30] : [15, 20, 15]);
      }
    }),
  selectionChanged: () =>
    callBridgeOrFallback("haptics", "selectionChanged", undefined, async () => {
      if (typeof navigator !== "undefined" && typeof navigator.vibrate === "function") {
        navigator.vibrate(6);
      }
    }),
});

export const vibration: VibrationModule = makeNativeModule("vibration", {
  isAvailable: async () => typeof navigator !== "undefined" && typeof navigator.vibrate === "function",
  vibrate: (durationMs = 200) =>
    callBridgeOrFallback("vibration", "vibrate", { durationMs }, async () => {
      if (typeof navigator !== "undefined" && typeof navigator.vibrate === "function") {
        navigator.vibrate(durationMs);
      }
    }),
  pattern: (patternMs) =>
    callBridgeOrFallback("vibration", "pattern", { patternMs }, async () => {
      if (typeof navigator !== "undefined" && typeof navigator.vibrate === "function") {
        navigator.vibrate(patternMs);
      }
    }),
  cancel: () =>
    callBridgeOrFallback("vibration", "cancel", undefined, async () => {
      if (typeof navigator !== "undefined" && typeof navigator.vibrate === "function") {
        navigator.vibrate(0);
      }
    }),
});

export const screenOrientation: ScreenOrientationModule = makeNativeModule("screenOrientation", {
  isAvailable: async () => typeof screen !== "undefined" && Boolean(screen.orientation),
  lock: (orientation) =>
    callBridgeOrFallback("screenOrientation", "lock", { orientation }, async () => {
      const api = typeof screen !== "undefined" ? (screen.orientation as { lock?: (o: string) => Promise<void> }) : undefined;
      if (!api?.lock) throw unavailableError("screenOrientation");
      await api.lock(orientation === "landscape" ? "landscape" : orientation === "portrait" ? "portrait" : "any");
    }),
  unlock: () =>
    callBridgeOrFallback("screenOrientation", "unlock", undefined, async () => {
      if (typeof screen !== "undefined" && screen.orientation?.unlock) screen.orientation.unlock();
    }),
  getCurrent: () =>
    callBridgeOrFallback("screenOrientation", "getCurrent", undefined, async () =>
      typeof screen !== "undefined" && screen.orientation?.type ? screen.orientation.type : "portrait-primary",
    ),
});

export const brightness: BrightnessModule = makeNativeModule("brightness", {
  isAvailable: async () => false,
  get: () => callBridgeOrFallback("brightness", "get", undefined, async () => 1.0),
  set: (value) => callBridgeOrFallback("brightness", "set", { value }, async () => {
    throw unavailableError("brightness");
  }),
});

export const fullscreen: FullscreenModule = makeNativeModule("fullscreen", {
  isAvailable: async () => typeof document !== "undefined" && Boolean(document.documentElement?.requestFullscreen),
  enter: () =>
    callBridgeOrFallback("fullscreen", "enter", undefined, async () => {
      if (typeof document === "undefined" || !document.documentElement?.requestFullscreen) throw unavailableError("fullscreen");
      await document.documentElement.requestFullscreen();
    }),
  exit: () =>
    callBridgeOrFallback("fullscreen", "exit", undefined, async () => {
      if (typeof document !== "undefined" && document.fullscreenElement) await document.exitFullscreen();
    }),
  isFullscreen: () =>
    callBridgeOrFallback("fullscreen", "isFullscreen", undefined, async () =>
      typeof document !== "undefined" ? Boolean(document.fullscreenElement) : false,
    ),
});

export interface SafeAreaModule extends NativeModuleBase {
  getInsets(): Promise<{ top: number; right: number; bottom: number; left: number }>;
}

export const safeArea: SafeAreaModule = makeNativeModule("safeArea", {
  isAvailable: async () => true,
  getInsets: () =>
    callBridgeOrFallback("safeArea", "getInsets", undefined, async () => ({
      top: 0,
      right: 0,
      bottom: 0,
      left: 0,
    })),
});

export const systemTheme: SystemThemeModule = makeNativeModule("systemTheme", {
  isAvailable: async () => typeof window !== "undefined" && Boolean(window.matchMedia),
  getTheme: () =>
    callBridgeOrFallback("systemTheme", "getTheme", undefined, async () =>
      typeof window !== "undefined" && window.matchMedia?.("(prefers-color-scheme: dark)")?.matches ? "dark" : "light",
    ),
  addListener: (callback) => {
    if (typeof window === "undefined" || !window.matchMedia) return () => {};
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const listener = (ev: MediaQueryListEvent) => callback(ev.matches ? "dark" : "light");
    mq.addEventListener("change", listener);
    return () => mq.removeEventListener("change", listener);
  },
});

export interface WindowModule extends NativeModuleBase {
  setTitle(title: string): Promise<void>;
}

export const windowModule: WindowModule = makeNativeModule("window", {
  isAvailable: async () => typeof window !== "undefined",
  setTitle: (title: string) =>
    callBridgeOrFallback("window", "setTitle", { title }, async () => {
      if (typeof document !== "undefined") document.title = title;
    }),
});

export const dialog: DialogModule = makeNativeModule("dialog", {
  isAvailable: async () => typeof window !== "undefined",
  alert: (options) =>
    callBridgeOrFallback("dialog", "alert", options, async () => {
      if (typeof window !== "undefined") window.alert(options.title ? `${options.title}\n\n${options.message}` : options.message);
    }),
  confirm: (options) =>
    callBridgeOrFallback("dialog", "confirm", options, async () =>
      typeof window !== "undefined" ? window.confirm(options.title ? `${options.title}\n\n${options.message}` : options.message) : false,
    ),
  prompt: (options) =>
    callBridgeOrFallback("dialog", "prompt", options, async () =>
      typeof window !== "undefined"
        ? window.prompt(options.title ? `${options.title}\n\n${options.message}` : options.message, options.defaultValue)
        : null,
    ),
});

export const toast: ToastModule = makeNativeModule("toast", {
  isAvailable: async () => typeof document !== "undefined",
  show: (options) =>
    callBridgeOrFallback("toast", "show", options, async () => {
      if (typeof document === "undefined") return;
      const el = document.createElement("div");
      el.textContent = options.text;
      el.style.cssText =
        "position:fixed;left:50%;bottom:24px;transform:translateX(-50%);background:#0f172a;color:#fff;padding:10px 16px;border-radius:10px;font-size:14px;z-index:99999;box-shadow:0 8px 24px rgba(0,0,0,0.2);";
      document.body.appendChild(el);
      setTimeout(() => el.remove(), options.duration === "long" ? 3500 : 2000);
    }),
});

export const flashlight: FlashlightModule = makeNativeModule("flashlight", {
  isAvailable: async () => false,
  turnOn: () => callBridgeOrFallback("flashlight", "turnOn", undefined, async () => { flashlightState = true; throw unavailableError("flashlight"); }),
  turnOff: () => callBridgeOrFallback("flashlight", "turnOff", undefined, async () => { flashlightState = false; }),
  toggle: () => callBridgeOrFallback("flashlight", "toggle", undefined, async () => { flashlightState = !flashlightState; throw unavailableError("flashlight"); }),
  isOn: () => callBridgeOrFallback("flashlight", "isOn", undefined, async () => flashlightState),
});

export const printer: PrinterModule = makeNativeModule("printer", {
  isAvailable: async () => typeof window !== "undefined" && typeof window.print === "function",
  print: () =>
    callBridgeOrFallback("printer", "print", undefined, async () => {
      if (typeof window === "undefined" || typeof window.print !== "function") throw unavailableError("printer");
      window.print();
    }),
});

export const barcodeScanner: ScannerModule = makeNativeModule("barcodeScanner", {
  isAvailable: async () => false,
  scan: () => callBridgeOrFallback("barcodeScanner", "scan", undefined, async () => { throw unavailableError("barcodeScanner"); }),
});

export const qrScanner: ScannerModule = makeNativeModule("qrScanner", {
  isAvailable: async () => false,
  scan: () => callBridgeOrFallback("qrScanner", "scan", undefined, async () => { throw unavailableError("qrScanner"); }),
});

export const externalDisplay = createBridgeOnlyModule("externalDisplay");

export interface GamepadModule extends NativeModuleBase {
  getGamepads(): Promise<Array<{ id: string; index: number; connected: boolean }>>;
}

export const gamepad: GamepadModule = makeNativeModule("gamepad", {
  isAvailable: async () => typeof navigator !== "undefined" && typeof navigator.getGamepads === "function",
  getGamepads: () =>
    callBridgeOrFallback("gamepad", "getGamepads", undefined, async () => {
      if (typeof navigator === "undefined" || !navigator.getGamepads) return [];
      return Array.from(navigator.getGamepads())
        .filter((g): g is Gamepad => Boolean(g))
        .map((g) => ({ id: g.id, index: g.index, connected: g.connected }));
    }),
});

export const mouse = createBridgeOnlyModule("mouse");
export const stylus = createBridgeOnlyModule("stylus");

export const calendar = createBridgeOnlyModule("calendar");
export const reminders = createBridgeOnlyModule("reminders");
export const alarms = createBridgeOnlyModule("alarms");
export const widgets = createBridgeOnlyModule("widgets");
export const shortcuts = createBridgeOnlyModule("shortcuts");

export const speechRecognition: SpeechRecognitionModule = makeNativeModule("speechRecognition", {
  isAvailable: async () =>
    typeof window !== "undefined" && ("SpeechRecognition" in window || "webkitSpeechRecognition" in window),
  start: (options) =>
    callBridgeOrFallback("speechRecognition", "start", options, async () => {
      type SpeechCtor = new () => {
        lang: string;
        start: () => void;
        onresult: ((ev: { results: ArrayLike<ArrayLike<{ transcript: string }>> }) => void) | null;
        onerror: ((ev: { error: string }) => void) | null;
      };
      const win = typeof window !== "undefined"
        ? (window as unknown as { SpeechRecognition?: SpeechCtor; webkitSpeechRecognition?: SpeechCtor })
        : undefined;
      const Ctor = win?.SpeechRecognition ?? win?.webkitSpeechRecognition;
      if (!Ctor) throw unavailableError("speechRecognition");
      const rec = new Ctor();
      if (options?.lang) rec.lang = options.lang;
      return await new Promise<{ transcript: string }>((resolve, reject) => {
        rec.onresult = (ev) => resolve({ transcript: ev.results[0]?.[0]?.transcript ?? "" });
        rec.onerror = (ev) => reject(unavailableError("speechRecognition", ev.error));
        rec.start();
      });
    }),
  stop: () => callBridgeOrFallback("speechRecognition", "stop", undefined, async () => {}),
});

export const textToSpeech: TextToSpeechModule = makeNativeModule("textToSpeech", {
  isAvailable: async () => typeof window !== "undefined" && "speechSynthesis" in window,
  speak: (options) =>
    callBridgeOrFallback("textToSpeech", "speak", options, async () => {
      if (typeof window === "undefined" || !("speechSynthesis" in window)) throw unavailableError("textToSpeech");
      const utter = new SpeechSynthesisUtterance(options.text);
      if (options.lang) utter.lang = options.lang;
      if (options.rate) utter.rate = options.rate;
      if (options.pitch) utter.pitch = options.pitch;
      window.speechSynthesis.speak(utter);
    }),
  stop: () =>
    callBridgeOrFallback("textToSpeech", "stop", undefined, async () => {
      if (typeof window !== "undefined" && "speechSynthesis" in window) window.speechSynthesis.cancel();
    }),
});

export const accessibility = createBridgeOnlyModule("accessibility");

function createPaymentModule(name: string): PaymentModule {
  return makeNativeModule(name, {
    isAvailable: async () => typeof window !== "undefined" && "PaymentRequest" in window,
    canMakePayments: () => callBridgeOrFallback(name, "canMakePayments", undefined, async () => false),
    requestPayment: (options) =>
      callBridgeOrFallback(name, "requestPayment", options, async () => {
        throw unavailableError(name);
      }),
  });
}

export const inAppPurchase = createPaymentModule("inAppPurchase");
export const applePay = createPaymentModule("applePay");
export const googlePay = createPaymentModule("googlePay");

export const augmentedReality = createBridgeOnlyModule("augmentedReality");
export const virtualReality = createBridgeOnlyModule("virtualReality");
export const pictureInPicture = createBridgeOnlyModule("pictureInPicture");
export const dragAndDrop = createBridgeOnlyModule("dragAndDrop");
export const fileAssociation = createBridgeOnlyModule("fileAssociation");
export const systemTray = createBridgeOnlyModule("systemTray");
export const multiWindow = createBridgeOnlyModule("multiWindow");
export const appExtensions = createBridgeOnlyModule("appExtensions");

export const carPlay = createBridgeOnlyModule("carPlay");
export const androidAuto = createBridgeOnlyModule("androidAuto");
export const wearable = createBridgeOnlyModule("wearable");
export const health = createBridgeOnlyModule("health");
export const cloudStorage = createBridgeOnlyModule("cloudStorage");
