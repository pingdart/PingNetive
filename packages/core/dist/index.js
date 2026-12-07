export { os } from "./os.js";
export { stor, storage } from "./stor.js";
export { computeVirtualWindow, VirtualList, VirtualGrid, SectionList, } from "./virtual.js";
export { native, NativeApiError, } from "./native/index.js";
export function defineConfig(config) {
    const safeArea = typeof config.native?.safeArea === "boolean"
        ? {
            enabled: config.native.safeArea,
            top: config.native.safeArea,
            bottom: config.native.safeArea,
            backgroundColor: "#FFFFFF",
            bottomBackgroundColor: "#FFFFFF",
            iconStyle: "dark",
        }
        : {
            enabled: true,
            top: true,
            bottom: true,
            backgroundColor: "#FFFFFF",
            bottomBackgroundColor: config.native?.safeArea?.backgroundColor ?? "#FFFFFF",
            iconStyle: "dark",
            ...config.native?.safeArea,
        };
    const resolvedIcon = typeof config.icon === "string"
        ? {
            src: config.icon,
            backgroundColor: "#2563EB",
            foregroundColor: "#FFFFFF",
            adaptive: true,
        }
        : {
            backgroundColor: "#2563EB",
            foregroundColor: "#FFFFFF",
            adaptive: true,
            ...config.icon,
        };
    const resolvedFonts = {
        dir: "./public/fonts",
        ...config.fonts,
    };
    return {
        version: "0.1.0",
        versionCode: 1,
        icon: resolvedIcon,
        fonts: resolvedFonts,
        packageName: config.packageName ?? config.bundleId ?? "dev.pingnative.app",
        bundleId: config.bundleId ?? config.packageName ?? "dev.pingnative.app",
        web: { ssr: true, ...config.web },
        native: {
            renderer: "platform",
            strictAot: true,
            ...config.native,
            safeArea,
        },
        android: {
            minSdk: 24,
            targetSdk: 35,
            compileSdk: 35,
            ...config.android,
        },
        ios: {
            deploymentTarget: "15.0",
            ...config.ios,
        },
        firebase: {
            enabled: false,
            googleServicesJson: "./google-services.json",
            googleServiceInfoPlist: "./GoogleService-Info.plist",
            ...config.firebase,
        },
        ...config,
    };
}
/**
 * Screen-level SafeArea & status-bar wrapper.
 * On Web, renders its children directly; on Android/iOS, controls system bar insets, colors, and icon style for the active screen.
 */
export function SafeArea(props) {
    return props.children ?? null;
}
//# sourceMappingURL=index.js.map