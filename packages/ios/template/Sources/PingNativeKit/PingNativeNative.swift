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

public enum PingNativeNative {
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
            let parts = arg.split(separator: "|", maxSplits: 2, omittingEmptySubsequences: false)
            let httpMethod = parts.count == 3 ? String(parts[0]).uppercased() : (parts.count == 2 ? "POST" : "GET")
            let urlStr = parts.count >= 2 ? (parts.count == 3 ? String(parts[1]) : String(parts[0])) : arg
            let bodyStr = parts.count == 3 ? String(parts[2]) : (parts.count == 2 ? String(parts[1]) : "")
            guard let url = URL(string: urlStr) else {
                onResult(false, "", "INVALID_ARGUMENT: Invalid URL")
                return
            }
            var req = URLRequest(url: url, timeoutInterval: 10.0)
            req.httpMethod = httpMethod
            if !bodyStr.isEmpty {
                req.setValue("application/json", forHTTPHeaderField: "Content-Type")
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
            if method == "clear" {
                UIApplication.shared.applicationIconBadgeNumber = 0
            } else if let n = Int(arg) {
                UIApplication.shared.applicationIconBadgeNumber = n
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
}
#endif
