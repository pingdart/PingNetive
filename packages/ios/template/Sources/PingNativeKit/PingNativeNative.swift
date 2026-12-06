#if canImport(UIKit)
import UIKit
#if canImport(AVFoundation)
import AVFoundation
#endif
#if canImport(LocalAuthentication)
import LocalAuthentication
#endif
#if canImport(UserNotifications)
import UserNotifications
#endif
#if canImport(Network)
import Network
#endif
#if canImport(Security)
import Security
#endif

public enum PingNativeNative {
    private static func parseKeyAndValue(_ arg: String) -> (String, String) {
        let trimmed = arg.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.hasPrefix("{"),
           let jsonData = trimmed.data(using: .utf8),
           let obj = try? JSONSerialization.jsonObject(with: jsonData) as? [String: Any] {
            if let argsArr = obj["args"] as? [Any] {
                if argsArr.count >= 2 {
                    return ("\(argsArr[0])", "\(argsArr[1])")
                }
                if argsArr.count == 1 {
                    return ("\(argsArr[0])", "")
                }
            }
            let key = obj["key"].map { "\($0)" } ?? ""
            let val = obj["value"].map { "\($0)" } ?? ""
            return (key, val)
        }
        let parts = arg.split(separator: "|", maxSplits: 1, omittingEmptySubsequences: false)
        return parts.count > 1 ? (String(parts[0]), String(parts[1])) : (arg, "")
    }

    #if canImport(Network)
    private static var pathMonitor: NWPathMonitor?
    private static var monitorStarted = false
    private static var currentConnected = false
    private static var currentInterface = "none"

    private static func ensureNetworkMonitor() {
        guard !monitorStarted else { return }
        monitorStarted = true
        let monitor = NWPathMonitor()
        monitor.pathUpdateHandler = { path in
            currentConnected = (path.status == .satisfied)
            if path.usesInterfaceType(.wifi) {
                currentInterface = "wifi"
            } else if path.usesInterfaceType(.cellular) {
                currentInterface = "cellular"
            } else if path.usesInterfaceType(.wiredEthernet) {
                currentInterface = "ethernet"
            } else if currentConnected {
                currentInterface = "other"
            } else {
                currentInterface = "none"
            }
        }
        monitor.start(queue: DispatchQueue.global(qos: .utility))
        let path = monitor.currentPath
        currentConnected = (path.status == .satisfied)
        if path.usesInterfaceType(.wifi) {
            currentInterface = "wifi"
        } else if path.usesInterfaceType(.cellular) {
            currentInterface = "cellular"
        } else if path.usesInterfaceType(.wiredEthernet) {
            currentInterface = "ethernet"
        } else if currentConnected {
            currentInterface = "other"
        } else {
            currentInterface = "none"
        }
        pathMonitor = monitor
    }
    #endif

    public static func telemetry() -> (batteryLevel: Float, batteryCharging: Bool, networkConnected: Bool, networkType: String, clipboardText: String) {
        UIDevice.current.isBatteryMonitoringEnabled = true
        let rawLevel = UIDevice.current.batteryLevel
        let batteryLevel: Float = rawLevel >= 0 ? rawLevel : 1.0
        let state = UIDevice.current.batteryState
        let charging = (state == .charging || state == .full)
        let clipboard = UIPasteboard.general.string ?? ""
        #if canImport(Network)
        ensureNetworkMonitor()
        return (batteryLevel, charging, currentConnected, currentInterface, clipboard)
        #else
        return (batteryLevel, charging, false, "unknown", clipboard)
        #endif
    }

    public static func dispatch(
        from view: UIView,
        module: String,
        method: String,
        arg: String,
        onResult: @escaping (_ ok: Bool, _ valueText: String, _ errorText: String?) -> Void = { _, _, _ in }
    ) {
        switch module {
        case "haptics":
            switch method {
            case "notification":
                let gen = UINotificationFeedbackGenerator()
                gen.notificationOccurred(arg == "error" ? .error : (arg == "warning" ? .warning : .success))
            case "selectionChanged":
                let gen = UISelectionFeedbackGenerator()
                gen.selectionChanged()
            default:
                let style: UIImpactFeedbackGenerator.FeedbackStyle = arg == "heavy" ? .heavy : (arg == "light" ? .light : .medium)
                let gen = UIImpactFeedbackGenerator(style: style)
                gen.impactOccurred()
            }
        case "vibration":
            #if canImport(AVFoundation)
            AudioServicesPlaySystemSound(kSystemSoundID_Vibrate)
            #endif
        case "clipboard":
            if method == "write" {
                UIPasteboard.general.string = arg
                onResult(true, "true", nil)
            } else if method == "read" {
                onResult(true, UIPasteboard.general.string ?? "", nil)
            }
        case "battery":
            let tele = telemetry()
            let pct = Int(round(tele.batteryLevel * 100))
            let state = tele.batteryCharging ? "charging" : "battery"
            onResult(true, "\(pct)% (\(state))", nil)
        case "network":
            let tele = telemetry()
            onResult(true, tele.networkConnected ? "connected (\(tele.networkType))" : "offline", nil)
        case "fetch":
            let trimmed = arg.trimmingCharacters(in: .whitespacesAndNewlines)
            var httpMethod = "GET"
            var urlStr = trimmed
            var bodyStr = ""
            var timeoutSec = 10.0
            var customHeaders: [String: String] = [:]
            if trimmed.hasPrefix("{"),
               let jsonData = trimmed.data(using: .utf8),
               let obj = try? JSONSerialization.jsonObject(with: jsonData) as? [String: Any] {
                urlStr = (obj["url"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
                let m = (obj["method"] as? String ?? "GET").trimmingCharacters(in: .whitespacesAndNewlines)
                httpMethod = m.isEmpty ? "GET" : m.uppercased()
                bodyStr = obj["body"] as? String ?? ""
                if urlStr.isEmpty, let argsArr = obj["args"] as? [Any], !argsArr.isEmpty {
                    let s0 = "\(argsArr[0])".trimmingCharacters(in: .whitespacesAndNewlines)
                    if argsArr.count == 1 {
                        urlStr = s0
                    } else if argsArr.count == 2 {
                        httpMethod = "POST"
                        urlStr = s0
                        bodyStr = "\(argsArr[1])"
                    } else {
                        let m0 = s0.uppercased()
                        httpMethod = m0.isEmpty ? "GET" : m0
                        urlStr = "\(argsArr[1])".trimmingCharacters(in: .whitespacesAndNewlines)
                        bodyStr = "\(argsArr[2])"
                    }
                }
                if let tMs = obj["timeoutMs"] as? Double {
                    timeoutSec = max(0.2, min(60.0, tMs / 1000.0))
                }
                if let hdrs = obj["headers"] as? [String: String] {
                    customHeaders = hdrs
                }
            } else {
                let parts = arg.split(separator: "|", maxSplits: 2, omittingEmptySubsequences: false)
                httpMethod = parts.count == 3 ? String(parts[0]).uppercased() : (parts.count == 2 ? "POST" : "GET")
                urlStr = parts.count >= 2 ? (parts.count == 3 ? String(parts[1]) : String(parts[0])) : trimmed
                bodyStr = parts.count == 3 ? String(parts[2]) : (parts.count == 2 ? String(parts[1]) : "")
            }
            guard let url = URL(string: urlStr) else {
                onResult(false, "", "INVALID_ARGUMENT: Invalid URL")
                return
            }
            var req = URLRequest(url: url, timeoutInterval: timeoutSec)
            req.httpMethod = httpMethod
            var hasContentType = false
            for (k, v) in customHeaders {
                if k.lowercased() == "content-type" { hasContentType = true }
                req.setValue(v, forHTTPHeaderField: k)
            }
            if !bodyStr.isEmpty {
                if !hasContentType {
                    req.setValue("application/json", forHTTPHeaderField: "Content-Type")
                }
                req.httpBody = bodyStr.data(using: .utf8)
            }
            URLSession.shared.dataTask(with: req) { data, response, error in
                if let error = error {
                    onResult(false, "", error.localizedDescription)
                    return
                }
                let text = data.flatMap { String(data: $0, encoding: .utf8) } ?? ""
                if let httpResp = response as? HTTPURLResponse, httpResp.statusCode >= 400 {
                    onResult(false, "", "HTTP \(httpResp.statusCode): \(text)")
                    return
                }
                onResult(true, text, nil)
            }.resume()
        case "filesystem":
            handleFilesystem(method: method, arg: arg, onResult: onResult)
        case "secureStorage", "keychain":
            #if canImport(Security)
            handleKeychain(method: method, arg: arg, onResult: onResult)
            #else
            onResult(false, "", "UNSUPPORTED: Apple Security framework unavailable")
            #endif
        case "flashlight":
            #if canImport(AVFoundation)
            if let dev = AVCaptureDevice.default(for: .video), dev.hasTorch {
                try? dev.lockForConfiguration()
                if method == "turnOn" {
                    dev.torchMode = .on
                } else if method == "turnOff" {
                    dev.torchMode = .off
                } else {
                    dev.torchMode = (dev.torchMode == .on) ? .off : .on
                }
                dev.unlockForConfiguration()
            }
            #endif
        case "biometrics", "faceID", "touchID":
            #if canImport(LocalAuthentication)
            if method == "authenticate" {
                let ctx = LAContext()
                var err: NSError?
                if ctx.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &err) {
                    ctx.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: arg.isEmpty ? "Verify identity" : arg) { ok, evalErr in
                        onResult(ok, ok ? "verified" : "denied", evalErr?.localizedDescription)
                    }
                } else {
                    onResult(false, "", err?.localizedDescription ?? "Biometrics unavailable")
                }
            }
            #endif
        case "notifications", "localNotifications", "pushNotifications":
            #if canImport(UserNotifications)
            if method == "schedule" || method == "register" || method == "requestPermissions" {
                UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .badge, .sound]) { _, _ in }
            }
            #endif
        case "badge":
            let count = method == "clear" ? 0 : (Int(arg) ?? 0)
            if #available(iOS 16.0, *) {
                UNUserNotificationCenter.current().setBadgeCount(count)
            } else {
                UIApplication.shared.applicationIconBadgeNumber = count
            }
        case "dialog", "toast":
            if let vc = view.window?.rootViewController {
                let alert = UIAlertController(title: PingNativeAppConfig.appName, message: arg.isEmpty ? "Notice" : arg, preferredStyle: .alert)
                alert.addAction(UIAlertAction(title: "OK", style: .default))
                vc.present(alert, animated: true)
            }
        case "share":
            if let vc = view.window?.rootViewController, !arg.isEmpty {
                let shareVc = UIActivityViewController(activityItems: [arg], applicationActivities: nil)
                vc.present(shareVc, animated: true)
            }
        case "deepLinks":
            if method == "openUrl", let url = URL(string: arg) {
                UIApplication.shared.open(url)
            }
        case "phone":
            if let url = URL(string: "tel:\(arg)") {
                UIApplication.shared.open(url)
            }
        case "app":
            if method == "openSettings", let url = URL(string: UIApplication.openSettingsURLString) {
                UIApplication.shared.open(url)
            }
        default:
            break
        }
    }

    private static func handleFilesystem(
        method: String,
        arg: String,
        onResult: @escaping (_ ok: Bool, _ valueText: String, _ errorText: String?) -> Void
    ) {
        guard let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first else {
            onResult(false, "", "UNAVAILABLE: App support directory unavailable")
            return
        }
        let filesRoot = appSupport.appendingPathComponent("PingNative/files", isDirectory: true).standardizedFileURL
        try? FileManager.default.createDirectory(at: filesRoot, withIntermediateDirectories: true)

        func safeResolve(_ relPath: String) -> URL? {
            let trimmed = relPath.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed.isEmpty || trimmed.hasPrefix("/") || trimmed.contains("..") {
                return nil
            }
            let target = filesRoot.appendingPathComponent(trimmed).standardizedFileURL
            guard target.path == filesRoot.path || target.path.hasPrefix(filesRoot.path + "/") else {
                return nil
            }
            return target
        }

        switch method {
        case "writeFile":
            let (rel, content) = parseKeyAndValue(arg)
            guard let target = safeResolve(rel) else {
                onResult(false, "false", "INVALID_ARGUMENT: Path must stay inside app files directory")
                return
            }
            do {
                try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
                try content.write(to: target, atomically: true, encoding: .utf8)
                onResult(true, "true", nil)
            } catch {
                onResult(false, "false", "HARDWARE_ERROR: \(error.localizedDescription)")
            }
        case "readFile":
            guard let target = safeResolve(arg) else {
                onResult(false, "", "INVALID_ARGUMENT: Path must stay inside app files directory")
                return
            }
            do {
                let text = try String(contentsOf: target, encoding: .utf8)
                onResult(true, text, nil)
            } catch {
                onResult(false, "", "HARDWARE_ERROR: \(error.localizedDescription)")
            }
        case "deleteFile":
            guard let target = safeResolve(arg) else {
                onResult(false, "false", "INVALID_ARGUMENT: Path must stay inside app files directory")
                return
            }
            do {
                if FileManager.default.fileExists(atPath: target.path) {
                    try FileManager.default.removeItem(at: target)
                }
                onResult(true, "true", nil)
            } catch {
                onResult(false, "false", "HARDWARE_ERROR: \(error.localizedDescription)")
            }
        case "exists":
            let exists = safeResolve(arg).map { FileManager.default.fileExists(atPath: $0.path) } ?? false
            onResult(true, exists ? "true" : "false", nil)
        case "listDir":
            let target = arg.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? filesRoot : safeResolve(arg)
            guard let dirUrl = target else {
                onResult(false, "", "INVALID_ARGUMENT: Path must stay inside app files directory")
                return
            }
            let names = (try? FileManager.default.contentsOfDirectory(atPath: dirUrl.path))?.sorted() ?? []
            onResult(true, names.joined(separator: ", "), nil)
        default:
            onResult(false, "", "UNSUPPORTED: Unknown filesystem.\(method)")
        }
    }

    #if canImport(Security)
    private static func handleKeychain(
        method: String,
        arg: String,
        onResult: @escaping (_ ok: Bool, _ valueText: String, _ errorText: String?) -> Void
    ) {
        let service = Bundle.main.bundleIdentifier ?? "dev.pingnative.app"
        let accessGroup = ProcessInfo.processInfo.environment["PINGNATIVE_KEYCHAIN_ACCESS_GROUP"]?.trimmingCharacters(in: .whitespacesAndNewlines)
        func applyScope(_ dict: inout [CFString: Any]) {
            if let g = accessGroup, !g.isEmpty {
                dict[kSecAttrAccessGroup] = g
            }
        }
        switch method {
        case "set":
            let (rawKey, val) = parseKeyAndValue(arg)
            let key = rawKey.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !key.isEmpty, let data = val.data(using: .utf8) else {
                onResult(false, "false", "INVALID_ARGUMENT: Keychain key must not be empty")
                return
            }
            var query: [CFString: Any] = [
                kSecClass: kSecClassGenericPassword,
                kSecAttrService: service,
                kSecAttrAccount: key,
            ]
            applyScope(&query)
            let attrs: [CFString: Any] = [
                kSecValueData: data,
                kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            ]
            var status = SecItemUpdate(query as CFDictionary, attrs as CFDictionary)
            if status == errSecItemNotFound {
                var insert = query
                insert[kSecValueData] = data
                insert[kSecAttrAccessible] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
                status = SecItemAdd(insert as CFDictionary, nil)
            }
            if status == errSecSuccess {
                onResult(true, "true", nil)
            } else {
                onResult(false, "false", "HARDWARE_ERROR: Keychain write OSStatus \(status)")
            }
        case "get":
            let key = arg.trimmingCharacters(in: .whitespacesAndNewlines)
            var query: [CFString: Any] = [
                kSecClass: kSecClassGenericPassword,
                kSecAttrService: service,
                kSecAttrAccount: key,
                kSecReturnData: true,
                kSecMatchLimit: kSecMatchLimitOne,
            ]
            applyScope(&query)
            var result: AnyObject?
            let status = SecItemCopyMatching(query as CFDictionary, &result)
            if status == errSecItemNotFound {
                onResult(true, "", nil)
            } else if status == errSecSuccess, let data = result as? Data, let text = String(data: data, encoding: .utf8) {
                onResult(true, text, nil)
            } else {
                onResult(false, "", "HARDWARE_ERROR: Keychain read OSStatus \(status)")
            }
        case "has":
            let key = arg.trimmingCharacters(in: .whitespacesAndNewlines)
            var query: [CFString: Any] = [
                kSecClass: kSecClassGenericPassword,
                kSecAttrService: service,
                kSecAttrAccount: key,
                kSecMatchLimit: kSecMatchLimitOne,
            ]
            applyScope(&query)
            let status = SecItemCopyMatching(query as CFDictionary, nil)
            onResult(true, status == errSecSuccess ? "true" : "false", nil)
        case "remove":
            let key = arg.trimmingCharacters(in: .whitespacesAndNewlines)
            var query: [CFString: Any] = [
                kSecClass: kSecClassGenericPassword,
                kSecAttrService: service,
                kSecAttrAccount: key,
            ]
            applyScope(&query)
            let status = SecItemDelete(query as CFDictionary)
            let ok = (status == errSecSuccess || status == errSecItemNotFound)
            onResult(ok, ok ? "true" : "false", ok ? nil : "HARDWARE_ERROR: Keychain delete OSStatus \(status)")
        case "isAvailable":
            onResult(true, "true", nil)
        case "clear":
            var query: [CFString: Any] = [
                kSecClass: kSecClassGenericPassword,
                kSecAttrService: service,
            ]
            applyScope(&query)
            let status = SecItemDelete(query as CFDictionary)
            let ok = (status == errSecSuccess || status == errSecItemNotFound)
            onResult(ok, ok ? "true" : "false", ok ? nil : "HARDWARE_ERROR: Keychain clear OSStatus \(status)")
        default:
            onResult(false, "", "UNSUPPORTED: Unknown secureStorage.\(method)")
        }
    }
    #endif
}
#endif
