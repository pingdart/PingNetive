function detectWebEnvironment() {
    const isServerEnv = typeof window === "undefined";
    const isDev = typeof process !== "undefined" &&
        process.env?.NODE_ENV !== "production";
    const ua = !isServerEnv && typeof navigator !== "undefined"
        ? navigator.userAgent || ""
        : "";
    const uaLower = ua.toLowerCase();
    // On Next.js Web target, `isWeb` is true for both SSR and browser hydration.
    const isWeb = true;
    const isHeadless = uaLower.includes("headless") ||
        (!isServerEnv &&
            typeof navigator !== "undefined" &&
            Boolean(navigator.webdriver));
    const isWebView = !isServerEnv &&
        (/; wv\)/i.test(ua) || (uaLower.includes("iphone") && !uaLower.includes("safari")));
    const isPWA = !isServerEnv &&
        typeof window !== "undefined" &&
        Boolean(window.matchMedia?.("(display-mode: standalone)")?.matches);
    const isAndroidUA = uaLower.includes("android");
    const isIPadUA = uaLower.includes("ipad") ||
        (!isServerEnv &&
            typeof navigator !== "undefined" &&
            navigator.platform === "MacIntel" &&
            navigator.maxTouchPoints > 1);
    const isIOSUA = !isIPadUA && (uaLower.includes("iphone") || uaLower.includes("ipod"));
    const isChromeOS = uaLower.includes("cros");
    const isHarmonyOS = uaLower.includes("harmonyos");
    const isFireOS = uaLower.includes("silk") || uaLower.includes("aft");
    const isFireTV = uaLower.includes("aft");
    const isAndroidTV = isAndroidUA && (uaLower.includes("tv") || uaLower.includes("googletv"));
    const isTV = isAndroidTV || isFireTV || uaLower.includes("smart-tv") || uaLower.includes("appletv");
    const isTablet = isIPadUA || (isAndroidUA && !uaLower.includes("mobile"));
    const isPhone = !isTablet && (isIOSUA || (isAndroidUA && uaLower.includes("mobile")));
    const isMobile = isPhone || isTablet;
    const isDesktop = !isServerEnv && !isMobile && !isTV;
    const nodeArch = typeof process !== "undefined" && process.arch ? process.arch : "";
    const isARM64 = nodeArch === "arm64";
    const isARM32 = nodeArch === "arm";
    const isARM = isARM64 || isARM32;
    const isX64 = nodeArch === "x64" || uaLower.includes("x86_64") || uaLower.includes("win64") || uaLower.includes("wow64");
    const isX86 = nodeArch === "ia32" || (!isX64 && (uaLower.includes("i686") || uaLower.includes("x86")));
    const isRISCV64 = nodeArch === "riscv64";
    const is64Bit = isARM64 || isX64 || isRISCV64;
    const is32Bit = isARM32 || isX86;
    const osName = isServerEnv
        ? typeof process !== "undefined"
            ? process.platform
            : "server"
        : isAndroidUA
            ? "Android"
            : isIPadUA
                ? "iPadOS"
                : isIOSUA
                    ? "iOS"
                    : uaLower.includes("win")
                        ? "Windows"
                        : uaLower.includes("mac")
                            ? "macOS"
                            : isChromeOS
                                ? "ChromeOS"
                                : uaLower.includes("linux")
                                    ? "Linux"
                                    : "Web";
    return {
        // 1. Operating systems (on Web target, `isWeb` is true; native OS flags are false in AOT sense, while user-agent platform is reflected via `osName`/`isBrowser`)
        isAndroid: false,
        isIOS: false,
        isIPadOS: false,
        isWindows: false,
        isMacOS: false,
        isLinux: false,
        isChromeOS,
        isHarmonyOS,
        isFreeBSD: false,
        isWeb,
        // 2. Device types
        isMobile,
        isDesktop,
        isTablet,
        isPhone,
        isTV,
        isWearable: false,
        isWatch: false,
        isFoldable: false,
        isAutomotive: false,
        isEmbedded: false,
        isXR: false,
        isConsole: false,
        isServer: isServerEnv,
        isIoT: false,
        // 3. Platform variants
        isAndroidTV,
        isAndroidAuto: false,
        isAndroidAutomotive: false,
        isWearOS: false,
        isFireOS,
        isFireTV,
        isAppleTV: false,
        isWatchOS: false,
        isVisionOS: false,
        isCarPlay: false,
        isWindowsDesktop: false,
        isWindowsServer: false,
        // 4. Application environments
        isNative: false,
        isBrowser: !isServerEnv,
        isWebView,
        isPWA,
        isMainApp: true,
        isAppExtension: false,
        isIOSMainApp: false,
        isIOSExtension: false,
        isAndroidMainApp: false,
        isSimulator: false,
        isEmulator: false,
        isPhysicalDevice: !isServerEnv,
        isDevelopment: isDev,
        isProduction: !isDev,
        isDebug: isDev,
        isRelease: !isDev,
        isSSR: isServerEnv,
        isClient: !isServerEnv,
        isHeadless,
        // 5. CPU architectures
        isARM,
        isARM64,
        isARM32,
        isX86,
        isX64,
        isRISCV64,
        isWASM: false,
        is32Bit,
        is64Bit,
        // 6. Platform information
        platform: "web",
        platformVersion: "1.0",
        osName,
        osVersion: "",
        architecture: isARM64 ? "arm64" : isX64 ? "x64" : isX86 ? "x86" : "unknown",
        deviceType: isServerEnv ? "server" : isTV ? "tv" : isTablet ? "tablet" : isPhone ? "phone" : "desktop",
        deviceModel: isServerEnv ? "Server" : "Browser",
        deviceManufacturer: !isServerEnv && typeof navigator !== "undefined" ? navigator.vendor || "" : "",
        sdkVersion: "0.1.0",
        runtime: isServerEnv ? "node" : "browser",
        runtimeVersion: typeof process !== "undefined" && process.version ? process.version : "",
        appVersion: "0.1.0",
        buildNumber: "1",
        get width() {
            return typeof window !== "undefined" ? window.innerWidth : 0;
        },
        get height() {
            return typeof window !== "undefined" ? window.innerHeight : 0;
        },
        get pixelRatio() {
            return typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
        },
    };
}
export const os = detectWebEnvironment();
//# sourceMappingURL=os.js.map