import XCTest
import UIKit
import PingNativeBridge
@testable import PingNative

final class PingNativeIosTests: XCTestCase {
    func testAotEngineLifecycleAndDrawCommands() {
        guard let handle = pingnative_create_app(390, 844) else {
            XCTFail("pingnative_create_app returned nil")
            return
        }
        defer { pingnative_engine_destroy(handle) }

        let count = pingnative_engine_command_count(handle)
        XCTAssertGreaterThan(count, 0)

        var sawCounterZero = false
        var incrementCenter: (Float, Float)?
        for idx in 0..<count {
            guard let ptr = pingnative_engine_command_at(handle, idx) else { continue }
            let cmd = ptr.pointee
            if cmd.kind == PING_CMD_DRAW_TEXT, let cStr = cmd.text {
                let text = String(cString: cStr)
                if text == "Counter: 0" { sawCounterZero = true }
                if text == "Increment" {
                    let cx = (cmd.box_width > 0 ? cmd.box_x + cmd.box_width * 0.5 : cmd.x)
                    let cy = (cmd.box_height > 0 ? cmd.box_y + cmd.box_height * 0.5 : cmd.y)
                    incrementCenter = (cx, cy)
                }
            }
        }
        XCTAssertTrue(sawCounterZero)
        guard let inc = incrementCenter else {
            XCTFail("Increment button not found in draw commands")
            return
        }
        XCTAssertTrue(pingnative_engine_touch_down(handle, inc.0, inc.1))
        let countAfter = pingnative_engine_command_count(handle)
        var sawCounterOne = false
        for idx in 0..<countAfter {
            if let ptr = pingnative_engine_command_at(handle, idx),
               ptr.pointee.kind == PING_CMD_DRAW_TEXT,
               let cStr = ptr.pointee.text,
               String(cString: cStr) == "Counter: 1" {
                sawCounterOne = true
            }
        }
        XCTAssertTrue(sawCounterOne)
    }

    func testPingNativeViewRendersTeluguEmojiImeRoutingImagesAndSvg() {
        let view = PingNativeView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
        view.layoutSubviews()

        // Render a live UIKit/CoreGraphics frame via UIGraphicsImageRenderer
        let renderer = UIGraphicsImageRenderer(size: view.bounds.size)
        let img = renderer.image { _ in
            view.draw(view.bounds)
        }
        XCTAssertGreaterThan(img.size.width, 0)

        // Open mobile Menu drawer and navigate to Customers
        let cmds0 = view.engineCommandSnapshotForTesting()
        if let menuBtn = cmds0.first(where: { $0.kind == PING_CMD_DRAW_TEXT && $0.text == "Menu" }) {
            XCTAssertTrue(view.dispatchTapForTesting(x: menuBtn.x + menuBtn.w * 0.5, y: menuBtn.y + menuBtn.h * 0.5))
        }
        let cmdsMenu = view.engineCommandSnapshotForTesting()
        guard let custBtn = cmdsMenu.first(where: { $0.kind == PING_CMD_DRAW_TEXT && $0.text == "Customers" }) else {
            XCTFail("Customers navigation button not found")
            return
        }
        XCTAssertTrue(view.dispatchTapForTesting(x: custBtn.x + custBtn.w * 0.5, y: custBtn.y + custBtn.h * 0.5))

        let cmdsCust = view.engineCommandSnapshotForTesting()
        XCTAssertTrue(cmdsCust.contains(where: { $0.kind == PING_CMD_DRAW_IMAGE && $0.text.contains("pingnative-badge.png") }))
        XCTAssertTrue(cmdsCust.contains(where: { $0.kind == PING_CMD_DRAW_SVG }))

        // Focus search input and verify Telugu + Emoji IME & grapheme-cluster deletion
        guard let searchBox = cmdsCust.first(where: { $0.kind == PING_CMD_DRAW_TEXT && $0.text.contains("Search name") }) else {
            XCTFail("Search input not found")
            return
        }
        XCTAssertTrue(view.dispatchTapForTesting(x: searchBox.x + searchBox.w * 0.5, y: searchBox.y + searchBox.h * 0.5))
        view.insertText("హైదరాబాద్ 🚀🇮🇳")
        let cmdsTyped = view.engineCommandSnapshotForTesting()
        XCTAssertTrue(cmdsTyped.contains(where: { $0.kind == PING_CMD_DRAW_TEXT && $0.text.contains("హైదరాబాద్ 🚀🇮🇳") }))
        view.deleteBackward()
        let cmdsDeleted = view.engineCommandSnapshotForTesting()
        XCTAssertTrue(cmdsDeleted.contains(where: { $0.kind == PING_CMD_DRAW_TEXT && $0.text.contains("హైదరాబాద్ 🚀") }))
        XCTAssertFalse(cmdsDeleted.contains(where: { $0.kind == PING_CMD_DRAW_TEXT && $0.text.contains("🇮🇳") }))

        // Clear input and verify dynamic route /customers/cust_01 + Back
        for _ in 0..<15 { view.deleteBackward() }
        let cmdsRestored = view.engineCommandSnapshotForTesting()
        guard let viewProf = cmdsRestored.first(where: { $0.kind == PING_CMD_DRAW_TEXT && $0.text == "View Profile" }) else {
            XCTFail("View Profile button not found")
            return
        }
        XCTAssertTrue(view.dispatchTapForTesting(x: viewProf.x + viewProf.w * 0.5, y: viewProf.y + viewProf.h * 0.5))
        let cmdsDetail = view.engineCommandSnapshotForTesting()
        XCTAssertTrue(cmdsDetail.contains(where: { $0.kind == PING_CMD_DRAW_TEXT && $0.text.contains("cust_01") }))
        guard let backBtn = cmdsDetail.first(where: { $0.kind == PING_CMD_DRAW_TEXT && $0.text == "Back" }) else {
            XCTFail("Back button not found")
            return
        }
        XCTAssertTrue(view.dispatchTapForTesting(x: backBtn.x + backBtn.w * 0.5, y: backBtn.y + backBtn.h * 0.5))
        XCTAssertTrue(view.engineCommandSnapshotForTesting().contains(where: { $0.kind == PING_CMD_DRAW_TEXT && $0.text.contains("Customer CRM") }))
    }

    func testKeychainSecureStorageSealsUnsealsAndRemoves() {
        let view = PingNativeView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
        let payload = "{\"key\":\"ios_test_tok\",\"value\":\"pn_tok|alpha|β🚀\",\"args\":[\"ios_test_tok\",\"pn_tok|alpha|β🚀\"]}"

        let setExp = expectation(description: "Keychain set")
        PingNativeNative.dispatch(from: view, module: "secureStorage", method: "set", arg: payload) { ok, val, err in
            XCTAssertTrue(ok, "Keychain set failed: \(err ?? "")")
            XCTAssertEqual(val, "true")
            setExp.fulfill()
        }
        waitForExpectations(timeout: 5.0)

        let getExp = expectation(description: "Keychain get")
        PingNativeNative.dispatch(from: view, module: "secureStorage", method: "get", arg: "ios_test_tok") { ok, val, err in
            XCTAssertTrue(ok, "Keychain get failed: \(err ?? "")")
            XCTAssertEqual(val, "pn_tok|alpha|β🚀")
            getExp.fulfill()
        }
        waitForExpectations(timeout: 5.0)

        let remExp = expectation(description: "Keychain remove")
        PingNativeNative.dispatch(from: view, module: "secureStorage", method: "remove", arg: "ios_test_tok") { ok, _, _ in
            XCTAssertTrue(ok)
            remExp.fulfill()
        }
        waitForExpectations(timeout: 5.0)
    }

    func testAsyncFetchInvalidHostAndSafeArea() {
        let view = PingNativeView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
        XCTAssertTrue(view.safeAreaTop)
        XCTAssertTrue(view.safeAreaBottom)
        view.safeAreaTop = false
        XCTAssertFalse(view.safeAreaTop)

        let errExp = expectation(description: "Invalid host returns structured error")
        PingNativeNative.dispatch(from: view, module: "fetch", method: "get", arg: "http://127.0.0.1:1/unreachable") { ok, _, err in
            XCTAssertFalse(ok)
            XCTAssertNotNil(err)
            XCTAssertFalse((err ?? "").isEmpty)
            errExp.fulfill()
        }
        waitForExpectations(timeout: 5.0)
    }

    func testLiveHttpsUrlSessionPost() throws {
        let view = PingNativeView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
        let exp = expectation(description: "Live HTTPS POST")
        var succeeded = false
        var bodyText = ""
        let spec = "{\"url\":\"https://httpbin.org/post\",\"method\":\"POST\",\"headers\":{\"X-PingNative-Client\":\"ios-aot\"},\"body\":\"{\\\"ok\\\":true}\",\"timeoutMs\":8000}"
        PingNativeNative.dispatch(from: view, module: "fetch", method: "request", arg: spec) { ok, val, _ in
            succeeded = ok
            bodyText = val
            exp.fulfill()
        }
        waitForExpectations(timeout: 12.0)
        try XCTSkipUnless(succeeded, "External https://httpbin.org/post unreachable in current network")
        XCTAssertTrue(bodyText.contains("ios-aot"))
    }

    func testP0P1HardwareDispatchAndSafeFailurePaths() {
        let view = PingNativeView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))

        let bioExp = expectation(description: "Biometry type query")
        PingNativeNative.dispatch(from: view, module: "biometrics", method: "getBiometryType", arg: "") { ok, val, _ in
            XCTAssertTrue(ok)
            XCTAssertTrue(["faceID", "touchID", "none"].contains(val))
            bioExp.fulfill()
        }
        waitForExpectations(timeout: 3.0)

        let audioErrExp = expectation(description: "Missing audio file fails cleanly")
        PingNativeNative.dispatch(from: view, module: "audioPlayer", method: "play", arg: "/tmp/nonexistent_pingnative_audio_98765.m4a") { ok, _, err in
            XCTAssertFalse(ok)
            XCTAssertTrue((err ?? "").hasPrefix("INVALID_ARGUMENT:"))
            audioErrExp.fulfill()
        }
        waitForExpectations(timeout: 3.0)

        // Real AVAudioPlayer lifecycle against a valid PCM WAV buffer in Simulator:
        let wavUrl = FileManager.default.temporaryDirectory.appendingPathComponent("pingnative_ios_test_\(UUID().uuidString).wav")
        var wavData = Data()
        func appendLE32(_ v: UInt32) { var le = v.littleEndian; wavData.append(Data(bytes: &le, count: 4)) }
        func appendLE16(_ v: UInt16) { var le = v.littleEndian; wavData.append(Data(bytes: &le, count: 2)) }
        let sampleLen: UInt32 = 4000
        wavData.append("RIFF".data(using: .ascii)!)
        appendLE32(36 + sampleLen)
        wavData.append("WAVEfmt ".data(using: .ascii)!)
        appendLE32(16); appendLE16(1); appendLE16(1)
        appendLE32(22050); appendLE32(44100); appendLE16(2); appendLE16(16)
        wavData.append("data".data(using: .ascii)!)
        appendLE32(sampleLen)
        wavData.append(Data(count: Int(sampleLen)))
        try? wavData.write(to: wavUrl)
        defer { try? FileManager.default.removeItem(at: wavUrl) }

        let playExp = expectation(description: "Valid WAV audioPlayer lifecycle")
        PingNativeNative.dispatch(from: view, module: "audioPlayer", method: "play", arg: wavUrl.path) { ok, _, err in
            XCTAssertTrue(ok, "AVAudioPlayer failed: \(err ?? "")")
            PingNativeNative.dispatch(from: view, module: "audioPlayer", method: "seek", arg: "0.02") { sOk, _, _ in
                XCTAssertTrue(sOk)
                PingNativeNative.dispatch(from: view, module: "audioPlayer", method: "setVolume", arg: "0.4") { vOk, _, _ in
                    XCTAssertTrue(vOk)
                    PingNativeNative.dispatch(from: view, module: "audioPlayer", method: "pause", arg: "") { pOk, _, _ in
                        XCTAssertTrue(pOk)
                        PingNativeNative.dispatch(from: view, module: "audioPlayer", method: "stop", arg: "") { stOk, _, _ in
                            XCTAssertTrue(stOk)
                            playExp.fulfill()
                        }
                    }
                }
            }
        }
        waitForExpectations(timeout: 5.0)

        let bgRegExp = expectation(description: "Background task register")
        PingNativeNative.dispatch(from: view, module: "backgroundTask", method: "register", arg: "ios_sync_test") { ok, val, _ in
            XCTAssertTrue(ok)
            XCTAssertEqual(val, "true")
            bgRegExp.fulfill()
        }
        waitForExpectations(timeout: 3.0)

        let bgFinExp = expectation(description: "Background task finish")
        PingNativeNative.dispatch(from: view, module: "backgroundTask", method: "finish", arg: "ios_sync_test") { ok, val, _ in
            XCTAssertTrue(ok)
            XCTAssertEqual(val, "true")
            bgFinExp.fulfill()
        }
        waitForExpectations(timeout: 3.0)
    }

    func testMediaLockReentrancyRegression() {
        let view = PingNativeView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
        view.layoutSubviews()
        // Repeatedly dispatch microphone.stop & audioPlayer.pause/stop from synchronous callbacks
        // to prove mediaLock is always released prior to invoking onResult (no deadlock).
        for round in 0..<5 {
            let exp = expectation(description: "Re-entrant media dispatch round \(round)")
            PingNativeNative.dispatch(from: view, module: "microphone", method: "stop", arg: "") { ok, _, err in
                XCTAssertFalse(ok)
                XCTAssertTrue((err ?? "").hasPrefix("INVALID_ARGUMENT:"))
                PingNativeNative.dispatch(from: view, module: "audioPlayer", method: "pause", arg: "") { pOk, _, _ in
                    XCTAssertTrue(pOk)
                    PingNativeNative.dispatch(from: view, module: "audioPlayer", method: "stop", arg: "") { sOk, _, _ in
                        XCTAssertTrue(sOk)
                        exp.fulfill()
                    }
                }
            }
            waitForExpectations(timeout: 2.0)
        }
        XCTAssertTrue(((view.accessibilityElements?.count ?? 0) > 0), "Expected live UIAccessibility elements from PingNativeView")
    }
}
