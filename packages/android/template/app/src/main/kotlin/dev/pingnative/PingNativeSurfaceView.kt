package dev.pingnative

import android.app.Activity
import android.content.Context
import android.content.pm.ApplicationInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import android.os.Build
import android.text.InputType
import android.util.Log
import android.util.LruCache
import android.view.Choreographer
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.WindowInsets
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlin.math.max
import kotlin.math.min

object PingNativeBridge {
    @Volatile
    var loaded: Boolean = false
        private set

    @Volatile
    var loadError: String? = null
        private set

    fun ensureLoaded(): Boolean {
        if (loaded) return true
        synchronized(this) {
            if (loaded) return true
            return try {
                System.loadLibrary("pingnative_app_aot")
                System.loadLibrary("pingnative_jni")
                loadError = null
                loaded = true
                true
            } catch (t: Throwable) {
                loadError = t.message ?: t.javaClass.simpleName
                Log.e("PingNative", "Failed to load native libraries: ${loadError}", t)
                false
            }
        }
    }

    external fun nativeCreate(width: Float, height: Float): Long
    external fun nativeResize(handle: Long, width: Float, height: Float)
    external fun nativeTouchDown(handle: Long, x: Float, y: Float): Boolean
    external fun nativeScrollBy(handle: Long, deltaY: Float): Boolean
    external fun nativeCommandCount(handle: Long): Int
    external fun nativeCommandKind(handle: Long, index: Int): Int
    external fun nativeCommandMetrics(handle: Long, index: Int, outMetrics: FloatArray)
    external fun nativeCommandColor(handle: Long, index: Int): Int
    external fun nativeCommandBold(handle: Long, index: Int): Boolean
    external fun nativeCommandText(handle: Long, index: Int): String?
    external fun nativeCommandFontFamily(handle: Long, index: Int): String?
    external fun nativeSystemBar(handle: Long, outBar: IntArray)
    external fun nativeSetDeviceInfo(
        handle: Long,
        osVersion: String,
        deviceModel: String,
        deviceManufacturer: String,
        sdkVersion: String,
        isEmulator: Boolean,
        isTablet: Boolean,
    )
    external fun nativeSetStorageDir(handle: Long, dir: String)
    external fun nativeCallCount(handle: Long): Int
    external fun nativeCallId(handle: Long, index: Int): Long
    external fun nativeCallModule(handle: Long, index: Int): String?
    external fun nativeCallMethod(handle: Long, index: Int): String?
    external fun nativeCallArg(handle: Long, index: Int): String?
    external fun nativeResolveCall(
        handle: Long,
        requestId: Long,
        ok: Boolean,
        valueText: String,
        errorText: String?,
    ): Boolean
    external fun nativeSetTelemetry(
        handle: Long,
        batteryLevel: Float,
        batteryCharging: Boolean,
        networkConnected: Boolean,
        networkType: String,
        clipboardText: String,
    )
    external fun nativeHasFocusedInput(handle: Long): Boolean
    external fun nativeTextInput(handle: Long, text: String): Boolean
    external fun nativeKeyDown(handle: Long, key: String): Boolean
    external fun nativeAccessibilityJson(handle: Long): String
    external fun nativeDestroy(handle: Long)
}

/**
 * Native Android View driven directly by the AOT-compiled Rust PingEngine (no WebView, no JS VM).
 * Uses Android's hardware-accelerated Skia Canvas for rendering with configurable SafeArea colors and icon styles.
 */
class PingNativeSurfaceView(context: Context) : View(context) {
    private val tag = "PingNative"
    @Volatile
    private var engineHandle: Long = 0L
    @Volatile
    private var engineInitStarted: Boolean = false
    @Volatile
    private var nativeLoadError: String? = null
    @Volatile
    private var viewDestroyed: Boolean = false
    private var drainingNativeCalls: Boolean = false
    private var pendingRedrainNativeCalls: Boolean = false
    private val density: Float = resources.displayMetrics.density.coerceAtLeast(1f)
    private val metricsBuf = FloatArray(13)
    private val systemBarBuf = IntArray(7)
    private val rect = RectF()
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
    }
    private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
    }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val safeAreaPaint = Paint()
    private val assetTypefaceCache = ConcurrentHashMap<String, Typeface>()
    private val imageBitmapCache = LruCache<String, Bitmap>(64)
    private val imagePending = mutableSetOf<String>()
    private val imageExecutor: ExecutorService = Executors.newFixedThreadPool(2)
    private val engineInitExecutor: ExecutorService = Executors.newSingleThreadExecutor()
    @Volatile
    private var customRegularTypeface: Typeface? = null
    @Volatile
    private var customBoldTypeface: Typeface? = null

    private fun loadAssetTypeface(assetPath: String): Typeface? {
        if (assetPath.isBlank()) return null
        return try {
            val tf = Typeface.createFromAsset(context.assets, assetPath)
            assetTypefaceCache[assetPath] = tf
            Log.i(tag, "Loaded custom font asset=$assetPath")
            tf
        } catch (e: Exception) {
            Log.w(tag, "Failed to load font asset=$assetPath: ${e.message}")
            null
        }
    }

    private fun resolveTypeface(fontFamily: String?, bold: Boolean): Typeface {
        val style = if (bold) Typeface.BOLD else Typeface.NORMAL
        return when (fontFamily?.trim()) {
            null, "", "default", "custom", "display" -> {
                if (bold) {
                    customBoldTypeface
                        ?: customRegularTypeface?.let { Typeface.create(it, Typeface.BOLD) }
                        ?: Typeface.DEFAULT_BOLD
                } else {
                    customRegularTypeface ?: Typeface.DEFAULT
                }
            }
            "sans" -> Typeface.create(Typeface.SANS_SERIF, style)
            "serif" -> Typeface.create(Typeface.SERIF, style)
            "mono" -> Typeface.create(Typeface.MONOSPACE, style)
            else -> {
                val needle = fontFamily.replace(" ", "").replace("-", "").replace("_", "").lowercase()
                val cached = assetTypefaceCache[fontFamily]
                if (cached != null) {
                    if (bold) Typeface.create(cached, Typeface.BOLD) else cached
                } else {
                    val assetFiles = try { context.assets.list("fonts") ?: emptyArray() } catch (_: Exception) { emptyArray() }
                    val matched = assetFiles.firstOrNull { f ->
                        val base = f.substringBeforeLast('.').replace(" ", "").replace("-", "").replace("_", "").lowercase()
                        base == needle || base.contains(needle)
                    }
                    if (matched != null) {
                        val loaded = loadAssetTypeface("fonts/$matched")
                        if (loaded != null) {
                            assetTypefaceCache[fontFamily] = loaded
                            return if (bold) Typeface.create(loaded, Typeface.BOLD) else loaded
                        }
                    }
                    Typeface.create(fontFamily, style)
                }
            }
        }
    }

    var safeAreaTop: Boolean = PingNativeAppConfig.SAFE_AREA_TOP
    var safeAreaBottom: Boolean = PingNativeAppConfig.SAFE_AREA_BOTTOM
    var topSafeAreaColor: Int =
        PingNativeSystemBars.parseHexColor(PingNativeAppConfig.SAFE_AREA_BG_COLOR)
    var bottomSafeAreaColor: Int =
        PingNativeSystemBars.parseHexColor(PingNativeAppConfig.SAFE_AREA_BOTTOM_BG_COLOR)
    var safeAreaIconStyle: String = PingNativeAppConfig.SAFE_AREA_ICON_STYLE

    private sealed class DevDrawCmd {
        data class FillRect(
            val x: Float,
            val y: Float,
            val w: Float,
            val h: Float,
            val radius: Float,
            val argb: Int,
        ) : DevDrawCmd()

        data class StrokeRect(
            val x: Float,
            val y: Float,
            val w: Float,
            val h: Float,
            val radius: Float,
            val strokeWidth: Float,
            val argb: Int,
        ) : DevDrawCmd()

        data class DrawText(
            val x: Float,
            val y: Float,
            val boxX: Float,
            val boxY: Float,
            val boxW: Float,
            val boxH: Float,
            val centerX: Boolean,
            val centerY: Boolean,
            val fontSize: Float,
            val bold: Boolean,
            val argb: Int,
            val fontFamily: String?,
            val text: String,
        ) : DevDrawCmd()

        data class PushClip(
            val x: Float,
            val y: Float,
            val w: Float,
            val h: Float,
        ) : DevDrawCmd()

        data object PopClip : DevDrawCmd()

        data class DrawImage(
            val x: Float,
            val y: Float,
            val w: Float,
            val h: Float,
            val radius: Float,
            val src: String,
        ) : DevDrawCmd()

        data class DrawSvg(
            val x: Float,
            val y: Float,
            val w: Float,
            val h: Float,
            val markup: String,
        ) : DevDrawCmd()
    }

    private data class DevNativeCall(
        val module: String,
        val method: String,
        val arg: String,
    )

    private data class DevFrame(
        val rev: Long,
        val barValues: IntArray,
        val commands: List<DevDrawCmd>,
        val nativeCalls: List<DevNativeCall>,
        val hasFocusedInput: Boolean = false,
    )

    @Volatile
    private var devFrame: DevFrame? = null
    @Volatile
    private var devRevision: Long = 0L
    @Volatile
    private var lastLogicalW: Float = 0f
    @Volatile
    private var lastLogicalH: Float = 0f
    @Volatile
    private var devStopRequested: Boolean = false
    private var devPollThread: Thread? = null
    private val devTouchExecutor: ExecutorService = Executors.newSingleThreadExecutor()

    private var insetLeftPx: Int = 0
    private var insetTopPx: Int = 0
    private var insetRightPx: Int = 0
    private var insetBottomPx: Int = 0

    init {
        isFocusable = true
        isFocusableInTouchMode = true
        @Suppress("DEPRECATION")
        setOnApplyWindowInsetsListener { _, insets ->
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val bars = insets.getInsets(
                    WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout()
                )
                insetLeftPx = bars.left
                insetRightPx = bars.right
                insetTopPx = if (safeAreaTop) bars.top else 0
                insetBottomPx = if (safeAreaBottom) bars.bottom else 0
            } else {
                insetLeftPx = insets.systemWindowInsetLeft
                insetRightPx = insets.systemWindowInsetRight
                insetTopPx = if (safeAreaTop) insets.systemWindowInsetTop else 0
                insetBottomPx = if (safeAreaBottom) insets.systemWindowInsetBottom else 0
            }
            Log.d(
                tag,
                "SafeArea insets px=(l=$insetLeftPx, t=$insetTopPx, r=$insetRightPx, b=$insetBottomPx) iconStyle=$safeAreaIconStyle"
            )
            syncEngineSize(width, height)
            invalidate()
            insets
        }
    }

    /** Allows updating safe-area / status-bar colors & icon contrast dynamically at runtime. */
    fun setSafeAreaAppearance(
        topColorHex: String,
        bottomColorHex: String = topColorHex,
        iconStyle: String = "auto",
    ) {
        topSafeAreaColor = PingNativeSystemBars.parseHexColor(topColorHex, topSafeAreaColor)
        bottomSafeAreaColor = PingNativeSystemBars.parseHexColor(bottomColorHex, bottomSafeAreaColor)
        safeAreaIconStyle = iconStyle
        (context as? Activity)?.let { activity ->
            PingNativeSystemBars.apply(activity, topSafeAreaColor, bottomSafeAreaColor, iconStyle)
        }
        invalidate()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        requestApplyInsets()
        val isDebuggable = (context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
        if (isDebuggable) {
            startDevLiveSync()
        }
    }

    private fun isEmulatorDevice(): Boolean {
        return Build.FINGERPRINT.startsWith("generic") ||
            Build.FINGERPRINT.startsWith("unknown") ||
            Build.MODEL.contains("Emulator") ||
            Build.MODEL.contains("Android SDK built for") ||
            Build.HARDWARE.contains("goldfish") ||
            Build.HARDWARE.contains("ranchu")
    }

    private fun isTabletDevice(): Boolean =
        resources.configuration.smallestScreenWidthDp >= 600

    private fun startDevLiveSync() {
        if (devPollThread != null) return
        devStopRequested = false
        val enc = { s: String -> URLEncoder.encode(s, "UTF-8") }
        val osVer = enc(Build.VERSION.RELEASE ?: "")
        val model = enc(Build.MODEL ?: "")
        val mfr = enc(Build.MANUFACTURER ?: "")
        val sdk = enc(Build.VERSION.SDK_INT.toString())
        val emu = if (isEmulatorDevice()) "1" else "0"
        val tab = if (isTabletDevice()) "1" else "0"

        devPollThread = Thread {
            var missedPolls = 0
            while (!devStopRequested) {
                val w = lastLogicalW
                val h = lastLogicalH
                if (w <= 0f || h <= 0f) {
                    try {
                        Thread.sleep(100)
                    } catch (_: InterruptedException) {
                        break
                    }
                    continue
                }
                val url =
                    "http://127.0.0.1:18999/state?rev=$devRevision&w=$w&h=$h&osVer=$osVer&model=$model&mfr=$mfr&sdk=$sdk&emu=$emu&tab=$tab"
                val body = fetchDevEndpoint(url)
                if (body == null) {
                    missedPolls += 1
                    if (devFrame != null && missedPolls >= 2) {
                        post {
                            if (!devStopRequested && devFrame != null) {
                                Log.i(tag, "Live UI server disconnected — switching to on-device AOT engine")
                                devFrame = null
                                devRevision = 0L
                                syncSystemBarFromEngine()
                                invalidate()
                            }
                        }
                    }
                    try {
                        Thread.sleep(if (devFrame == null && missedPolls >= 3) 5000 else if (devFrame == null) 1000 else 300)
                    } catch (_: InterruptedException) {
                        break
                    }
                    continue
                }
                missedPolls = 0
                val frame = parseDevFrame(body)
                if (frame != null && !devStopRequested) {
                    post {
                        if (!devStopRequested) {
                            devRevision = frame.rev
                            devFrame = frame
                            applySystemBarValues(frame.barValues)
                            invalidate()
                        }
                    }
                }
                try {
                    Thread.sleep(250)
                } catch (_: InterruptedException) {
                    break
                }
            }
        }.apply {
            isDaemon = true
            name = "PingNativeDevSync"
            start()
        }
    }

    private fun fetchDevEndpoint(urlStr: String): String? {
        var conn: HttpURLConnection? = null
        return try {
            conn = (URL(urlStr).openConnection() as HttpURLConnection).apply {
                connectTimeout = 250
                readTimeout = 600
                requestMethod = "GET"
                useCaches = false
            }
            if (conn.responseCode != 200) return null
            conn.inputStream.bufferedReader(Charsets.UTF_8).use { it.readText() }
        } catch (_: Exception) {
            null
        } finally {
            conn?.disconnect()
        }
    }

    private fun parseDevFrame(body: String): DevFrame? {
        val lines = body.split('\n')
        if (lines.isEmpty()) return null
        val first = lines[0].trim()
        if (!first.startsWith("REV ")) return null
        val rev = first.removePrefix("REV ").trim().toLongOrNull() ?: return null
        var bar = IntArray(7) { -1 }.apply {
            this[2] = 0
            this[4] = 0
            this[6] = 0
        }
        val cmds = ArrayList<DevDrawCmd>(lines.size)
        val nativeCalls = ArrayList<DevNativeCall>()
        var focusedInput = false
        for (i in 1 until lines.size) {
            val line = lines[i].trimEnd('\r')
            if (line.isEmpty()) continue
            when {
                line.startsWith("FOCUS ") -> {
                    focusedInput = line.removePrefix("FOCUS ").trim() == "1"
                }
                line.startsWith("BAR ") -> {
                    val p = line.split(' ')
                    if (p.size >= 8) {
                        bar = intArrayOf(
                            p[1].toIntOrNull() ?: -1,
                            p[2].toIntOrNull() ?: -1,
                            p[3].toIntOrNull() ?: 0,
                            parseArgbHex(p[4]),
                            p[5].toIntOrNull() ?: 0,
                            parseArgbHex(p[6]),
                            p[7].toIntOrNull() ?: 0,
                        )
                    }
                }
                line.startsWith("F ") -> {
                    val p = line.split(' ')
                    if (p.size >= 7) {
                        cmds.add(
                            DevDrawCmd.FillRect(
                                p[1].toFloatOrNull() ?: 0f,
                                p[2].toFloatOrNull() ?: 0f,
                                p[3].toFloatOrNull() ?: 0f,
                                p[4].toFloatOrNull() ?: 0f,
                                p[5].toFloatOrNull() ?: 0f,
                                parseArgbHex(p[6]),
                            )
                        )
                    }
                }
                line.startsWith("S ") -> {
                    val p = line.split(' ')
                    if (p.size >= 8) {
                        cmds.add(
                            DevDrawCmd.StrokeRect(
                                p[1].toFloatOrNull() ?: 0f,
                                p[2].toFloatOrNull() ?: 0f,
                                p[3].toFloatOrNull() ?: 0f,
                                p[4].toFloatOrNull() ?: 0f,
                                p[5].toFloatOrNull() ?: 0f,
                                p[6].toFloatOrNull() ?: 1f,
                                parseArgbHex(p[7]),
                            )
                        )
                    }
                }
                line.startsWith("TF ") -> {
                    val p = line.split(" ", limit = 14)
                    if (p.size >= 14) {
                        val ff = p[12].takeIf { it != "-" && it.isNotEmpty() }?.replace('_', ' ')
                        cmds.add(
                            DevDrawCmd.DrawText(
                                p[1].toFloatOrNull() ?: 0f,
                                p[2].toFloatOrNull() ?: 0f,
                                p[3].toFloatOrNull() ?: 0f,
                                p[4].toFloatOrNull() ?: 0f,
                                p[5].toFloatOrNull() ?: 0f,
                                p[6].toFloatOrNull() ?: 0f,
                                (p[7].toIntOrNull() ?: 0) != 0,
                                (p[8].toIntOrNull() ?: 0) != 0,
                                p[9].toFloatOrNull() ?: 14f,
                                (p[10].toIntOrNull() ?: 0) != 0,
                                parseArgbHex(p[11]),
                                ff,
                                unescapeDevText(p[13]),
                            )
                        )
                    }
                }
                line.startsWith("T ") -> {
                    val p = line.split(" ", limit = 13)
                    if (p.size >= 13) {
                        cmds.add(
                            DevDrawCmd.DrawText(
                                p[1].toFloatOrNull() ?: 0f,
                                p[2].toFloatOrNull() ?: 0f,
                                p[3].toFloatOrNull() ?: 0f,
                                p[4].toFloatOrNull() ?: 0f,
                                p[5].toFloatOrNull() ?: 0f,
                                p[6].toFloatOrNull() ?: 0f,
                                (p[7].toIntOrNull() ?: 0) != 0,
                                (p[8].toIntOrNull() ?: 0) != 0,
                                p[9].toFloatOrNull() ?: 14f,
                                (p[10].toIntOrNull() ?: 0) != 0,
                                parseArgbHex(p[11]),
                                null,
                                unescapeDevText(p[12]),
                            )
                        )
                    }
                }
                line.startsWith("CLIP ") -> {
                    val p = line.split(' ')
                    if (p.size >= 5) {
                        cmds.add(
                            DevDrawCmd.PushClip(
                                p[1].toFloatOrNull() ?: 0f,
                                p[2].toFloatOrNull() ?: 0f,
                                p[3].toFloatOrNull() ?: 0f,
                                p[4].toFloatOrNull() ?: 0f,
                            )
                        )
                    }
                }
                line == "POPCLIP" -> {
                    cmds.add(DevDrawCmd.PopClip)
                }
                line.startsWith("IMG ") -> {
                    val p = line.split(" ", limit = 7)
                    if (p.size >= 7) {
                        cmds.add(
                            DevDrawCmd.DrawImage(
                                p[1].toFloatOrNull() ?: 0f,
                                p[2].toFloatOrNull() ?: 0f,
                                p[3].toFloatOrNull() ?: 0f,
                                p[4].toFloatOrNull() ?: 0f,
                                p[5].toFloatOrNull() ?: 0f,
                                unescapeDevText(p[6]),
                            )
                        )
                    }
                }
                line.startsWith("SVG ") -> {
                    val p = line.split(" ", limit = 6)
                    if (p.size >= 6) {
                        cmds.add(
                            DevDrawCmd.DrawSvg(
                                p[1].toFloatOrNull() ?: 0f,
                                p[2].toFloatOrNull() ?: 0f,
                                p[3].toFloatOrNull() ?: 0f,
                                p[4].toFloatOrNull() ?: 0f,
                                unescapeDevText(p[5]),
                            )
                        )
                    }
                }
                line.startsWith("NC ") -> {
                    val p = line.split(" ", limit = 4)
                    if (p.size >= 3) {
                        nativeCalls.add(
                            DevNativeCall(
                                p[1],
                                p[2],
                                if (p.size >= 4) unescapeDevText(p[3]) else "",
                            )
                        )
                    }
                }
            }
        }
        return DevFrame(rev, bar, cmds, nativeCalls, focusedInput)
    }

    private fun parseArgbHex(hex: String): Int {
        return try {
            java.lang.Long.parseLong(hex.trim(), 16).toInt()
        } catch (_: Exception) {
            0
        }
    }

    private fun unescapeDevText(raw: String): String {
        if (!raw.contains('\\')) return raw
        val sb = StringBuilder(raw.length)
        var i = 0
        while (i < raw.length) {
            val c = raw[i]
            if (c == '\\' && i + 1 < raw.length) {
                when (raw[i + 1]) {
                    'n' -> {
                        sb.append('\n')
                        i += 2
                        continue
                    }
                    'r' -> {
                        sb.append('\r')
                        i += 2
                        continue
                    }
                    '\\' -> {
                        sb.append('\\')
                        i += 2
                        continue
                    }
                }
            }
            sb.append(c)
            i += 1
        }
        return sb.toString()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        syncEngineSize(w, h)
    }

    private fun syncEngineSize(w: Int, h: Int) {
        val usableW = max(1, w - insetLeftPx - insetRightPx)
        val usableH = max(1, h - insetTopPx - insetBottomPx)
        if (w <= 0 || h <= 0) return
        val logicalW = usableW.toFloat() / density
        val logicalH = usableH.toFloat() / density
        lastLogicalW = logicalW
        lastLogicalH = logicalH
        val currentHandle = engineHandle
        if (currentHandle != 0L) {
            PingNativeBridge.nativeResize(currentHandle, logicalW, logicalH)
            syncSystemBarFromEngine()
            invalidate()
            return
        }
        if (!engineInitStarted && nativeLoadError == null && !viewDestroyed) {
            engineInitStarted = true
            startEngineInitAsync(logicalW, logicalH)
        }
    }

    private fun startEngineInitAsync(initialW: Float, initialH: Float) {
        engineInitExecutor.execute {
            if (viewDestroyed) return@execute
            customRegularTypeface = loadAssetTypeface(PingNativeAppConfig.FONT_REGULAR_ASSET)
            customBoldTypeface = loadAssetTypeface(PingNativeAppConfig.FONT_BOLD_ASSET)
            if (!PingNativeBridge.ensureLoaded()) {
                nativeLoadError = "Unsupported device ABI or native library load failure: ${PingNativeBridge.loadError ?: "unknown"}"
                postInvalidate()
                return@execute
            }
            val handle = try {
                PingNativeBridge.nativeCreate(initialW, initialH)
            } catch (t: Throwable) {
                Log.e(tag, "nativeCreate failed", t)
                0L
            }
            if (handle == 0L) {
                nativeLoadError = "PingNative engine initialization failed"
                postInvalidate()
                return@execute
            }
            try {
                PingNativeBridge.nativeSetDeviceInfo(
                    handle,
                    Build.VERSION.RELEASE ?: "",
                    Build.MODEL ?: "",
                    Build.MANUFACTURER ?: "",
                    Build.VERSION.SDK_INT.toString(),
                    isEmulatorDevice(),
                    isTabletDevice(),
                )
                PingNativeBridge.nativeSetStorageDir(handle, context.filesDir.absolutePath)
                val tele = PingNativeNativeFeatures.collectTelemetry(context)
                PingNativeBridge.nativeSetTelemetry(
                    handle,
                    tele.batteryLevel,
                    tele.batteryCharging,
                    tele.networkConnected,
                    tele.networkType,
                    tele.clipboardText,
                )
            } catch (t: Throwable) {
                Log.e(tag, "Engine configuration failed", t)
            }
            post {
                if (viewDestroyed) {
                    try {
                        PingNativeBridge.nativeDestroy(handle)
                    } catch (_: Throwable) {
                    }
                    return@post
                }
                engineHandle = handle
                val curW = lastLogicalW
                val curH = lastLogicalH
                if (curW > 0f && curH > 0f && (curW != initialW || curH != initialH)) {
                    PingNativeBridge.nativeResize(handle, curW, curH)
                }
                syncSystemBarFromEngine()
                flushEngineNativeCalls()
                invalidate()
            }
        }
    }

    private fun syncSystemBarFromEngine() {
        if (devFrame != null) return
        val handle = engineHandle
        if (handle == 0L) return
        PingNativeBridge.nativeSystemBar(handle, systemBarBuf)
        applySystemBarValues(systemBarBuf)
    }

    private fun applySystemBarValues(barValues: IntArray) {
        val newTop = when (barValues[0]) {
            0 -> false
            1 -> true
            else -> PingNativeAppConfig.SAFE_AREA_TOP
        }
        val newBottom = when (barValues[1]) {
            0 -> false
            1 -> true
            else -> PingNativeAppConfig.SAFE_AREA_BOTTOM
        }
        val newTopColor = if (barValues[2] != 0) {
            barValues[3]
        } else {
            PingNativeSystemBars.parseHexColor(PingNativeAppConfig.SAFE_AREA_BG_COLOR)
        }
        val newBottomColor = if (barValues[4] != 0) {
            barValues[5]
        } else {
            PingNativeSystemBars.parseHexColor(PingNativeAppConfig.SAFE_AREA_BOTTOM_BG_COLOR)
        }
        val newIconStyle = when (barValues[6]) {
            1 -> "dark"
            2 -> "light"
            3 -> "auto"
            else -> PingNativeAppConfig.SAFE_AREA_ICON_STYLE
        }

        val changed = newTop != safeAreaTop ||
            newBottom != safeAreaBottom ||
            newTopColor != topSafeAreaColor ||
            newBottomColor != bottomSafeAreaColor ||
            newIconStyle != safeAreaIconStyle

        if (changed) {
            val insetsChanged = newTop != safeAreaTop || newBottom != safeAreaBottom
            safeAreaTop = newTop
            safeAreaBottom = newBottom
            topSafeAreaColor = newTopColor
            bottomSafeAreaColor = newBottomColor
            safeAreaIconStyle = newIconStyle
            Log.i(
                tag,
                "SystemBar updated top=$safeAreaTop bottom=$safeAreaBottom topBg=#${Integer.toHexString(topSafeAreaColor)} bottomBg=#${Integer.toHexString(bottomSafeAreaColor)} iconStyle=$safeAreaIconStyle"
            )
            (context as? Activity)?.let { activity ->
                PingNativeSystemBars.apply(activity, topSafeAreaColor, bottomSafeAreaColor, safeAreaIconStyle)
            }
            if (insetsChanged) {
                requestApplyInsets()
            }
            invalidate()
        }
    }

    private var touchStartX: Float = 0f
    private var touchStartY: Float = 0f
    private var touchLastY: Float = 0f
    private var touchDragging: Boolean = false

    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                touchStartX = event.x
                touchStartY = event.y
                touchLastY = event.y
                touchDragging = false
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                val dyPx = event.y - touchLastY
                val totalMove = kotlin.math.abs(event.y - touchStartY) + kotlin.math.abs(event.x - touchStartX)
                if (!touchDragging && totalMove > 10f * density) {
                    touchDragging = true
                }
                touchLastY = event.y
                if (touchDragging) {
                    val logicalDy = -dyPx / density
                    if (devFrame != null) {
                        devTouchExecutor.execute {
                            val body = fetchDevEndpoint("http://127.0.0.1:18999/scroll?dy=$logicalDy") ?: return@execute
                            val frame = parseDevFrame(body) ?: return@execute
                            post {
                                if (!devStopRequested) {
                                    devRevision = frame.rev
                                    devFrame = frame
                                    invalidate()
                                }
                            }
                        }
                    } else if (engineHandle != 0L && PingNativeBridge.nativeScrollBy(engineHandle, logicalDy)) {
                        invalidate()
                    }
                }
                return true
            }
            MotionEvent.ACTION_UP -> {
                if (touchDragging) {
                    touchDragging = false
                    return true
                }
                val logicalX = (event.x - insetLeftPx) / density
                val logicalY = (event.y - insetTopPx) / density
                if (devFrame != null) {
                    devTouchExecutor.execute {
                        val body = fetchDevEndpoint(
                            "http://127.0.0.1:18999/touch?x=$logicalX&y=$logicalY"
                        )
                        if (body == null) {
                            post {
                                if (!devStopRequested) {
                                    Log.i(tag, "Live UI server unreachable on touch — handling tap with on-device AOT engine")
                                    devFrame = null
                                    devRevision = 0L
                                    if (engineHandle != 0L && PingNativeBridge.nativeTouchDown(engineHandle, logicalX, logicalY)) {
                                        flushEngineNativeCalls()
                                    }
                                    syncSystemBarFromEngine()
                                    invalidate()
                                }
                            }
                            return@execute
                        }
                        val frame = parseDevFrame(body) ?: return@execute
                        post {
                            if (!devStopRequested) {
                                devRevision = frame.rev
                                devFrame = frame
                                applySystemBarValues(frame.barValues)
                                for (nc in frame.nativeCalls) {
                                    PingNativeNativeFeatures.dispatch(this, context, nc.module, nc.method, nc.arg)
                                }
                                syncKeyboardVisibility(frame.hasFocusedInput)
                                invalidate()
                            }
                        }
                    }
                    return true
                }
                if (engineHandle != 0L) {
                    if (PingNativeBridge.nativeTouchDown(engineHandle, logicalX, logicalY)) {
                        flushEngineNativeCalls()
                        syncSystemBarFromEngine()
                        invalidate()
                    }
                    syncKeyboardVisibility(PingNativeBridge.nativeHasFocusedInput(engineHandle))
                    return true
                }
            }
        }
        return super.onTouchEvent(event)
    }

    private fun syncKeyboardVisibility(focused: Boolean) {
        val imm = context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager ?: return
        if (focused) {
            requestFocus()
            imm.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT)
        } else {
            imm.hideSoftInputFromWindow(windowToken, 0)
        }
    }

    override fun onCheckIsTextEditor(): Boolean = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        outAttrs.inputType = InputType.TYPE_CLASS_TEXT
        outAttrs.imeOptions = EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        return object : BaseInputConnection(this, false) {
            private var composingGraphemes = 0

            private fun countGraphemes(s: String): Int {
                if (s.isEmpty()) return 0
                val bi = java.text.BreakIterator.getCharacterInstance()
                bi.setText(s)
                var count = 0
                while (bi.next() != java.text.BreakIterator.DONE) {
                    count++
                }
                return count.coerceAtLeast(1)
            }

            private fun clearComposing() {
                for (i in 0 until composingGraphemes) {
                    sendKeyToEngine("Backspace")
                }
                composingGraphemes = 0
            }

            override fun setComposingText(text: CharSequence?, newCursorPosition: Int): Boolean {
                val str = text?.toString().orEmpty()
                clearComposing()
                if (str.isNotEmpty()) {
                    sendTextToEngine(str)
                    composingGraphemes = countGraphemes(str)
                }
                return true
            }

            override fun finishComposingText(): Boolean {
                composingGraphemes = 0
                return true
            }

            override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
                val str = text?.toString().orEmpty()
                clearComposing()
                if (str.isNotEmpty()) sendTextToEngine(str)
                return true
            }

            override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
                clearComposing()
                repeat(beforeLength.coerceAtMost(8)) { sendKeyToEngine("Backspace") }
                repeat(afterLength.coerceAtMost(8)) { sendKeyToEngine("Delete") }
                return true
            }

            override fun sendKeyEvent(event: KeyEvent): Boolean {
                if (event.action == KeyEvent.ACTION_DOWN) {
                    if (event.keyCode == KeyEvent.KEYCODE_DEL && composingGraphemes > 0) {
                        composingGraphemes = (composingGraphemes - 1).coerceAtLeast(0)
                    } else if (event.keyCode != KeyEvent.KEYCODE_DEL) {
                        composingGraphemes = 0
                    }
                    return handleAndroidKey(event)
                }
                return super.sendKeyEvent(event)
            }
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (handleAndroidKey(event)) return true
        return super.onKeyDown(keyCode, event)
    }

    private fun handleAndroidKey(event: KeyEvent): Boolean {
        val mapped = when (event.keyCode) {
            KeyEvent.KEYCODE_DEL -> "Backspace"
            KeyEvent.KEYCODE_FORWARD_DEL -> "Delete"
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> "Enter"
            KeyEvent.KEYCODE_TAB -> "Tab"
            KeyEvent.KEYCODE_ESCAPE -> "Escape"
            KeyEvent.KEYCODE_DPAD_LEFT -> "ArrowLeft"
            KeyEvent.KEYCODE_DPAD_RIGHT -> "ArrowRight"
            else -> null
        }
        if (mapped != null) {
            sendKeyToEngine(mapped)
            return true
        }
        val unicode = event.unicodeChar
        if (unicode > 0 && !Character.isISOControl(unicode)) {
            sendTextToEngine(String(Character.toChars(unicode)))
            return true
        }
        return false
    }

    private fun sendTextToEngine(text: String) {
        if (devFrame != null) {
            val encoded = URLEncoder.encode(text, "UTF-8")
            devTouchExecutor.execute {
                val body = fetchDevEndpoint("http://127.0.0.1:18999/text?value=$encoded") ?: return@execute
                val frame = parseDevFrame(body) ?: return@execute
                post {
                    if (!devStopRequested) {
                        devRevision = frame.rev
                        devFrame = frame
                        invalidate()
                    }
                }
            }
        } else if (engineHandle != 0L && PingNativeBridge.nativeTextInput(engineHandle, text)) {
            syncSystemBarFromEngine()
            invalidate()
        }
    }

    private fun sendKeyToEngine(key: String) {
        if (devFrame != null) {
            val encoded = URLEncoder.encode(key, "UTF-8")
            devTouchExecutor.execute {
                val body = fetchDevEndpoint("http://127.0.0.1:18999/key?code=$encoded") ?: return@execute
                val frame = parseDevFrame(body) ?: return@execute
                post {
                    if (!devStopRequested) {
                        devRevision = frame.rev
                        devFrame = frame
                        syncKeyboardVisibility(frame.hasFocusedInput)
                        invalidate()
                    }
                }
            }
        } else if (engineHandle != 0L && PingNativeBridge.nativeKeyDown(engineHandle, key)) {
            syncSystemBarFromEngine()
            syncKeyboardVisibility(PingNativeBridge.nativeHasFocusedInput(engineHandle))
            invalidate()
        }
    }

    private fun flushEngineNativeCalls() {
        if (viewDestroyed || engineHandle == 0L) return
        if (drainingNativeCalls) {
            pendingRedrainNativeCalls = true
            return
        }
        drainingNativeCalls = true
        try {
            var iterations = 0
            while (!viewDestroyed && engineHandle != 0L && iterations < 32) {
                iterations++
                pendingRedrainNativeCalls = false
                val handle = engineHandle
                val count = PingNativeBridge.nativeCallCount(handle)
                if (count <= 0) break
                for (i in 0 until count) {
                    val reqId = PingNativeBridge.nativeCallId(handle, i)
                    val module = PingNativeBridge.nativeCallModule(handle, i) ?: continue
                    val method = PingNativeBridge.nativeCallMethod(handle, i) ?: continue
                    val arg = PingNativeBridge.nativeCallArg(handle, i) ?: ""
                    PingNativeNativeFeatures.dispatch(this, context, module, method, arg) { ok, valueText, errorText ->
                        if (reqId > 0L) {
                            post {
                                val h = engineHandle
                                if (!viewDestroyed && h != 0L && PingNativeBridge.nativeResolveCall(h, reqId, ok, valueText, errorText)) {
                                    syncSystemBarFromEngine()
                                    flushEngineNativeCalls()
                                    invalidate()
                                }
                            }
                        }
                    }
                }
                if (!pendingRedrainNativeCalls) break
            }
        } finally {
            drainingNativeCalls = false
        }
    }

    private fun drawFillRect(
        canvas: Canvas,
        x: Float,
        y: Float,
        w: Float,
        h: Float,
        radius: Float,
        argb: Int,
    ) {
        fillPaint.color = argb
        rect.set(x, y, x + w, y + h)
        val effR = min(radius, min(w * 0.5f, h * 0.5f)).coerceAtLeast(0f)
        canvas.drawRoundRect(rect, effR, effR, fillPaint)
    }

    private fun drawStrokeRect(
        canvas: Canvas,
        x: Float,
        y: Float,
        w: Float,
        h: Float,
        radius: Float,
        strokeWidth: Float,
        argb: Int,
    ) {
        strokePaint.color = argb
        strokePaint.strokeWidth = strokeWidth.coerceAtLeast(1f)
        rect.set(x, y, x + w, y + h)
        val effR = min(radius, min(w * 0.5f, h * 0.5f)).coerceAtLeast(0f)
        canvas.drawRoundRect(rect, effR, effR, strokePaint)
    }

    private fun drawTextCommand(
        canvas: Canvas,
        x: Float,
        y: Float,
        boxX: Float,
        boxY: Float,
        boxW: Float,
        boxH: Float,
        centerX: Boolean,
        centerY: Boolean,
        fontSize: Float,
        bold: Boolean,
        argb: Int,
        fontFamily: String?,
        text: String,
    ) {
        textPaint.color = argb
        textPaint.textSize = fontSize
        textPaint.typeface = resolveTypeface(fontFamily, bold)

        val drawX = if (centerX && boxW > 0f) {
            val measuredW = textPaint.measureText(text)
            boxX + (boxW - measuredW) * 0.5f
        } else {
            x
        }
        val baselineY = if (centerY && boxH > 0f) {
            boxY + boxH * 0.5f - (textPaint.ascent() + textPaint.descent()) * 0.5f
        } else {
            y - textPaint.ascent()
        }
        canvas.drawText(text, drawX, baselineY, textPaint)
    }

    private fun normalizePublicRel(src: String): String {
        var rel = src.trim().replace('\\', '/')
        while (rel.isNotEmpty()) {
            rel = when {
                rel.startsWith("/") -> rel.substring(1)
                rel.startsWith("./") -> rel.substring(2)
                rel.startsWith("../") -> rel.substring(3)
                rel.lowercase().startsWith("public/") -> rel.substring(7)
                else -> return rel
            }
        }
        return rel
    }

    private fun resolveBitmap(src: String): Bitmap? {
        imageBitmapCache.get(src)?.let { return it }
        val fetchUrl: String? = if (src.startsWith("http://") || src.startsWith("https://")) {
            src
        } else {
            val rel = normalizePublicRel(src)
            if (rel.isNotEmpty()) {
                for (cand in listOf("public/$rel", rel)) {
                    try {
                        context.assets.open(cand).use { stream ->
                            val bmp = BitmapFactory.decodeStream(stream)
                            if (bmp != null) {
                                imageBitmapCache.put(src, bmp)
                                return bmp
                            }
                        }
                    } catch (_: Exception) {
                    }
                }
            }
            if (devFrame != null && rel.isNotEmpty()) {
                "http://127.0.0.1:18999/asset?path=${URLEncoder.encode(rel, "UTF-8")}"
            } else {
                null
            }
        }
        val remoteUrl = fetchUrl ?: return null
        synchronized(imagePending) {
            if (!imagePending.add(src)) return null
        }
        imageExecutor.execute {
            try {
                val conn = (URL(remoteUrl).openConnection() as HttpURLConnection).apply {
                    connectTimeout = 8_000
                    readTimeout = 8_000
                }
                if (conn.responseCode in 200..399) {
                    val bytes = conn.inputStream.use { it.readBytes() }
                    BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.let { bmp ->
                        imageBitmapCache.put(src, bmp)
                        postInvalidate()
                    }
                }
                conn.disconnect()
            } catch (_: Exception) {
            } finally {
                synchronized(imagePending) {
                    imagePending.remove(src)
                }
            }
        }
        return null
    }

    private fun drawImageCommand(
        canvas: Canvas,
        x: Float,
        y: Float,
        w: Float,
        h: Float,
        radius: Float,
        src: String,
    ) {
        val effR = min(radius, min(w * 0.5f, h * 0.5f)).coerceAtLeast(0f)
        rect.set(x, y, x + w, y + h)
        val bmp = resolveBitmap(src)
        if (bmp != null) {
            canvas.save()
            if (effR > 0.5f) {
                val clipPath = Path().apply { addRoundRect(rect, effR, effR, Path.Direction.CW) }
                canvas.clipPath(clipPath)
            }
            canvas.drawBitmap(bmp, null, rect, null)
            canvas.restore()
        } else {
            drawFillRect(canvas, x, y, w, h, effR, 0xFFE2E8F0.toInt())
        }
    }

    private fun drawSvgCommand(
        canvas: Canvas,
        x: Float,
        y: Float,
        w: Float,
        h: Float,
        markup: String,
    ) {
        var viewX = 0f
        var viewY = 0f
        var viewW = 24f
        var viewH = 24f
        Regex("viewBox\\s*=\\s*[\"']([^\"']+)[\"']").find(markup)?.groupValues?.getOrNull(1)?.let { vb ->
            val nums = vb.trim().split(Regex("[\\s,]+")).mapNotNull { it.toFloatOrNull() }
            if (nums.size == 4 && nums[2] > 0f && nums[3] > 0f) {
                viewX = nums[0]; viewY = nums[1]; viewW = nums[2]; viewH = nums[3]
            }
        }
        val sx = w / max(1f, viewW)
        val sy = h / max(1f, viewH)
        val uniform = min(sx, sy)
        val tx = { px: Float -> x + (px - viewX) * sx }
        val ty = { py: Float -> y + (py - viewY) * sy }

        fun attr(tag: String, name: String): String? =
            Regex("$name\\s*=\\s*[\"']([^\"']*)[\"']").find(tag)?.groupValues?.getOrNull(1)
        fun paintColor(raw: String?): Int? {
            val v = raw?.trim() ?: return null
            if (v.equals("none", true) || v.isEmpty()) return null
            if (v.equals("currentColor", true)) return Color.BLACK
            return try { Color.parseColor(v) } catch (_: Exception) { null }
        }

        Regex("<(rect|circle|ellipse|line|polyline|polygon|path)\\b([^>]*)>", RegexOption.IGNORE_CASE)
            .findAll(markup)
            .forEach { m ->
                val name = m.groupValues[1].lowercase()
                val attrs = m.groupValues[2]
                val fill = paintColor(attr(attrs, "fill"))
                val stroke = paintColor(attr(attrs, "stroke"))
                val sw = (attr(attrs, "stroke-width")?.toFloatOrNull() ?: 1.5f) * uniform
                when (name) {
                    "rect" -> {
                        val rx = tx(attr(attrs, "x")?.toFloatOrNull() ?: 0f)
                        val ry = ty(attr(attrs, "y")?.toFloatOrNull() ?: 0f)
                        val rw = (attr(attrs, "width")?.toFloatOrNull() ?: viewW) * sx
                        val rh = (attr(attrs, "height")?.toFloatOrNull() ?: viewH) * sy
                        val cr = (attr(attrs, "rx")?.toFloatOrNull() ?: 0f) * uniform
                        (fill ?: if (stroke == null) Color.BLACK else null)?.let { c ->
                            drawFillRect(canvas, rx, ry, rw, rh, cr, c)
                        }
                        stroke?.let { c -> drawStrokeRect(canvas, rx, ry, rw, rh, cr, sw, c) }
                    }
                    "circle" -> {
                        val cx = tx(attr(attrs, "cx")?.toFloatOrNull() ?: 0f)
                        val cy = ty(attr(attrs, "cy")?.toFloatOrNull() ?: 0f)
                        val r = (attr(attrs, "r")?.toFloatOrNull() ?: 1f) * uniform
                        (fill ?: if (stroke == null) Color.BLACK else null)?.let { c ->
                            fillPaint.color = c
                            canvas.drawCircle(cx, cy, r, fillPaint)
                        }
                        stroke?.let { c ->
                            strokePaint.color = c
                            strokePaint.strokeWidth = sw.coerceAtLeast(1f)
                            canvas.drawCircle(cx, cy, r, strokePaint)
                        }
                    }
                    "line" -> {
                        val x1 = tx(attr(attrs, "x1")?.toFloatOrNull() ?: 0f)
                        val y1 = ty(attr(attrs, "y1")?.toFloatOrNull() ?: 0f)
                        val x2 = tx(attr(attrs, "x2")?.toFloatOrNull() ?: 0f)
                        val y2 = ty(attr(attrs, "y2")?.toFloatOrNull() ?: 0f)
                        strokePaint.color = stroke ?: Color.BLACK
                        strokePaint.strokeWidth = sw.coerceAtLeast(1f)
                        canvas.drawLine(x1, y1, x2, y2, strokePaint)
                    }
                    "polyline", "polygon" -> {
                        val nums = attr(attrs, "points")?.trim()?.split(Regex("[\\s,]+"))?.mapNotNull { it.toFloatOrNull() } ?: emptyList()
                        if (nums.size >= 4) {
                            val path = Path()
                            path.moveTo(tx(nums[0]), ty(nums[1]))
                            var idx = 2
                            while (idx + 1 < nums.size) {
                                path.lineTo(tx(nums[idx]), ty(nums[idx + 1]))
                                idx += 2
                            }
                            if (name == "polygon") path.close()
                            fill?.let { c -> fillPaint.color = c; canvas.drawPath(path, fillPaint) }
                            (stroke ?: if (fill == null) Color.BLACK else null)?.let { c ->
                                strokePaint.color = c
                                strokePaint.strokeWidth = sw.coerceAtLeast(1f)
                                canvas.drawPath(path, strokePaint)
                            }
                        }
                    }
                    "path" -> {
                        val d = attr(attrs, "d") ?: return@forEach
                        val path = parseSvgPathData(d, tx, ty)
                        fill?.let { c -> fillPaint.color = c; canvas.drawPath(path, fillPaint) }
                        (stroke ?: if (fill == null) Color.BLACK else null)?.let { c ->
                            strokePaint.color = c
                            strokePaint.strokeWidth = sw.coerceAtLeast(1f)
                            canvas.drawPath(path, strokePaint)
                        }
                    }
                }
            }
    }

    private fun parseSvgPathData(d: String, tx: (Float) -> Float, ty: (Float) -> Float): Path {
        val path = Path()
        val toks = Regex("[a-zA-Z]|[-+]?(?:\\d*\\.\\d+|\\d+)(?:[eE][-+]?\\d+)?").findAll(d).map { it.value }.toList()
        var idx = 0
        var cmd = 'M'
        var cx = 0f; var cy = 0f
        fun nextNum(): Float? = toks.getOrNull(idx)?.toFloatOrNull()?.also { idx++ }
        while (idx < toks.size) {
            val t = toks[idx]
            if (t.length == 1 && t[0].isLetter()) {
                cmd = t[0]
                idx++
                if (cmd == 'Z' || cmd == 'z') {
                    path.close()
                }
                continue
            }
            when (cmd) {
                'M', 'm' -> {
                    val nx = nextNum() ?: break; val ny = nextNum() ?: break
                    cx = if (cmd == 'm') cx + nx else nx
                    cy = if (cmd == 'm') cy + ny else ny
                    path.moveTo(tx(cx), ty(cy))
                    cmd = if (cmd == 'm') 'l' else 'L'
                }
                'L', 'l' -> {
                    val nx = nextNum() ?: break; val ny = nextNum() ?: break
                    cx = if (cmd == 'l') cx + nx else nx
                    cy = if (cmd == 'l') cy + ny else ny
                    path.lineTo(tx(cx), ty(cy))
                }
                'H', 'h' -> {
                    val nx = nextNum() ?: break
                    cx = if (cmd == 'h') cx + nx else nx
                    path.lineTo(tx(cx), ty(cy))
                }
                'V', 'v' -> {
                    val ny = nextNum() ?: break
                    cy = if (cmd == 'v') cy + ny else ny
                    path.lineTo(tx(cx), ty(cy))
                }
                'Q', 'q' -> {
                    val x1 = nextNum() ?: break; val y1 = nextNum() ?: break
                    val x2 = nextNum() ?: break; val y2 = nextNum() ?: break
                    val ax1 = if (cmd == 'q') cx + x1 else x1; val ay1 = if (cmd == 'q') cy + y1 else y1
                    cx = if (cmd == 'q') cx + x2 else x2; cy = if (cmd == 'q') cy + y2 else y2
                    path.quadTo(tx(ax1), ty(ay1), tx(cx), ty(cy))
                }
                'C', 'c' -> {
                    val x1 = nextNum() ?: break; val y1 = nextNum() ?: break
                    val x2 = nextNum() ?: break; val y2 = nextNum() ?: break
                    val x3 = nextNum() ?: break; val y3 = nextNum() ?: break
                    val ax1 = if (cmd == 'c') cx + x1 else x1; val ay1 = if (cmd == 'c') cy + y1 else y1
                    val ax2 = if (cmd == 'c') cx + x2 else x2; val ay2 = if (cmd == 'c') cy + y2 else y2
                    cx = if (cmd == 'c') cx + x3 else x3; cy = if (cmd == 'c') cy + y3 else y3
                    path.cubicTo(tx(ax1), ty(ay1), tx(ax2), ty(ay2), tx(cx), ty(cy))
                }
                else -> idx++
            }
        }
        return path
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        canvas.drawColor(Color.WHITE)

        if (insetTopPx > 0) {
            safeAreaPaint.color = topSafeAreaColor
            canvas.drawRect(0f, 0f, width.toFloat(), insetTopPx.toFloat(), safeAreaPaint)
        }
        if (insetBottomPx > 0) {
            safeAreaPaint.color = bottomSafeAreaColor
            canvas.drawRect(
                0f,
                (height - insetBottomPx).toFloat(),
                width.toFloat(),
                height.toFloat(),
                safeAreaPaint
            )
        }

        val activeDev = devFrame
        val handle = engineHandle
        if (activeDev == null && handle == 0L) {
            textPaint.color = if (nativeLoadError != null) Color.rgb(185, 28, 28) else Color.rgb(100, 116, 139)
            textPaint.textSize = 15f * density
            textPaint.typeface = Typeface.DEFAULT
            val msg = nativeLoadError ?: "Loading PingNative..."
            canvas.drawText(msg, 24f * density, insetTopPx + 48f * density, textPaint)
            return
        }

        val drawT0Ns = if (perfFrameRecording) System.nanoTime() else 0L
        canvas.save()
        canvas.translate(insetLeftPx.toFloat(), insetTopPx.toFloat())
        canvas.scale(density, density)

        if (activeDev != null) {
            var clipDepth = 0
            for (cmd in activeDev.commands) {
                when (cmd) {
                    is DevDrawCmd.FillRect ->
                        drawFillRect(canvas, cmd.x, cmd.y, cmd.w, cmd.h, cmd.radius, cmd.argb)
                    is DevDrawCmd.StrokeRect ->
                        drawStrokeRect(canvas, cmd.x, cmd.y, cmd.w, cmd.h, cmd.radius, cmd.strokeWidth, cmd.argb)
                    is DevDrawCmd.DrawText -> drawTextCommand(
                        canvas, cmd.x, cmd.y, cmd.boxX, cmd.boxY, cmd.boxW, cmd.boxH,
                        cmd.centerX, cmd.centerY, cmd.fontSize, cmd.bold, cmd.argb, cmd.fontFamily, cmd.text
                    )
                    is DevDrawCmd.PushClip -> {
                        canvas.save()
                        canvas.clipRect(cmd.x, cmd.y, cmd.x + cmd.w, cmd.y + cmd.h)
                        clipDepth++
                    }
                    is DevDrawCmd.PopClip -> {
                        if (clipDepth > 0) {
                            canvas.restore()
                            clipDepth--
                        }
                    }
                    is DevDrawCmd.DrawImage ->
                        drawImageCommand(canvas, cmd.x, cmd.y, cmd.w, cmd.h, cmd.radius, cmd.src)
                    is DevDrawCmd.DrawSvg ->
                        drawSvgCommand(canvas, cmd.x, cmd.y, cmd.w, cmd.h, cmd.markup)
                }
            }
            while (clipDepth > 0) {
                canvas.restore()
                clipDepth--
            }
        } else {
            val count = PingNativeBridge.nativeCommandCount(handle)
            Log.d(tag, "onDraw frame commands=$count density=$density safeTopPx=$insetTopPx")
            var clipDepth = 0
            for (i in 0 until count) {
                val kind = PingNativeBridge.nativeCommandKind(handle, i)
                PingNativeBridge.nativeCommandMetrics(handle, i, metricsBuf)
                val x = metricsBuf[0]
                val y = metricsBuf[1]
                val w = metricsBuf[2]
                val h = metricsBuf[3]
                val radius = metricsBuf[4]
                val strokeWidth = metricsBuf[5]
                val fontSize = metricsBuf[6]
                val argb = PingNativeBridge.nativeCommandColor(handle, i)

                when (kind) {
                    0 -> drawFillRect(canvas, x, y, w, h, radius, argb)
                    1 -> drawStrokeRect(canvas, x, y, w, h, radius, strokeWidth, argb)
                    2 -> {
                        val text = PingNativeBridge.nativeCommandText(handle, i) ?: continue
                        val bold = PingNativeBridge.nativeCommandBold(handle, i)
                        val fontFamily = PingNativeBridge.nativeCommandFontFamily(handle, i)
                        drawTextCommand(
                            canvas, x, y,
                            metricsBuf[7], metricsBuf[8], metricsBuf[9], metricsBuf[10],
                            metricsBuf[11] > 0.5f, metricsBuf[12] > 0.5f,
                            fontSize, bold, argb, fontFamily, text
                        )
                    }
                    3 -> {
                        canvas.save()
                        canvas.clipRect(x, y, x + w, y + h)
                        clipDepth++
                    }
                    4 -> {
                        if (clipDepth > 0) {
                            canvas.restore()
                            clipDepth--
                        }
                    }
                    5 -> {
                        val src = PingNativeBridge.nativeCommandText(handle, i) ?: continue
                        drawImageCommand(canvas, x, y, w, h, radius, src)
                    }
                    6 -> {
                        val markup = PingNativeBridge.nativeCommandText(handle, i) ?: continue
                        drawSvgCommand(canvas, x, y, w, h, markup)
                    }
                }
            }
            while (clipDepth > 0) {
                canvas.restore()
                clipDepth--
            }
        }

        canvas.restore()
        if (perfFrameRecording && drawT0Ns != 0L) {
            val dtMs = (System.nanoTime() - drawT0Ns) / 1_000_000.0
            synchronized(perfDrawSamplesMs) {
                perfDrawSamplesMs.add(dtMs)
            }
        }
    }

    @Volatile
    private var perfFrameRecording: Boolean = false
    private val perfDrawSamplesMs = ArrayList<Double>()

    internal data class DisplayPerfReport(
        val frames: Int,
        val vsyncCallbacks: Int,
        val elapsedMs: Double,
        val actualFps: Double,
        val avgDrawMs: Double,
        val p95DrawMs: Double,
        val droppedFrames: Int,
    )

    internal fun measureDisplayPresentationForTest(durationMs: Long): DisplayPerfReport {
        synchronized(perfDrawSamplesMs) {
            perfDrawSamplesMs.clear()
        }
        val vsyncDeltasMs = ArrayList<Double>()
        val done = CountDownLatch(1)
        var startNs = 0L
        var lastVsyncNs = 0L

        post {
            perfFrameRecording = true
            val choreographer = Choreographer.getInstance()
            val cb = object : Choreographer.FrameCallback {
                override fun doFrame(frameTimeNanos: Long) {
                    if (startNs == 0L) {
                        startNs = frameTimeNanos
                        lastVsyncNs = frameTimeNanos
                    } else {
                        vsyncDeltasMs.add((frameTimeNanos - lastVsyncNs) / 1_000_000.0)
                        lastVsyncNs = frameTimeNanos
                    }
                    invalidate()
                    val elapsedMs = (frameTimeNanos - startNs) / 1_000_000.0
                    if (elapsedMs < durationMs.toDouble()) {
                        choreographer.postFrameCallback(this)
                    } else {
                        perfFrameRecording = false
                        done.countDown()
                    }
                }
            }
            choreographer.postFrameCallback(cb)
        }
        done.await(durationMs + 5_000L, TimeUnit.MILLISECONDS)
        perfFrameRecording = false

        val draws = synchronized(perfDrawSamplesMs) { perfDrawSamplesMs.toList() }.sorted()
        val elapsedMs = if (lastVsyncNs > startNs) (lastVsyncNs - startNs) / 1_000_000.0 else durationMs.toDouble()
        val frames = draws.size
        val actualFps = if (elapsedMs > 0.0) (frames * 1000.0) / elapsedMs else 0.0
        val avgDrawMs = if (frames > 0) draws.sum() / frames else 0.0
        val p95DrawMs = if (frames > 0) draws[((frames - 1) * 95) / 100] else 0.0
        val dropped = vsyncDeltasMs.count { it > 25.0 }
        Log.i(
            tag,
            "ANDROID_DISPLAY_PERF frames=$frames vsyncs=${vsyncDeltasMs.size} elapsed_ms=${"%.2f".format(elapsedMs)} actual_fps=${"%.2f".format(actualFps)} avg_draw_ms=${"%.2f".format(avgDrawMs)} p95_draw_ms=${"%.2f".format(p95DrawMs)} dropped_frames=$dropped"
        )
        return DisplayPerfReport(frames, vsyncDeltasMs.size, elapsedMs, actualFps, avgDrawMs, p95DrawMs, dropped)
    }

    internal fun collectRenderedTextsForTest(): List<String> {
        val handle = engineHandle
        if (handle == 0L) return emptyList()
        val count = PingNativeBridge.nativeCommandCount(handle)
        val out = ArrayList<String>(count)
        for (i in 0 until count) {
            PingNativeBridge.nativeCommandText(handle, i)?.let { out.add(it) }
        }
        return out
    }

    internal fun findTextBoundsForTest(substring: String, exact: Boolean = false): RectF? {
        val handle = engineHandle
        if (handle == 0L) return null
        val count = PingNativeBridge.nativeCommandCount(handle)
        val buf = FloatArray(13)
        for (i in 0 until count) {
            val txt = PingNativeBridge.nativeCommandText(handle, i) ?: continue
            val matched = if (exact) txt.trim() == substring else txt.contains(substring)
            if (matched) {
                PingNativeBridge.nativeCommandMetrics(handle, i, buf)
                val bx = if (buf[9] > 1f) buf[7] else buf[0]
                val by = if (buf[10] > 1f) buf[8] else buf[1]
                val bw = if (buf[9] > 1f) buf[9] else buf[2].coerceAtLeast(40f)
                val bh = if (buf[10] > 1f) buf[10] else buf[3].coerceAtLeast(24f)
                return RectF(
                    insetLeftPx + bx * density,
                    insetTopPx + by * density,
                    insetLeftPx + (bx + bw) * density,
                    insetTopPx + (by + bh) * density,
                )
            }
        }
        return null
    }

    internal fun tapTextForTest(substring: String, exact: Boolean = false): Boolean {
        val bounds = findTextBoundsForTest(substring, exact) ?: return false
        val x = bounds.centerX()
        val y = bounds.centerY()
        val now = android.os.SystemClock.uptimeMillis()
        devFrame = null
        val down = MotionEvent.obtain(now, now, MotionEvent.ACTION_DOWN, x, y, 0)
        val up = MotionEvent.obtain(now, now + 20, MotionEvent.ACTION_UP, x, y, 0)
        onTouchEvent(down)
        onTouchEvent(up)
        down.recycle()
        up.recycle()
        return true
    }

    internal fun isEngineReadyForTest(): Boolean = engineHandle != 0L

    internal fun hasFocusedInputForTest(): Boolean =
        engineHandle != 0L && PingNativeBridge.nativeHasFocusedInput(engineHandle)

    private var cachedA11yProvider: android.view.accessibility.AccessibilityNodeProvider? = null

    override fun getAccessibilityNodeProvider(): android.view.accessibility.AccessibilityNodeProvider {
        val existing = cachedA11yProvider
        if (existing != null) return existing
        val provider = object : android.view.accessibility.AccessibilityNodeProvider() {
            override fun createAccessibilityNodeInfo(virtualViewId: Int): android.view.accessibility.AccessibilityNodeInfo? {
                val handle = engineHandle
                val density = resources.displayMetrics.density.coerceAtLeast(1f)
                val items = parseAccessibilityNodes(handle)
                if (virtualViewId == HOST_VIEW_ID) {
                    val info = android.view.accessibility.AccessibilityNodeInfo.obtain(this@PingNativeSurfaceView)
                    info.className = "dev.pingnative.PingNativeSurfaceView"
                    info.packageName = context.packageName
                    for (idx in items.indices) {
                        info.addChild(this@PingNativeSurfaceView, idx + 1)
                    }
                    return info
                }
                val idx = virtualViewId - 1
                if (idx < 0 || idx >= items.size) return null
                val item = items[idx]
                val info = android.view.accessibility.AccessibilityNodeInfo.obtain()
                info.setSource(this@PingNativeSurfaceView, virtualViewId)
                info.setParent(this@PingNativeSurfaceView)
                info.packageName = context.packageName
                info.className = when (item.role) {
                    "Button", "Hyperlink" -> "android.widget.Button"
                    "Edit" -> "android.widget.EditText"
                    "List" -> "android.widget.ListView"
                    "DataGrid" -> "android.widget.GridView"
                    else -> "android.widget.TextView"
                }
                info.contentDescription = item.name
                info.text = item.name
                info.isClickable = item.clickable
                info.isFocusable = item.clickable || item.role == "Edit" || item.role == "ListItem"
                info.isFocused = item.focused
                if (item.clickable) {
                    info.addAction(android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK)
                }
                if (item.role == "List" && item.setSize > 0) {
                    info.collectionInfo = android.view.accessibility.AccessibilityNodeInfo.CollectionInfo.obtain(item.setSize, 1, false)
                } else if (item.role == "ListItem" && item.posInSet > 0) {
                    info.collectionItemInfo = android.view.accessibility.AccessibilityNodeInfo.CollectionItemInfo.obtain(item.posInSet - 1, 1, 0, 1, false)
                }
                val bounds = android.graphics.Rect(
                    (item.x * density).toInt(),
                    (item.y * density).toInt(),
                    ((item.x + item.w) * density).toInt(),
                    ((item.y + item.h) * density).toInt()
                )
                info.setBoundsInParent(bounds)
                val loc = IntArray(2)
                getLocationOnScreen(loc)
                info.setBoundsInScreen(android.graphics.Rect(bounds.left + loc[0], bounds.top + loc[1], bounds.right + loc[0], bounds.bottom + loc[1]))
                return info
            }

            override fun performAction(virtualViewId: Int, action: Int, arguments: android.os.Bundle?): Boolean {
                if (action == android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK && virtualViewId > 0) {
                    val items = parseAccessibilityNodes(engineHandle)
                    val idx = virtualViewId - 1
                    if (idx in items.indices) {
                        val item = items[idx]
                        if (PingNativeBridge.nativeTouchDown(engineHandle, item.x + item.w / 2f, item.y + item.h / 2f)) {
                            invalidate()
                            return true
                        }
                    }
                }
                return false
            }
        }
        cachedA11yProvider = provider
        return provider
    }

    private data class A11yItem(
        val id: Int,
        val role: String,
        val name: String,
        val x: Float,
        val y: Float,
        val w: Float,
        val h: Float,
        val focused: Boolean,
        val clickable: Boolean,
        val posInSet: Int,
        val setSize: Int,
    )

    private fun parseAccessibilityNodes(handle: Long): List<A11yItem> {
        if (handle == 0L) return emptyList()
        return try {
            val raw = PingNativeBridge.nativeAccessibilityJson(handle)
            val arr = org.json.JSONArray(raw)
            val out = ArrayList<A11yItem>(arr.length())
            for (i in 0 until arr.length()) {
                val obj = arr.getJSONObject(i)
                out.add(
                    A11yItem(
                        id = obj.optInt("id"),
                        role = obj.optString("role", "Text"),
                        name = obj.optString("name", ""),
                        x = obj.optDouble("x", 0.0).toFloat(),
                        y = obj.optDouble("y", 0.0).toFloat(),
                        w = obj.optDouble("w", 0.0).toFloat(),
                        h = obj.optDouble("h", 0.0).toFloat(),
                        focused = obj.optBoolean("focused", false),
                        clickable = obj.optBoolean("clickable", false),
                        posInSet = obj.optInt("posInSet", 0),
                        setSize = obj.optInt("setSize", 0),
                    )
                )
            }
            out
        } catch (_: Throwable) {
            emptyList()
        }
    }

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        viewDestroyed = true
        devStopRequested = true
        devPollThread?.interrupt()
        devPollThread = null
        devTouchExecutor.shutdownNow()
        imageExecutor.shutdownNow()
        engineInitExecutor.shutdownNow()
        PingNativeNativeFeatures.cleanup()
        if (engineHandle != 0L) {
            PingNativeBridge.nativeDestroy(engineHandle)
            engineHandle = 0L
        }
    }
}
