#if canImport(UIKit)
import UIKit
#if canImport(AVFoundation)
import AVFoundation
#endif
#if canImport(Contacts)
import Contacts
#endif
#if canImport(CoreBluetooth)
import CoreBluetooth
#endif
#if canImport(CoreLocation)
import CoreLocation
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
#if canImport(UniformTypeIdentifiers)
import UniformTypeIdentifiers
#endif
#if canImport(WebKit)
import WebKit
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
                let statusCode = (response as? HTTPURLResponse)?.statusCode ?? 200
                if method == "response" {
                    var parsedData: Any = NSNull()
                    if let rawData = text.data(using: .utf8),
                       let obj = try? JSONSerialization.jsonObject(with: rawData) {
                        parsedData = obj
                    }
                    let respDict: [String: Any] = [
                        "__type": "Response",
                        "ok": statusCode >= 200 && statusCode < 400,
                        "status": statusCode,
                        "statusText": statusCode < 400 ? "OK" : "HTTP \(statusCode)",
                        "body": text,
                        "data": parsedData,
                    ]
                    if let serialized = try? JSONSerialization.data(withJSONObject: respDict),
                       let jsonText = String(data: serialized, encoding: .utf8) {
                        onResult(true, jsonText, nil)
                    } else {
                        onResult(false, "", "Failed encoding fetch response")
                    }
                    return
                }
                if statusCode >= 400 {
                    onResult(false, "", "HTTP \(statusCode): \(text)")
                    return
                }
                onResult(true, text, nil)
            }.resume()
        case "webview":
            handleWebView(method: method, arg: arg, onResult: onResult)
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
            let ctx = LAContext()
            var err: NSError?
            if method == "getBiometryType" {
                if ctx.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &err) {
                    switch ctx.biometryType {
                    case .faceID: onResult(true, "faceID", nil)
                    case .touchID: onResult(true, "touchID", nil)
                    default: onResult(true, "none", nil)
                    }
                } else {
                    onResult(true, "none", nil)
                }
            } else if method == "authenticate" {
                if ctx.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &err) {
                    ctx.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: arg.isEmpty ? "Verify identity" : arg) { ok, evalErr in
                        onResult(ok, ok ? "verified" : "denied", evalErr?.localizedDescription)
                    }
                } else {
                    onResult(false, "", "UNAVAILABLE: \(err?.localizedDescription ?? "Biometrics unavailable")")
                }
            }
            #endif
        case "notifications", "localNotifications", "pushNotifications":
            #if canImport(UserNotifications)
            let center = UNUserNotificationCenter.current()
            if method == "cancel" {
                if !arg.isEmpty {
                    center.removePendingNotificationRequests(withIdentifiers: [arg])
                }
                onResult(true, "true", nil)
            } else if method == "schedule" || method == "register" || method == "requestPermissions" {
                let (titleVal, bodyVal) = parseKeyAndValue(arg)
                let titleText = titleVal.isEmpty ? PingNativeAppConfig.appName : titleVal
                center.requestAuthorization(options: [.alert, .badge, .sound]) { granted, error in
                    if !granted {
                        onResult(false, "", "PERMISSION_DENIED: \(error?.localizedDescription ?? "Notifications denied")")
                        return
                    }
                    if method == "schedule" {
                        let content = UNMutableNotificationContent()
                        content.title = titleText
                        content.body = bodyVal
                        content.sound = .default
                        let notifId = UUID().uuidString
                        let trigger = UNTimeIntervalNotificationTrigger(timeInterval: 0.5, repeats: false)
                        let req = UNNotificationRequest(identifier: notifId, content: content, trigger: trigger)
                        center.add(req) { addErr in
                            if let addErr = addErr {
                                onResult(false, "", "HARDWARE_ERROR: \(addErr.localizedDescription)")
                            } else {
                                onResult(true, notifId, nil)
                            }
                        }
                    } else {
                        onResult(true, "true", nil)
                    }
                }
            }
            #endif
        case "permissions":
            handlePermissions(method: method, name: arg, onResult: onResult)
        case "filePicker":
            handleFilePicker(from: view, method: method, onResult: onResult)
        case "camera":
            handleCamera(from: view, method: method, onResult: onResult)
        case "microphone", "audioRecorder":
            handleMicrophone(method: method, arg: arg, onResult: onResult)
        case "audioPlayer":
            handleAudioPlayer(method: method, arg: arg, onResult: onResult)
        case "geolocation":
            handleGeolocation(method: method, arg: arg, onResult: onResult)
        case "bluetoothLE":
            handleBluetoothLE(method: method, arg: arg, onResult: onResult)
        case "contacts":
            handleContacts(method: method, onResult: onResult)
        case "backgroundTask":
            handleBackgroundTask(method: method, taskId: arg, onResult: onResult)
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
                if let popover = shareVc.popoverPresentationController {
                    popover.sourceView = view
                    popover.sourceRect = CGRect(x: view.bounds.midX, y: view.bounds.midY, width: 1, height: 1)
                }
                vc.present(shareVc, animated: true) {
                    onResult(true, "true", nil)
                }
            } else {
                onResult(false, "false", "UNAVAILABLE: Share sheet requires an active root view controller and content")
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
            onResult(false, "", "UNSUPPORTED: Unknown \(module).\(method) on iOS")
        }
    }

    private static var bgTaskMap: [String: UIBackgroundTaskIdentifier] = [:]
    private static let mediaLock = NSLock()
    #if canImport(AVFoundation)
    private static var activeAudioPlayer: AVAudioPlayer?
    private static var activeAudioRecorder: AVAudioRecorder?
    private static var activeRecordUrl: URL?
    private static var activeRecordStart: Date?
    #endif
    private static var activeCoordinator: NSObject?

    private static func jsonString(_ obj: Any) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: obj),
              let s = String(data: data, encoding: .utf8) else { return "{}" }
        return s
    }

    private static func handlePermissions(
        method: String,
        name: String,
        onResult: @escaping (_ ok: Bool, _ valueText: String, _ errorText: String?) -> Void
    ) {
        let p = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let isRequest = (method == "request" || method == "requestPermission" || method == "requestPermissions")
        switch p {
        case "camera":
            #if canImport(AVFoundation)
            let st = AVCaptureDevice.authorizationStatus(for: .video)
            if isRequest && st == .notDetermined {
                AVCaptureDevice.requestAccess(for: .video) { granted in
                    onResult(true, granted ? "granted" : "denied", nil)
                }
                return
            }
            let txt = st == .authorized ? "granted" : (st == .notDetermined ? "prompt" : "denied")
            onResult(true, txt, nil)
            #else
            onResult(true, "unavailable", nil)
            #endif
        case "microphone", "audiorecorder":
            #if canImport(AVFoundation)
            let st = AVCaptureDevice.authorizationStatus(for: .audio)
            if isRequest && st == .notDetermined {
                AVCaptureDevice.requestAccess(for: .audio) { granted in
                    onResult(true, granted ? "granted" : "denied", nil)
                }
                return
            }
            let txt = st == .authorized ? "granted" : (st == .notDetermined ? "prompt" : "denied")
            onResult(true, txt, nil)
            #else
            onResult(true, "unavailable", nil)
            #endif
        case "location", "geolocation":
            #if canImport(CoreLocation)
            let mgr = CLLocationManager()
            let st = mgr.authorizationStatus
            if st == .authorizedWhenInUse || st == .authorizedAlways {
                onResult(true, "granted", nil)
            } else if st == .notDetermined {
                onResult(true, "prompt", nil)
            } else {
                onResult(true, "denied", nil)
            }
            #else
            onResult(true, "unavailable", nil)
            #endif
        case "contacts":
            #if canImport(Contacts)
            let st = CNContactStore.authorizationStatus(for: .contacts)
            if isRequest && st == .notDetermined {
                CNContactStore().requestAccess(for: .contacts) { granted, _ in
                    onResult(true, granted ? "granted" : "denied", nil)
                }
                return
            }
            let txt = st == .authorized ? "granted" : (st == .notDetermined ? "prompt" : "denied")
            onResult(true, txt, nil)
            #else
            onResult(true, "unavailable", nil)
            #endif
        case "bluetooth", "bluetoothle":
            #if canImport(CoreBluetooth)
            let auth = CBCentralManager.authorization
            let txt = auth == .allowedAlways ? "granted" : (auth == .notDetermined ? "prompt" : "denied")
            onResult(true, txt, nil)
            #else
            onResult(true, "unavailable", nil)
            #endif
        case "notifications", "localnotifications":
            #if canImport(UserNotifications)
            UNUserNotificationCenter.current().getNotificationSettings { s in
                switch s.authorizationStatus {
                case .authorized, .provisional, .ephemeral: onResult(true, "granted", nil)
                case .notDetermined: onResult(true, "prompt", nil)
                default: onResult(true, "denied", nil)
                }
            }
            #else
            onResult(true, "unavailable", nil)
            #endif
        default:
            onResult(true, "unavailable", nil)
        }
    }

    private static func handleFilePicker(
        from view: UIView,
        method: String,
        onResult: @escaping (_ ok: Bool, _ valueText: String, _ errorText: String?) -> Void
    ) {
        guard let vc = view.window?.rootViewController else {
            onResult(false, "", "UNAVAILABLE: Document picker requires an active view controller")
            return
        }
        let types: [UTType] = (method == "pickDirectory") ? [.folder] : [.item]
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: types, asCopy: method != "pickDirectory")
        picker.allowsMultipleSelection = (method == "pickMultiple")
        final class DocCoordinator: NSObject, UIDocumentPickerDelegate {
            let cb: (Bool, String, String?) -> Void
            init(_ cb: @escaping (Bool, String, String?) -> Void) { self.cb = cb }
            func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
                PingNativeNative.activeCoordinator = nil
                let paths = urls.map { $0.path }
                if urls.count > 1 || controller.allowsMultipleSelection {
                    cb(true, PingNativeNative.jsonString(paths), nil)
                } else {
                    cb(true, paths.first ?? "", nil)
                }
            }
            func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
                PingNativeNative.activeCoordinator = nil
                cb(false, "", "CANCELLED: File picker cancelled by user")
            }
        }
        let coord = DocCoordinator(onResult)
        activeCoordinator = coord
        picker.delegate = coord
        vc.present(picker, animated: true)
    }

    private static func handleCamera(
        from view: UIView,
        method: String,
        onResult: @escaping (_ ok: Bool, _ valueText: String, _ errorText: String?) -> Void
    ) {
        #if canImport(AVFoundation)
        if method == "hasFlash" {
            let hasFlash = AVCaptureDevice.default(for: .video)?.hasFlash ?? false
            onResult(true, hasFlash ? "true" : "false", nil)
            return
        }
        let auth = AVCaptureDevice.authorizationStatus(for: .video)
        if auth == .denied || auth == .restricted {
            onResult(false, "", "PERMISSION_DENIED: iOS Camera access denied")
            return
        }
        guard UIImagePickerController.isSourceTypeAvailable(.camera), let vc = view.window?.rootViewController else {
            onResult(false, "", "UNAVAILABLE: Hardware camera unavailable on this device or Simulator")
            return
        }
        final class CamCoord: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
            let cb: (Bool, String, String?) -> Void
            init(_ cb: @escaping (Bool, String, String?) -> Void) { self.cb = cb }
            func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
                picker.dismiss(animated: true)
                PingNativeNative.activeCoordinator = nil
                guard let img = info[.originalImage] as? UIImage, let data = img.jpegData(compressionQuality: 0.9) else {
                    cb(false, "", "HARDWARE_ERROR: Failed reading captured photo")
                    return
                }
                let out = FileManager.default.temporaryDirectory.appendingPathComponent("pingnative_cam_\(UUID().uuidString).jpg")
                do {
                    try data.write(to: out)
                    cb(true, PingNativeNative.jsonString(["uri": out.path, "width": Int(img.size.width), "height": Int(img.size.height), "format": "jpeg", "mimeType": "image/jpeg"]), nil)
                } catch {
                    cb(false, "", "HARDWARE_ERROR: \(error.localizedDescription)")
                }
            }
            func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
                picker.dismiss(animated: true)
                PingNativeNative.activeCoordinator = nil
                cb(false, "", "CANCELLED: Camera capture cancelled")
            }
        }
        let picker = UIImagePickerController()
        picker.sourceType = .camera
        let coord = CamCoord(onResult)
        activeCoordinator = coord
        picker.delegate = coord
        vc.present(picker, animated: true)
        #else
        onResult(false, "", "UNAVAILABLE: AVFoundation unavailable")
        #endif
    }

    private static func handleMicrophone(
        method: String,
        arg: String,
        onResult: @escaping (_ ok: Bool, _ valueText: String, _ errorText: String?) -> Void
    ) {
        #if canImport(AVFoundation)
        if method == "stop" {
            mediaLock.lock()
            let rec = activeAudioRecorder
            let path = activeRecordUrl?.path ?? ""
            let dur = Int((Date().timeIntervalSince(activeRecordStart ?? Date())) * 1000)
            if rec != nil {
                rec?.stop()
                activeAudioRecorder = nil
                activeRecordUrl = nil
            }
            mediaLock.unlock()
            guard rec != nil else {
                onResult(false, "", "INVALID_ARGUMENT: No active audio recording")
                return
            }
            onResult(true, jsonString(["uri": path, "durationMs": max(0, dur), "mimeType": "audio/mp4"]), nil)
            return
        }
        let auth = AVCaptureDevice.authorizationStatus(for: .audio)
        if auth == .denied || auth == .restricted {
            onResult(false, "", "PERMISSION_DENIED: iOS Microphone access denied")
            return
        }
        let startRecording = {
            do {
                try AVAudioSession.sharedInstance().setCategory(.playAndRecord, mode: .default)
                try AVAudioSession.sharedInstance().setActive(true)
                let outUrl = FileManager.default.temporaryDirectory.appendingPathComponent("pingnative_rec_\(UUID().uuidString).m4a")
                let settings: [String: Any] = [
                    AVFormatIDKey: Int(kAudioFormatMPEG4AAC),
                    AVSampleRateKey: 44100.0,
                    AVNumberOfChannelsKey: 1,
                    AVEncoderAudioQualityKey: AVAudioQuality.medium.rawValue,
                ]
                let rec = try AVAudioRecorder(url: outUrl, settings: settings)
                guard rec.prepareToRecord(), rec.record() else {
                    onResult(false, "", "HARDWARE_ERROR: Failed starting iOS microphone recording")
                    return
                }
                mediaLock.lock()
                activeAudioRecorder = rec
                activeRecordUrl = outUrl
                activeRecordStart = Date()
                mediaLock.unlock()
                onResult(true, "true", nil)
            } catch {
                onResult(false, "", "HARDWARE_ERROR: \(error.localizedDescription)")
            }
        }
        if auth == .notDetermined {
            AVCaptureDevice.requestAccess(for: .audio) { granted in
                if granted { startRecording() } else { onResult(false, "", "PERMISSION_DENIED: Microphone denied") }
            }
        } else {
            _ = arg
            startRecording()
        }
        #else
        onResult(false, "", "UNAVAILABLE: AVFoundation unavailable")
        #endif
    }

    private static func handleAudioPlayer(
        method: String,
        arg: String,
        onResult: @escaping (_ ok: Bool, _ valueText: String, _ errorText: String?) -> Void
    ) {
        #if canImport(AVFoundation)
        let result: (Bool, String, String?) = {
            mediaLock.lock()
            defer { mediaLock.unlock() }
            switch method {
            case "play":
                let path = arg.trimmingCharacters(in: .whitespacesAndNewlines)
                if path.isEmpty {
                    if let p = activeAudioPlayer { p.play(); return (true, "true", nil) }
                    return (false, "", "INVALID_ARGUMENT: Audio URI is required")
                }
                let url = path.hasPrefix("file://") ? URL(string: path) : URL(fileURLWithPath: path)
                guard let u = url, FileManager.default.fileExists(atPath: u.path) else {
                    return (false, "", "INVALID_ARGUMENT: Audio file not found at \(path)")
                }
                do {
                    let p = try AVAudioPlayer(contentsOf: u)
                    guard p.prepareToPlay(), p.play() else {
                        return (false, "", "HARDWARE_ERROR: Failed starting playback")
                    }
                    activeAudioPlayer = p
                    return (true, "true", nil)
                } catch {
                    return (false, "", "HARDWARE_ERROR: \(error.localizedDescription)")
                }
            case "pause":
                activeAudioPlayer?.pause()
                return (true, "true", nil)
            case "stop":
                activeAudioPlayer?.stop()
                activeAudioPlayer = nil
                return (true, "true", nil)
            case "seek":
                activeAudioPlayer?.currentTime = max(0.0, Double(arg.trimmingCharacters(in: .whitespacesAndNewlines)) ?? 0.0)
                return (true, "true", nil)
            case "setVolume":
                let vol = Float(Double(arg.trimmingCharacters(in: .whitespacesAndNewlines)) ?? 1.0)
                activeAudioPlayer?.volume = min(1.0, max(0.0, vol))
                return (true, "true", nil)
            default:
                return (false, "", "UNSUPPORTED: Unknown audioPlayer.\(method)")
            }
        }()
        onResult(result.0, result.1, result.2)
        #else
        onResult(false, "", "UNAVAILABLE: AVFoundation unavailable")
        #endif
    }

    private static func handleGeolocation(
        method: String,
        arg: String,
        onResult: @escaping (_ ok: Bool, _ valueText: String, _ errorText: String?) -> Void
    ) {
        #if canImport(CoreLocation)
        guard method == "getCurrentPosition" else {
            onResult(false, "", "UNSUPPORTED: geolocation.\(method)")
            return
        }
        final class LocCoord: NSObject, CLLocationManagerDelegate {
            let mgr = CLLocationManager()
            let cb: (Bool, String, String?) -> Void
            var done = false
            init(_ cb: @escaping (Bool, String, String?) -> Void) { self.cb = cb }
            func finish(_ ok: Bool, _ val: String, _ err: String?) {
                guard !done else { return }
                done = true
                mgr.stopUpdatingLocation()
                PingNativeNative.activeCoordinator = nil
                cb(ok, val, err)
            }
            func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
                guard let loc = locations.last else { return }
                finish(true, PingNativeNative.jsonString([
                    "latitude": loc.coordinate.latitude,
                    "longitude": loc.coordinate.longitude,
                    "accuracy": loc.horizontalAccuracy,
                    "altitude": loc.altitude,
                    "timestamp": Int(loc.timestamp.timeIntervalSince1970 * 1000)
                ]), nil)
            }
            func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
                finish(false, "", "HARDWARE_ERROR: \(error.localizedDescription)")
            }
            func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
                let st = manager.authorizationStatus
                if st == .denied || st == .restricted {
                    finish(false, "", "PERMISSION_DENIED: iOS Location access denied")
                } else if st == .authorizedWhenInUse || st == .authorizedAlways {
                    manager.requestLocation()
                }
            }
        }
        _ = arg
        let coord = LocCoord(onResult)
        let st = coord.mgr.authorizationStatus
        if st == .denied || st == .restricted {
            onResult(false, "", "PERMISSION_DENIED: iOS Location access denied")
            return
        }
        activeCoordinator = coord
        coord.mgr.delegate = coord
        coord.mgr.desiredAccuracy = kCLLocationAccuracyHundredMeters
        if st == .notDetermined {
            coord.mgr.requestWhenInUseAuthorization()
        } else {
            coord.mgr.requestLocation()
        }
        #else
        onResult(false, "", "UNAVAILABLE: CoreLocation unavailable")
        #endif
    }

    private static func handleBluetoothLE(
        method: String,
        arg: String,
        onResult: @escaping (_ ok: Bool, _ valueText: String, _ errorText: String?) -> Void
    ) {
        #if canImport(CoreBluetooth)
        let auth = CBCentralManager.authorization
        if auth == .denied || auth == .restricted {
            onResult(false, "", "PERMISSION_DENIED: iOS Bluetooth access denied")
            return
        }
        final class BleCoord: NSObject, CBCentralManagerDelegate {
            var central: CBCentralManager?
            var found: [[String: Any]] = []
            var done = false
            let method: String
            let cb: (Bool, String, String?) -> Void
            init(method: String, cb: @escaping (Bool, String, String?) -> Void) {
                self.method = method
                self.cb = cb
            }
            func centralManagerDidUpdateState(_ central: CBCentralManager) {
                guard !done else { return }
                if method == "isEnabled" {
                    done = true
                    PingNativeNative.activeCoordinator = nil
                    cb(true, central.state == .poweredOn ? "true" : "false", nil)
                    return
                }
                switch central.state {
                case .poweredOn:
                    central.scanForPeripherals(withServices: nil, options: nil)
                    DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in
                        guard let self = self, !self.done else { return }
                        self.done = true
                        central.stopScan()
                        PingNativeNative.activeCoordinator = nil
                        self.cb(true, PingNativeNative.jsonString(self.found), nil)
                    }
                case .unsupported:
                    done = true
                    PingNativeNative.activeCoordinator = nil
                    cb(false, "", "UNAVAILABLE: Bluetooth LE hardware unsupported on this device or Simulator")
                case .unauthorized:
                    done = true
                    PingNativeNative.activeCoordinator = nil
                    cb(false, "", "PERMISSION_DENIED: CoreBluetooth unauthorized")
                case .poweredOff:
                    done = true
                    PingNativeNative.activeCoordinator = nil
                    cb(false, "", "UNAVAILABLE: Bluetooth is powered off")
                default:
                    break
                }
            }
            func centralManager(_ central: CBCentralManager, didDiscover peripheral: CBPeripheral, advertisementData: [String: Any], rssi RSSI: NSNumber) {
                let id = peripheral.identifier.uuidString
                if !found.contains(where: { ($0["id"] as? String) == id }) {
                    found.append(["id": id, "name": peripheral.name ?? "Unknown BLE Device", "rssi": RSSI, "connected": false])
                }
            }
        }
        _ = arg
        let coord = BleCoord(method: method, cb: onResult)
        activeCoordinator = coord
        coord.central = CBCentralManager(delegate: coord, queue: nil, options: [CBCentralManagerOptionShowPowerAlertKey: false])
        #else
        onResult(false, "", "UNAVAILABLE: CoreBluetooth unavailable")
        #endif
    }

    private static func handleContacts(
        method: String,
        onResult: @escaping (_ ok: Bool, _ valueText: String, _ errorText: String?) -> Void
    ) {
        #if canImport(Contacts)
        guard method == "getAll" else {
            onResult(false, "", "UNSUPPORTED: contacts.\(method)")
            return
        }
        let store = CNContactStore()
        let st = CNContactStore.authorizationStatus(for: .contacts)
        if st == .denied || st == .restricted {
            onResult(false, "", "PERMISSION_DENIED: iOS Contacts access denied")
            return
        }
        let fetchNow = {
            let keys: [CNKeyDescriptor] = [CNContactIdentifierKey as CNKeyDescriptor, CNContactGivenNameKey as CNKeyDescriptor, CNContactFamilyNameKey as CNKeyDescriptor, CNContactPhoneNumbersKey as CNKeyDescriptor, CNContactEmailAddressesKey as CNKeyDescriptor]
            let req = CNContactFetchRequest(keysToFetch: keys)
            var items: [[String: Any]] = []
            do {
                try store.enumerateContacts(with: req) { c, stop in
                    let full = "\(c.givenName) \(c.familyName)".trimmingCharacters(in: .whitespaces)
                    items.append([
                        "id": c.identifier,
                        "name": full.isEmpty ? "Contact" : full,
                        "phones": c.phoneNumbers.map { $0.value.stringValue },
                        "emails": c.emailAddresses.map { $0.value as String }
                    ])
                    if items.count >= 200 { stop.pointee = true }
                }
                onResult(true, jsonString(items), nil)
            } catch {
                onResult(false, "", "HARDWARE_ERROR: \(error.localizedDescription)")
            }
        }
        if st == .notDetermined {
            store.requestAccess(for: .contacts) { granted, err in
                if granted { fetchNow() } else { onResult(false, "", "PERMISSION_DENIED: \(err?.localizedDescription ?? "Contacts denied")") }
            }
        } else {
            fetchNow()
        }
        #else
        onResult(false, "", "UNAVAILABLE: Contacts framework unavailable")
        #endif
    }

    private static func handleBackgroundTask(
        method: String,
        taskId: String,
        onResult: @escaping (_ ok: Bool, _ valueText: String, _ errorText: String?) -> Void
    ) {
        let tid = taskId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !tid.isEmpty else {
            onResult(false, "false", "INVALID_ARGUMENT: Background task ID required")
            return
        }
        if method == "register" {
            var token: UIBackgroundTaskIdentifier = .invalid
            token = UIApplication.shared.beginBackgroundTask(withName: tid) {
                UIApplication.shared.endBackgroundTask(token)
                bgTaskMap.removeValue(forKey: tid)
            }
            bgTaskMap[tid] = token
            onResult(true, "true", nil)
        } else {
            if let tok = bgTaskMap.removeValue(forKey: tid) {
                UIApplication.shared.endBackgroundTask(tok)
            }
            onResult(true, "true", nil)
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

    private static func handleWebView(
        method: String,
        arg: String,
        onResult: @escaping (Bool, String, String?) -> Void
    ) {
        guard method == "openCheckoutModal" else {
            onResult(false, "", "UNSUPPORTED: Unknown webview.\(method)")
            return
        }
        #if canImport(WebKit)
        guard let data = arg.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let html = obj["html"] as? String, !html.isEmpty else {
            onResult(false, "", "INVALID_ARGUMENT: Invalid checkout modal payload")
            return
        }
        let modalTitle = obj["title"] as? String ?? "Checkout"
        DispatchQueue.main.async {
            guard let presenter = topViewController() else {
                onResult(false, "", "UNAVAILABLE: No active UIViewController for WKWebView checkout")
                return
            }
            let vc = PnCheckoutWebViewController(html: html, titleText: modalTitle, onDone: onResult)
            let nav = UINavigationController(rootViewController: vc)
            nav.modalPresentationStyle = .pageSheet
            nav.presentationController?.delegate = vc
            presenter.present(nav, animated: true)
        }
        #else
        onResult(false, "", "UNAVAILABLE: WebKit unavailable on this iOS SDK")
        #endif
    }
}

#if canImport(WebKit)
private final class PnCheckoutWebViewController: UIViewController, WKScriptMessageHandler, UIAdaptivePresentationControllerDelegate {
    private let htmlContent: String
    private let modalTitle: String
    private let onDone: (Bool, String, String?) -> Void
    private var completed = false
    private var webView: WKWebView?

    init(html: String, titleText: String, onDone: @escaping (Bool, String, String?) -> Void) {
        self.htmlContent = html
        self.modalTitle = titleText
        self.onDone = onDone
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = modalTitle
        view.backgroundColor = .white
        navigationItem.rightBarButtonItem = UIBarButtonItem(
            barButtonSystemItem: .cancel,
            target: self,
            action: #selector(handleCancel)
        )

        let config = WKWebViewConfiguration()
        config.userContentController.add(self, name: "pnCheckout")
        config.preferences.javaScriptCanOpenWindowsAutomatically = true

        let wv = WKWebView(frame: view.bounds, configuration: config)
        wv.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(wv)
        self.webView = wv
        wv.loadHTMLString(htmlContent, baseURL: URL(string: "http://127.0.0.1/"))
    }

    @objc private func handleCancel() {
        finish(payload: #"{"kind":"dismiss"}"#, dismissModal: true)
    }

    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        finish(payload: #"{"kind":"dismiss"}"#, dismissModal: false)
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        let payload = message.body as? String ?? #"{"kind":"dismiss"}"#
        finish(payload: payload, dismissModal: true)
    }

    private func finish(payload: String, dismissModal: Bool) {
        guard !completed else { return }
        completed = true
        webView?.configuration.userContentController.removeScriptMessageHandler(forName: "pnCheckout")
        if dismissModal {
            dismiss(animated: true) { [onDone] in
                onDone(true, payload, nil)
            }
        } else {
            onDone(true, payload, nil)
        }
    }
}
#endif
#endif
