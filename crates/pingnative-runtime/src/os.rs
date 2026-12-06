//! Universal `os` platform, device, environment, and architecture detection.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileTarget {
    Web,
    Windows,
    MacOS,
    Linux,
    Android,
    Ios,
}

impl CompileTarget {
    pub fn current_host() -> Self {
        if cfg!(target_os = "android") {
            Self::Android
        } else if cfg!(target_os = "ios") {
            Self::Ios
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOS
        } else {
            Self::Linux
        }
    }
}

#[derive(Debug, Clone)]
pub struct OsInfo {
    pub target: CompileTarget,
    pub os_version: String,
    pub device_model: String,
    pub device_manufacturer: String,
    pub sdk_version: String,
    pub app_version: String,
    pub build_number: String,
    pub is_emulator: bool,
    pub is_simulator: bool,
    pub is_tablet: bool,
    pub is_tv: bool,
    pub is_foldable: bool,
    pub is_debug: bool,
    pub width: f32,
    pub height: f32,
    pub pixel_ratio: f32,
}

impl Default for OsInfo {
    fn default() -> Self {
        Self::for_current_process()
    }
}

impl OsInfo {
    pub fn for_current_process() -> Self {
        let target = CompileTarget::current_host();
        let (device_model, device_manufacturer) = match target {
            CompileTarget::Windows => ("Windows PC".into(), "Microsoft".into()),
            CompileTarget::MacOS => ("Mac".into(), "Apple".into()),
            CompileTarget::Linux => ("Linux PC".into(), "".into()),
            CompileTarget::Android => ("Android Device".into(), "".into()),
            CompileTarget::Ios => ("iPhone".into(), "Apple".into()),
            CompileTarget::Web => ("Browser".into(), "".into()),
        };
        Self {
            target,
            os_version: String::new(),
            device_model,
            device_manufacturer,
            sdk_version: "0.1.0".into(),
            app_version: "0.1.0".into(),
            build_number: "1".into(),
            is_emulator: false,
            is_simulator: false,
            is_tablet: false,
            is_tv: false,
            is_foldable: false,
            is_debug: cfg!(debug_assertions),
            width: 0.0,
            height: 0.0,
            pixel_ratio: 1.0,
        }
    }

    pub fn number_prop(&self, name: &str) -> Option<f64> {
        Some(match name {
            "width" => self.width as f64,
            "height" => self.height as f64,
            "pixelRatio" => self.pixel_ratio as f64,
            _ => return None,
        })
    }

    pub fn bool_prop(&self, name: &str) -> Option<bool> {
        if let Some(v) = eval_compile_time_bool(self.target, name) {
            return Some(v);
        }
        Some(match name {
            "isTablet" => self.is_tablet,
            "isIPadOS" => self.target == CompileTarget::Ios && self.is_tablet,
            "isPhone" => {
                matches!(self.target, CompileTarget::Android | CompileTarget::Ios)
                    && !self.is_tablet
                    && !self.is_tv
            }
            "isMobile" => {
                matches!(self.target, CompileTarget::Android | CompileTarget::Ios) && !self.is_tv
            }
            "isDesktop" => matches!(
                self.target,
                CompileTarget::Windows | CompileTarget::MacOS | CompileTarget::Linux
            ),
            "isTV" => self.is_tv,
            "isAndroidTV" => self.target == CompileTarget::Android && self.is_tv,
            "isAppleTV" => self.target == CompileTarget::Ios && self.is_tv,
            "isFoldable" => self.is_foldable,
            "isSimulator" => self.is_simulator,
            "isEmulator" => self.is_emulator,
            "isPhysicalDevice" => !self.is_emulator && !self.is_simulator,
            "isDevelopment" | "isDebug" => self.is_debug,
            "isProduction" | "isRelease" => !self.is_debug,
            _ => return None,
        })
    }

    pub fn string_prop(&self, name: &str) -> Option<String> {
        if let Some(s) = eval_compile_time_string(self.target, name) {
            return Some(s.to_string());
        }
        Some(match name {
            "platformVersion" | "osVersion" => self.os_version.clone(),
            "deviceType" => {
                if self.is_tv {
                    "tv".into()
                } else if self.is_tablet {
                    "tablet".into()
                } else if matches!(self.target, CompileTarget::Android | CompileTarget::Ios) {
                    "phone".into()
                } else if self.target == CompileTarget::Web {
                    "browser".into()
                } else {
                    "desktop".into()
                }
            }
            "deviceModel" => self.device_model.clone(),
            "deviceManufacturer" => self.device_manufacturer.clone(),
            "sdkVersion" => self.sdk_version.clone(),
            "runtimeVersion" => env!("CARGO_PKG_VERSION").into(),
            "appVersion" => self.app_version.clone(),
            "buildNumber" => self.build_number.clone(),
            _ => return None,
        })
    }
}

/// Evaluates `os.<flag>` at compile time when deterministically known for `target`.
/// Returns `None` for flags that require runtime device detection.
pub fn eval_compile_time_bool(target: CompileTarget, name: &str) -> Option<bool> {
    Some(match name {
        // 1. Operating systems
        "isAndroid" => target == CompileTarget::Android,
        "isIOS" => target == CompileTarget::Ios,
        "isIPadOS" if target != CompileTarget::Ios => false,
        "isIPadOS" => return None, // determined by tablet check at runtime on iOS
        "isWindows" => target == CompileTarget::Windows,
        "isMacOS" => target == CompileTarget::MacOS,
        "isLinux" => target == CompileTarget::Linux,
        "isChromeOS" | "isHarmonyOS" | "isFreeBSD" => false,
        "isWeb" => target == CompileTarget::Web,

        // 2. Compile-time device types
        "isDesktop" => matches!(
            target,
            CompileTarget::Windows | CompileTarget::MacOS | CompileTarget::Linux
        ),
        "isWearable" | "isWatch" | "isAutomotive" | "isEmbedded" | "isXR" | "isConsole"
        | "isServer" | "isIoT" => false,

        // 3. Platform variants
        "isWindowsDesktop" => target == CompileTarget::Windows,
        "isWindowsServer"
        | "isAndroidAuto"
        | "isAndroidAutomotive"
        | "isWearOS"
        | "isFireOS"
        | "isFireTV"
        | "isWatchOS"
        | "isVisionOS"
        | "isCarPlay" => false,
        "isAppleTV" if target != CompileTarget::Ios => false,
        "isAppleTV" => return None,

        // 4. Application environments
        "isNative" => target != CompileTarget::Web,
        "isBrowser" => false,
        "isWebView" | "isPWA" => false,
        "isMainApp" => true,
        "isAppExtension" | "isIOSExtension" => false,
        "isIOSMainApp" => target == CompileTarget::Ios,
        "isAndroidMainApp" => target == CompileTarget::Android,
        "isSSR" | "isClient" | "isHeadless" => false,

        // 5. CPU architectures (known for AOT target triples)
        "isARM" | "isARM64" => matches!(target, CompileTarget::Android | CompileTarget::Ios),
        "isARM32" | "isX86" | "isRISCV64" | "isWASM" | "is32Bit" => false,
        "isX64" => matches!(
            target,
            CompileTarget::Windows | CompileTarget::MacOS | CompileTarget::Linux
        ),
        "is64Bit" => target != CompileTarget::Web,

        _ => return None,
    })
}

pub fn eval_compile_time_string(target: CompileTarget, name: &str) -> Option<&'static str> {
    Some(match name {
        "platform" => match target {
            CompileTarget::Android => "android",
            CompileTarget::Ios => "ios",
            CompileTarget::Windows => "windows",
            CompileTarget::MacOS => "macos",
            CompileTarget::Linux => "linux",
            CompileTarget::Web => "web",
        },
        "osName" => match target {
            CompileTarget::Android => "Android",
            CompileTarget::Ios => "iOS",
            CompileTarget::Windows => "Windows",
            CompileTarget::MacOS => "macOS",
            CompileTarget::Linux => "Linux",
            CompileTarget::Web => "Web",
        },
        "architecture" => match target {
            CompileTarget::Android | CompileTarget::Ios => "arm64",
            CompileTarget::Windows | CompileTarget::MacOS | CompileTarget::Linux => "x64",
            CompileTarget::Web => "wasm",
        },
        "runtime" => {
            if target == CompileTarget::Web {
                "browser"
            } else {
                "pingengine-aot"
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compile_time_os_flags_and_ipados_runtime_detection() {
        assert_eq!(
            eval_compile_time_bool(CompileTarget::Android, "isAndroid"),
            Some(true)
        );
        assert_eq!(
            eval_compile_time_bool(CompileTarget::Android, "isIOS"),
            Some(false)
        );
        assert_eq!(
            eval_compile_time_bool(CompileTarget::Windows, "isWindows"),
            Some(true)
        );
        assert_eq!(
            eval_compile_time_bool(CompileTarget::Web, "isWeb"),
            Some(true)
        );
        assert_eq!(eval_compile_time_bool(CompileTarget::Ios, "isIPadOS"), None);
        assert_eq!(
            eval_compile_time_bool(CompileTarget::Android, "isIPadOS"),
            Some(false)
        );

        let mut ipad = OsInfo::for_current_process();
        ipad.target = CompileTarget::Ios;
        ipad.is_tablet = true;
        assert_eq!(ipad.bool_prop("isIOS"), Some(true));
        assert_eq!(ipad.bool_prop("isIPadOS"), Some(true));
        assert_eq!(ipad.bool_prop("isPhone"), Some(false));
        assert_eq!(ipad.string_prop("deviceType").as_deref(), Some("tablet"));
    }
}
