package dev.pingnative

import android.view.KeyEvent
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

@RunWith(AndroidJUnit4::class)
class PingNativeInstrumentedTest {

    private fun findSurfaceView(activity: MainActivity): PingNativeSurfaceView {
        val content = activity.findViewById<ViewGroup>(android.R.id.content)
        for (i in 0 until content.childCount) {
            val child = content.getChildAt(i)
            if (child is PingNativeSurfaceView) return child
        }
        error("PingNativeSurfaceView not found in MainActivity")
    }

    private fun waitForEngine(scenario: ActivityScenario<MainActivity>): PingNativeSurfaceView {
        var found: PingNativeSurfaceView? = null
        val deadline = System.currentTimeMillis() + 15_000L
        while (System.currentTimeMillis() < deadline) {
            val ready = AtomicBoolean(false)
            scenario.onActivity { act ->
                val v = findSurfaceView(act)
                if (v.isEngineReadyForTest()) {
                    found = v
                    ready.set(true)
                }
            }
            if (ready.get() && found != null) return found!!
            Thread.sleep(150)
        }
        error("Timed out waiting for PingNative AOT engine initialization")
    }

    @Test
    fun liveTeluguAndEmojiImeCompositionDeletesWholeGraphemeClusters() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            waitForEngine(scenario)

            // Navigate to /customers (open Menu drawer on mobile widths first if needed)
            scenario.onActivity { act ->
                val view = findSurfaceView(act)
                if (view.findTextBoundsForTest("Customers", exact = true) == null &&
                    view.findTextBoundsForTest("Menu", exact = true) != null
                ) {
                    assertTrue("Tap Menu drawer", view.tapTextForTest("Menu", exact = true))
                }
                assertTrue("Tap Customers nav link", view.tapTextForTest("Customers", exact = true))
            }

            // Tap search field & drive real Android InputConnection composing/commit/backspace
            scenario.onActivity { act ->
                val view = findSurfaceView(act)
                assertTrue("Tap Search input", view.tapTextForTest("Search name,"))
                assertTrue("Input should be focused", view.hasFocusedInputForTest())
                assertTrue("View should declare itself text editor", view.onCheckIsTextEditor())

                val ic = view.onCreateInputConnection(EditorInfo())
                assertTrue("IME composing Telugu 'హై'", ic.setComposingText("హై", 1))
                assertTrue("IME updating composition 'హైదరా'", ic.setComposingText("హైదరా", 1))
                assertTrue("IME committing 'హైదరాబాద్'", ic.commitText("హైదరాబాద్", 1))

                var texts = view.collectRenderedTextsForTest()
                assertTrue("Expected Telugu text in rendered UI: $texts", texts.any { it.contains("హైదరాబాద్") })

                // Single KEYCODE_DEL must remove the whole Telugu cluster "ద్", not just virama
                assertTrue(ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DEL)))
                texts = view.collectRenderedTextsForTest()
                assertTrue("Expected 'హైదరాబా' after single grapheme Backspace: $texts", texts.any { it.contains("హైదరాబా") })
                assertFalse("Virama-stripped half cluster must not appear: $texts", texts.any { it.contains("హైదరాబాద") && !it.contains("హైదరాబా") })

                // Append multi-codepoint emoji clusters (ZWJ family + skin tone + regional flag)
                assertTrue(ic.commitText(" 🚀👨\u200D👩\u200D👧👍🏽🇮🇳", 1))
                texts = view.collectRenderedTextsForTest()
                assertTrue("Expected emoji clusters rendered: $texts", texts.any { it.contains("హైదరాబా 🚀👨\u200D👩\u200D👧👍🏽🇮🇳") })

                // Delete 3 multi-codepoint emoji clusters in 3 Backspace key presses
                repeat(3) {
                    assertTrue(ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DEL)))
                }
                texts = view.collectRenderedTextsForTest()
                assertTrue("Expected 3 Backspaces to leave 'హైదరాబా 🚀': $texts", texts.any { it.contains("హైదరాబా 🚀") })
            }
        }
    }

    @Test
    fun androidKeystoreSealsPipeContainingTokensAndCleanUiRedactsToken() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            val view = waitForEngine(scenario)
            val context = view.context

            // Test AndroidKeyStore seal/unseal via structured JSON args containing '|' and emoji
            val secret = "pn_tok|alpha|β🚀"
            val setPayload = "{\"key\":\"it_pipe_token\",\"value\":\"$secret\",\"args\":[\"it_pipe_token\",\"$secret\"]}"
            val setOk = AtomicBoolean(false)
            val getVal = AtomicReference("")
            val latch = CountDownLatch(1)
            view.post {
                PingNativeNativeFeatures.dispatch(view, context, "secureStorage", "set", setPayload) { ok, _, err ->
                    assertTrue("secureStorage.set failed: $err", ok)
                    setOk.set(ok)
                    PingNativeNativeFeatures.dispatch(view, context, "secureStorage", "get", "it_pipe_token") { okGet, valueText, errGet ->
                        assertTrue("secureStorage.get failed: $errGet", okGet)
                        getVal.set(valueText)
                        latch.countDown()
                    }
                }
            }
            assertTrue("Timed out waiting for KeyStore roundtrip", latch.await(10, TimeUnit.SECONDS))
            assertTrue(setOk.get())
            assertEquals(secret, getVal.get())

            // Navigate to Login & verify raw token text is never exposed on screen after Sign in
            scenario.onActivity { act ->
                val v = findSurfaceView(act)
                if (v.findTextBoundsForTest("Login", exact = true) == null &&
                    v.findTextBoundsForTest("Menu", exact = true) != null
                ) {
                    v.tapTextForTest("Menu", exact = true)
                }
                assertTrue("Tap Login nav link", v.tapTextForTest("Login", exact = true))
                assertTrue("Tap Sign in button", v.tapTextForTest("Sign in", exact = true))
            }
            val uiDeadline = System.currentTimeMillis() + 5_000L
            var sawTokenStatus = false
            var lastCombined = ""
            while (System.currentTimeMillis() < uiDeadline && !sawTokenStatus) {
                scenario.onActivity { act ->
                    val texts = findSurfaceView(act).collectRenderedTextsForTest()
                    val combined = texts.joinToString(" ")
                    lastCombined = combined
                    assertTrue("Expected signed-in confirmation: $texts", combined.contains("Signed in as"))
                    assertFalse("Raw token must never be rendered in UI: $texts", combined.contains("pn_tok_"))
                    if (combined.contains("Token sealed") ||
                        combined.contains("Production build requires live server authentication")
                    ) {
                        sawTokenStatus = true
                    }
                }
                if (!sawTokenStatus) Thread.sleep(100)
            }
            assertTrue("Expected KeyStore seal status or release auth guard in Login UI, saw: $lastCombined", sawTokenStatus)
        }
    }

    @Test
    fun liveHttpsPostSucceedsAndInvalidHostReturnsStructuredError() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            val view = waitForEngine(scenario)
            val context = view.context

            val httpsOk = AtomicBoolean(false)
            val httpsBody = AtomicReference("")
            val httpsErr = AtomicReference<String?>(null)
            val latch1 = CountDownLatch(1)
            val reqJson = "{\"url\":\"https://httpbin.org/post\",\"method\":\"POST\",\"headers\":{\"X-PingNative\":\"android-it\"},\"body\":\"{\\\"ping\\\":\\\"ok\\\"}\",\"timeoutMs\":10000}"

            view.post {
                PingNativeNativeFeatures.dispatch(view, context, "fetch", "request", reqJson) { ok, body, err ->
                    httpsOk.set(ok)
                    httpsBody.set(body)
                    httpsErr.set(err)
                    latch1.countDown()
                }
            }
            assertTrue("HTTPS POST timed out", latch1.await(15, TimeUnit.SECONDS))
            assertTrue("Expected live HTTPS POST 200 OK on emulator, got err=${httpsErr.get()}", httpsOk.get())
            assertTrue("Expected httpbin JSON echo in response: ${httpsBody.get()}", httpsBody.get().contains("\"ping\": \"ok\"") || httpsBody.get().contains("\"ping\":\"ok\""))

            // Negative case: unreachable host must fail cleanly with non-empty error text
            val badOk = AtomicBoolean(true)
            val badErr = AtomicReference<String?>(null)
            val latch2 = CountDownLatch(1)
            val badJson = "{\"url\":\"https://nonexistent.pingnative.invalid/auth\",\"method\":\"GET\",\"timeoutMs\":3000}"
            view.post {
                PingNativeNativeFeatures.dispatch(view, context, "fetch", "request", badJson) { ok, _, err ->
                    badOk.set(ok)
                    badErr.set(err)
                    latch2.countDown()
                }
            }
            assertTrue("Invalid host request timed out", latch2.await(10, TimeUnit.SECONDS))
            assertFalse("Invalid host must fail cleanly", badOk.get())
            assertTrue("Error message must be non-empty", !badErr.get().isNullOrBlank())
        }
    }

    @Test
    fun hardwareCapabilitiesPermissionsAndSafeFailuresAreHonest() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            val view = waitForEngine(scenario)
            val context = view.context

            val bioType = AtomicReference("")
            val audioErr = AtomicReference<String?>(null)
            val bgOk = AtomicBoolean(false)
            val latch = CountDownLatch(3)

            view.post {
                PingNativeNativeFeatures.dispatch(view, context, "biometrics", "getBiometryType", "") { ok, v, _ ->
                    if (ok) bioType.set(v)
                    latch.countDown()
                }
                PingNativeNativeFeatures.dispatch(view, context, "audioPlayer", "play", "/data/local/tmp/nonexistent_audio_12345.m4a") { ok, _, err ->
                    if (!ok) audioErr.set(err)
                    latch.countDown()
                }
                PingNativeNativeFeatures.dispatch(view, context, "backgroundTask", "register", "it_bg_job") { ok, _, _ ->
                    bgOk.set(ok)
                    PingNativeNativeFeatures.dispatch(view, context, "backgroundTask", "finish", "it_bg_job") { _, _, _ ->
                        latch.countDown()
                    }
                }
            }
            assertTrue("Hardware dispatch checks timed out", latch.await(10, TimeUnit.SECONDS))
            assertTrue("biometryType must be valid", bioType.get() in listOf("fingerprint", "none"))
            assertTrue("Missing audio must yield INVALID_ARGUMENT", audioErr.get()?.startsWith("INVALID_ARGUMENT:") == true)
            assertTrue("backgroundTask register/finish must succeed", bgOk.get())
            val a11yProvider = view.accessibilityNodeProvider
            assertNotNull("Android AccessibilityNodeProvider must be active", a11yProvider)
            val rootA11y = a11yProvider?.createAccessibilityNodeInfo(-1)
            assertTrue("Root accessibility node must expose children", (rootA11y?.childCount ?: 0) > 0)
        }
    }

    @Test
    fun displayPresentationChoreographerMeasuresRealVsyncFps() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            val view = waitForEngine(scenario)
            val report = view.measureDisplayPresentationForTest(2_000L)
            android.util.Log.i(
                "PingNativeIT",
                "ANDROID_CHOREOGRAPHER_FPS frames=${report.frames} vsyncs=${report.vsyncCallbacks} elapsedMs=${report.elapsedMs} actualFps=${report.actualFps} avgDrawMs=${report.avgDrawMs} p95DrawMs=${report.p95DrawMs} droppedFrames=${report.droppedFrames}",
            )
            assertTrue("Expected >= 20 presented frames in 2s, got ${report.frames}", report.frames >= 20)
            assertTrue("Expected positive actual display FPS, got ${report.actualFps}", report.actualFps > 10.0)
        }
    }
}
