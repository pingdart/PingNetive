import { NativeModuleBase } from "./types.js";
export interface AppModule extends NativeModuleBase {
    getInfo(): Promise<{
        name: string;
        version: string;
        buildNumber: string;
    }>;
    exit(): Promise<void>;
    openSettings(): Promise<void>;
}
export interface AppLifecycleModule extends NativeModuleBase {
    addStateListener(callback: (state: "active" | "background" | "inactive") => void): () => void;
}
export interface AppUpdateModule extends NativeModuleBase {
    checkForUpdate(): Promise<{
        available: boolean;
        latestVersion?: string;
    }>;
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
    alert(options: {
        title?: string;
        message: string;
        buttonText?: string;
    }): Promise<void>;
    confirm(options: {
        title?: string;
        message: string;
        okText?: string;
        cancelText?: string;
    }): Promise<boolean>;
    prompt(options: {
        title?: string;
        message: string;
        defaultValue?: string;
    }): Promise<string | null>;
}
export interface ToastModule extends NativeModuleBase {
    show(options: {
        text: string;
        duration?: "short" | "long";
    }): Promise<void>;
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
    scan(): Promise<{
        value: string;
        format: string;
    }>;
}
export interface SpeechRecognitionModule extends NativeModuleBase {
    start(options?: {
        lang?: string;
    }): Promise<{
        transcript: string;
    }>;
    stop(): Promise<void>;
}
export interface TextToSpeechModule extends NativeModuleBase {
    speak(options: {
        text: string;
        lang?: string;
        rate?: number;
        pitch?: number;
    }): Promise<void>;
    stop(): Promise<void>;
}
export interface PaymentModule extends NativeModuleBase {
    canMakePayments(): Promise<boolean>;
    requestPayment(options: {
        amount: number;
        currency: string;
        label?: string;
    }): Promise<{
        token: string;
    }>;
}
export declare const app: AppModule;
export declare const appLifecycle: AppLifecycleModule;
export declare const appUpdate: AppUpdateModule;
export declare const appReview: AppReviewModule;
export declare const backgroundTask: BackgroundTaskModule;
export declare const foregroundService: NativeModuleBase;
export declare const backgroundFetch: NativeModuleBase;
export declare const backgroundLocation: NativeModuleBase;
export declare const statusBar: StatusBarModule;
export declare const navigationBar: NavigationBarModule;
export declare const splashScreen: SplashScreenModule;
export declare const keyboard: KeyboardModule;
export declare const haptics: HapticsModule;
export declare const vibration: VibrationModule;
export declare const screenOrientation: ScreenOrientationModule;
export declare const brightness: BrightnessModule;
export declare const fullscreen: FullscreenModule;
export interface SafeAreaModule extends NativeModuleBase {
    getInsets(): Promise<{
        top: number;
        right: number;
        bottom: number;
        left: number;
    }>;
}
export declare const safeArea: SafeAreaModule;
export declare const systemTheme: SystemThemeModule;
export interface WindowModule extends NativeModuleBase {
    setTitle(title: string): Promise<void>;
}
export declare const windowModule: WindowModule;
export declare const dialog: DialogModule;
export declare const toast: ToastModule;
export declare const flashlight: FlashlightModule;
export declare const printer: PrinterModule;
export declare const barcodeScanner: ScannerModule;
export declare const qrScanner: ScannerModule;
export declare const externalDisplay: NativeModuleBase;
export interface GamepadModule extends NativeModuleBase {
    getGamepads(): Promise<Array<{
        id: string;
        index: number;
        connected: boolean;
    }>>;
}
export declare const gamepad: GamepadModule;
export declare const mouse: NativeModuleBase;
export declare const stylus: NativeModuleBase;
export declare const calendar: NativeModuleBase;
export declare const reminders: NativeModuleBase;
export declare const alarms: NativeModuleBase;
export declare const widgets: NativeModuleBase;
export declare const shortcuts: NativeModuleBase;
export declare const speechRecognition: SpeechRecognitionModule;
export declare const textToSpeech: TextToSpeechModule;
export declare const accessibility: NativeModuleBase;
export declare const inAppPurchase: PaymentModule;
export declare const applePay: PaymentModule;
export declare const googlePay: PaymentModule;
export declare const augmentedReality: NativeModuleBase;
export declare const virtualReality: NativeModuleBase;
export declare const pictureInPicture: NativeModuleBase;
export declare const dragAndDrop: NativeModuleBase;
export declare const fileAssociation: NativeModuleBase;
export declare const systemTray: NativeModuleBase;
export declare const multiWindow: NativeModuleBase;
export declare const appExtensions: NativeModuleBase;
export declare const carPlay: NativeModuleBase;
export declare const androidAuto: NativeModuleBase;
export declare const wearable: NativeModuleBase;
export declare const health: NativeModuleBase;
export declare const cloudStorage: NativeModuleBase;
//# sourceMappingURL=system_ui.d.ts.map