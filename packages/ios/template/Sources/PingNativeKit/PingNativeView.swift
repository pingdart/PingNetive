#if canImport(UIKit)
import UIKit
#if canImport(CoreText)
import CoreText
#endif
import PingNativeBridge

/// Native iOS view backed directly by the AOT-compiled Rust PingEngine (no WKWebView, no JS engine).
public final class PingNativeView: UIView, UIKeyInput {
    private static let fontsRegistered: Void = {
        #if canImport(CoreText)
        let files = PingNativeAppConfig.customFontFiles
        if !files.isEmpty {
            for file in files {
                let ns = file as NSString
                let base = ns.deletingPathExtension
                let ext = ns.pathExtension
                let url =
                    Bundle.main.url(forResource: base, withExtension: ext, subdirectory: "Fonts")
                    ?? Bundle.main.url(forResource: base, withExtension: ext)
                if let fontUrl = url {
                    CTFontManagerRegisterFontsForURL(fontUrl as CFURL, .process, nil)
                }
            }
        }
        #endif
    }()

    private var engineHandle: OpaquePointer?

    public var safeAreaTop: Bool = PingNativeAppConfig.safeAreaTop {
        didSet { setNeedsLayout(); setNeedsDisplay() }
    }

    public var safeAreaBottom: Bool = PingNativeAppConfig.safeAreaBottom {
        didSet { setNeedsLayout(); setNeedsDisplay() }
    }

    public var topSafeAreaColor: UIColor = PingNativeView.colorFromHex(PingNativeAppConfig.safeAreaBackgroundColor) ?? .white {
        didSet { setNeedsDisplay() }
    }

    public var bottomSafeAreaColor: UIColor = PingNativeView.colorFromHex(PingNativeAppConfig.safeAreaBottomBackgroundColor) ?? .white {
        didSet { setNeedsDisplay() }
    }

    public var safeAreaIconStyle: String = PingNativeAppConfig.safeAreaIconStyle

    public var preferredStatusBarStyle: UIStatusBarStyle {
        switch safeAreaIconStyle.lowercased() {
        case "light":
            return .lightContent
        case "dark":
            return .darkContent
        default:
            var r: CGFloat = 1, g: CGFloat = 1, b: CGFloat = 1, a: CGFloat = 1
            topSafeAreaColor.getRed(&r, green: &g, blue: &b, alpha: &a)
            let lum = 0.299 * r + 0.587 * g + 0.114 * b
            return lum >= 0.5 ? .darkContent : .lightContent
        }
    }

    private static func colorFromHex(_ hex: String) -> UIColor? {
        let cleaned = hex.trimmingCharacters(in: CharacterSet.alphanumerics.inverted)
        var rgb: UInt64 = 0
        guard cleaned.count == 6, Scanner(string: cleaned).scanHexInt64(&rgb) else { return nil }
        return UIColor(
            red: CGFloat((rgb >> 16) & 0xFF) / 255.0,
            green: CGFloat((rgb >> 8) & 0xFF) / 255.0,
            blue: CGFloat(rgb & 0xFF) / 255.0,
            alpha: 1.0
        )
    }

    private func activeInsets() -> UIEdgeInsets {
        let raw = safeAreaInsets
        return UIEdgeInsets(
            top: safeAreaTop ? raw.top : 0,
            left: raw.left,
            bottom: safeAreaBottom ? raw.bottom : 0,
            right: raw.right
        )
    }

    public override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        setNeedsLayout()
        setNeedsDisplay()
    }

    public override func layoutSubviews() {
        super.layoutSubviews()
        let insets = activeInsets()
        let w = Float(max(1, bounds.width - insets.left - insets.right))
        let h = Float(max(1, bounds.height - insets.top - insets.bottom))
        guard w > 0, h > 0 else { return }

        if engineHandle == nil {
            engineHandle = pingnative_create_app(w, h)
            #if targetEnvironment(simulator)
            let isSim = true
            #else
            let isSim = false
            #endif
            let dev = UIDevice.current
            pingnative_engine_set_device_info(
                engineHandle,
                dev.systemVersion,
                dev.model,
                "Apple",
                dev.systemVersion,
                isSim,
                dev.userInterfaceIdiom == .pad
            )
            if let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first {
                let storageDir = appSupport.appendingPathComponent("PingNative", isDirectory: true)
                try? FileManager.default.createDirectory(at: storageDir, withIntermediateDirectories: true)
                pingnative_engine_set_storage_dir(engineHandle, storageDir.path)
            }
            let tele = PingNativeNative.telemetry()
            pingnative_engine_set_native_telemetry(
                engineHandle,
                tele.batteryLevel,
                tele.batteryCharging,
                tele.networkConnected,
                tele.networkType,
                tele.clipboardText
            )
        } else {
            pingnative_engine_resize(engineHandle, w, h)
        }
        syncSystemBarFromEngine()
        setNeedsDisplay()
    }

    private func syncSystemBarFromEngine() {
        guard let handle = engineHandle else { return }
        let bar = pingnative_engine_system_bar(handle)
        let newTop = bar.top_enabled == -1 ? PingNativeAppConfig.safeAreaTop : (bar.top_enabled != 0)
        let newBottom = bar.bottom_enabled == -1 ? PingNativeAppConfig.safeAreaBottom : (bar.bottom_enabled != 0)
        if newTop != safeAreaTop { safeAreaTop = newTop }
        if newBottom != safeAreaBottom { safeAreaBottom = newBottom }
        if bar.has_top_bg != 0 {
            topSafeAreaColor = PingNativeView.colorFromArgb(bar.top_bg_argb)
        }
        if bar.has_bottom_bg != 0 {
            bottomSafeAreaColor = PingNativeView.colorFromArgb(bar.bottom_bg_argb)
        }
        switch bar.icon_style {
        case 1: safeAreaIconStyle = "dark"
        case 2: safeAreaIconStyle = "light"
        case 3: safeAreaIconStyle = "auto"
        default: break
        }
    }

    private static func colorFromArgb(_ argb: UInt32) -> UIColor {
        let a = CGFloat((argb >> 24) & 0xFF) / 255.0
        let r = CGFloat((argb >> 16) & 0xFF) / 255.0
        let g = CGFloat((argb >> 8) & 0xFF) / 255.0
        let b = CGFloat(argb & 0xFF) / 255.0
        return UIColor(red: r, green: g, blue: b, alpha: a)
    }

    public override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let touch = touches.first, let handle = engineHandle else { return }
        let insets = activeInsets()
        let pt = touch.location(in: self)
        let logicalX = Float(pt.x - insets.left)
        let logicalY = Float(pt.y - insets.top)
        if pingnative_engine_touch_down(handle, logicalX, logicalY) {
            let count = pingnative_engine_native_call_count(handle)
            for idx in 0..<count {
                let reqId = pingnative_engine_native_call_id(handle, idx)
                if let mPtr = pingnative_engine_native_call_module(handle, idx),
                   let fnPtr = pingnative_engine_native_call_method(handle, idx) {
                    let modName = String(cString: mPtr)
                    let fnName = String(cString: fnPtr)
                    let arg = pingnative_engine_native_call_arg(handle, idx).map { String(cString: $0) } ?? ""
                    PingNativeNative.dispatch(from: self, module: modName, method: fnName, arg: arg) { ok, valueText, errorText in
                        if reqId > 0 {
                            DispatchQueue.main.async { [weak self] in
                                guard let self = self, let h = self.engineHandle else { return }
                                let changed: Bool
                                if let err = errorText {
                                    changed = pingnative_engine_resolve_native_call(h, reqId, ok, valueText, err)
                                } else {
                                    changed = pingnative_engine_resolve_native_call(h, reqId, ok, valueText, nil)
                                }
                                if changed {
                                    self.syncSystemBarFromEngine()
                                    self.setNeedsDisplay()
                                }
                            }
                        }
                    }
                }
            }
            syncSystemBarFromEngine()
            if pingnative_engine_has_focused_input(handle) {
                becomeFirstResponder()
            } else if isFirstResponder {
                resignFirstResponder()
            }
            setNeedsDisplay()
        }
    }

    public override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let touch = touches.first, let handle = engineHandle else { return }
        let dy = Float(touch.previousLocation(in: self).y - touch.location(in: self).y)
        if abs(dy) > 0.5 && pingnative_engine_scroll_by(handle, dy) {
            setNeedsDisplay()
        }
    }

    public override var canBecomeFirstResponder: Bool { true }

    public var hasText: Bool {
        guard let handle = engineHandle else { return false }
        return pingnative_engine_has_focused_input(handle)
    }

    public func insertText(_ text: String) {
        guard let handle = engineHandle else { return }
        if text == "\n" {
            if pingnative_engine_key_down(handle, "Enter") {
                syncSystemBarFromEngine()
                setNeedsDisplay()
            }
            return
        }
        if pingnative_engine_text_input(handle, text) {
            setNeedsDisplay()
        }
    }

    public override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let touch = touches.first, let handle = engineHandle else { return }
        let dy = Float(touch.previousLocation(in: self).y - touch.location(in: self).y)
        if abs(dy) > 0.5 && pingnative_engine_scroll_by(handle, dy) {
            setNeedsDisplay()
        }
    }

    public func deleteBackward() {
        guard let handle = engineHandle else { return }
        if pingnative_engine_key_down(handle, "Backspace") {
            setNeedsDisplay()
        }
    }

    public override func draw(_ rect: CGRect) {
        _ = PingNativeView.fontsRegistered
        guard let ctx = UIGraphicsGetCurrentContext(), let handle = engineHandle else { return }
        UIColor.white.setFill()
        UIRectFill(bounds)

        let insets = activeInsets()
        if insets.top > 0 {
            topSafeAreaColor.setFill()
            UIRectFill(CGRect(x: 0, y: 0, width: bounds.width, height: insets.top))
        }
        if insets.bottom > 0 {
            bottomSafeAreaColor.setFill()
            UIRectFill(CGRect(x: 0, y: bounds.height - insets.bottom, width: bounds.width, height: insets.bottom))
        }

        ctx.saveGState()
        ctx.translateBy(x: insets.left, y: insets.top)

        let count = pingnative_engine_command_count(handle)
        var clipDepth = 0
        for idx in 0..<count {
            guard let cmdPtr = pingnative_engine_command_at(handle, idx) else { continue }
            let cmd = cmdPtr.pointee
            let uiColor = UIColor(
                red: CGFloat(cmd.color.r) / 255.0,
                green: CGFloat(cmd.color.g) / 255.0,
                blue: CGFloat(cmd.color.b) / 255.0,
                alpha: CGFloat(cmd.color.a) / 255.0
            )
            switch cmd.kind {
            case PING_CMD_FILL_RECT:
                let w = CGFloat(cmd.width)
                let h = CGFloat(cmd.height)
                let effR = min(CGFloat(cmd.border_radius), min(w * 0.5, h * 0.5))
                let box = CGRect(x: CGFloat(cmd.x), y: CGFloat(cmd.y), width: w, height: h)
                let path = UIBezierPath(roundedRect: box, cornerRadius: max(0, effR))
                uiColor.setFill()
                path.fill()
            case PING_CMD_STROKE_RECT:
                let w = CGFloat(cmd.width)
                let h = CGFloat(cmd.height)
                let effR = min(CGFloat(cmd.border_radius), min(w * 0.5, h * 0.5))
                let box = CGRect(x: CGFloat(cmd.x), y: CGFloat(cmd.y), width: w, height: h)
                let path = UIBezierPath(roundedRect: box, cornerRadius: max(0, effR))
                path.lineWidth = CGFloat(cmd.stroke_width)
                uiColor.setStroke()
                path.stroke()
            case PING_CMD_DRAW_TEXT:
                if let cStr = cmd.text {
                    let str = String(cString: cStr) as NSString
                    let sizePt = CGFloat(cmd.font_size)
                    let isBold = cmd.bold != 0
                    let requestedFamily = cmd.font_family.map { String(cString: $0) } ?? ""
                    let weight: UIFont.Weight = isBold ? .bold : .regular
                    let font: UIFont = {
                        switch requestedFamily {
                        case "sans":
                            return UIFont.systemFont(ofSize: sizePt, weight: weight)
                        case "serif":
                            if let desc = UIFontDescriptor.preferredFontDescriptor(withTextStyle: .body).withDesign(.serif) {
                                return UIFont(descriptor: desc, size: sizePt)
                            }
                            return UIFont(name: isBold ? "Georgia-Bold" : "Georgia", size: sizePt)
                                ?? UIFont.systemFont(ofSize: sizePt, weight: weight)
                        case "mono":
                            return UIFont.monospacedSystemFont(ofSize: sizePt, weight: weight)
                        case "", "default", "custom", "display":
                            if isBold && !PingNativeAppConfig.fontBoldName.isEmpty,
                               let custom = UIFont(name: PingNativeAppConfig.fontBoldName, size: sizePt) {
                                return custom
                            }
                            if !PingNativeAppConfig.fontRegularName.isEmpty,
                               let custom = UIFont(name: PingNativeAppConfig.fontRegularName, size: sizePt) {
                                return custom
                            }
                            return UIFont.systemFont(ofSize: sizePt, weight: weight)
                        default:
                            if let custom = UIFont(name: requestedFamily, size: sizePt) {
                                return custom
                            }
                            let needle = requestedFamily.lowercased().replacingOccurrences(of: "-", with: "").replacingOccurrences(of: "_", with: "").replacingOccurrences(of: " ", with: "")
                            let regNorm = PingNativeAppConfig.fontRegularName.lowercased().replacingOccurrences(of: "-", with: "").replacingOccurrences(of: "_", with: "").replacingOccurrences(of: " ", with: "")
                            if !needle.isEmpty && regNorm.contains(needle) {
                                if isBold && !PingNativeAppConfig.fontBoldName.isEmpty,
                                   let custom = UIFont(name: PingNativeAppConfig.fontBoldName, size: sizePt) {
                                    return custom
                                }
                                if !PingNativeAppConfig.fontRegularName.isEmpty,
                                   let custom = UIFont(name: PingNativeAppConfig.fontRegularName, size: sizePt) {
                                    return custom
                                }
                            }
                            return UIFont.systemFont(ofSize: sizePt, weight: weight)
                        }
                    }()
                    let attrs: [NSAttributedString.Key: Any] = [
                        .font: font,
                        .foregroundColor: uiColor,
                    ]
                    let size = str.size(withAttributes: attrs)
                    let drawX = (cmd.center_x != 0 && cmd.box_width > 0)
                        ? CGFloat(cmd.box_x) + (CGFloat(cmd.box_width) - size.width) * 0.5
                        : CGFloat(cmd.x)
                    let drawY = (cmd.center_y != 0 && cmd.box_height > 0)
                        ? CGFloat(cmd.box_y) + (CGFloat(cmd.box_height) - size.height) * 0.5
                        : CGFloat(cmd.y)
                    str.draw(at: CGPoint(x: drawX, y: drawY), withAttributes: attrs)
                }
            case PING_CMD_PUSH_CLIP:
                ctx.saveGState()
                ctx.clip(to: CGRect(x: CGFloat(cmd.x), y: CGFloat(cmd.y), width: CGFloat(cmd.width), height: CGFloat(cmd.height)))
                clipDepth += 1
            case PING_CMD_POP_CLIP:
                if clipDepth > 0 {
                    ctx.restoreGState()
                    clipDepth -= 1
                }
            default:
                break
            }
        }
        while clipDepth > 0 {
            ctx.restoreGState()
            clipDepth -= 1
        }
        ctx.restoreGState()
    }

    deinit {
        if let handle = engineHandle {
            pingnative_engine_destroy(handle)
        }
    }
}
#endif
