import { defineConfig } from "@pingnative/core";

export default defineConfig({
  appName: "PingNative",
  packageName: "dev.pingnative.myapp",
  bundleId: "dev.pingnative.myapp",
  version: "0.1.0",
  versionCode: 1,
  // App launcher icon: set a custom path like "./assets/icon.png", or customize colors/text below.
  // When `src` is omitted, PingNative generates a default launcher icon automatically.
  icon: {
    backgroundColor: "#2563EB",
    foregroundColor: "#FFFFFF",
    // src: "./assets/icon.png",
  },
  // Custom fonts: auto-discovers `.ttf`/`.otf` in `./public/fonts` by default.
  // Override `family`, `regular`, or `bold` below when switching fonts across all targets:
  fonts: {
    dir: "./public/fonts",
    // family: "MagettasDEMO",
    // regular: "./public/fonts/MagettasDEMO.otf",
    // bold: "./public/fonts/MagettasDEMO-Bold.otf",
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
      iconStyle: "dark", // "dark" (black icons) | "light" (white icons) | "auto"
    },
  },

  android: {
    minSdk: 24,
    targetSdk: 35,
    compileSdk: 35,
  },

  ios: {
    deploymentTarget: "15.0",
  },

  firebase: {
    enabled: false,
    googleServicesJson: "./google-services.json",
    googleServiceInfoPlist: "./GoogleService-Info.plist",
    // web: {
    //   apiKey: "",
    //   authDomain: "",
    //   projectId: "",
    //   storageBucket: "",
    //   messagingSenderId: "",
    //   appId: "",
    // },
  },
});
