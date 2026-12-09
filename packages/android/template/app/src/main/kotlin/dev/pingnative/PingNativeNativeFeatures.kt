package dev.pingnative

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.app.Dialog
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.bluetooth.BluetoothManager
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanResult
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.provider.ContactsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.provider.Settings
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.WebChromeClient
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File
import java.security.KeyStore
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

data class NativeTelemetrySnapshot(
    val batteryLevel: Float,
    val batteryCharging: Boolean,
    val networkConnected: Boolean,
    val networkType: String,
    val clipboardText: String,
)

object PingNativeNativeFeatures {
    private const val TAG = "PingNativeNative"
    private const val NOTIFICATION_CHANNEL_ID = "pingnative_default_channel"
    private const val REQ_FILE_PICK = 9201
    private const val REQ_FILE_SAVE = 9202
    private const val REQ_DIR_PICK = 9203
    private const val REQ_CAMERA_CAPTURE = 9204
    private const val REQ_VIDEO_CAPTURE = 9205
    private const val REQ_DEVICE_CREDENTIAL = 9206
    private const val REQ_PERM_BASE = 9300

    private var torchEnabled = false
    private val mainHandler = Handler(Looper.getMainLooper())
    private val bgExecutor = Executors.newCachedThreadPool()
    private val activeBackgroundTasks = ConcurrentHashMap<String, Boolean>()

    private var mediaPlayer: MediaPlayer? = null
    private var mediaRecorder: MediaRecorder? = null
    private var activeRecordingFile: File? = null
    private var recordingStartMs: Long = 0L

    private var pendingActivityRequestCode: Int = 0
    private var pendingActivityCallback: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)? = null
    private val pendingPermCallbacks = ConcurrentHashMap<Int, Pair<String, (ok: Boolean, valueText: String, errorText: String?) -> Unit>>()
    private var nextPermReqCode = REQ_PERM_BASE

    fun cleanup() {
        try {
            mediaPlayer?.stop()
            mediaPlayer?.release()
        } catch (_: Exception) {
        }
        mediaPlayer = null
        try {
            mediaRecorder?.stop()
            mediaRecorder?.release()
        } catch (_: Exception) {
        }
        mediaRecorder = null
        activeRecordingFile = null
        activeBackgroundTasks.clear()
        pendingActivityCallback = null
        pendingPermCallbacks.clear()
    }

    fun collectTelemetry(context: Context): NativeTelemetrySnapshot {
        val (battLevel, battCharging) = readBattery(context)
        val (netConnected, netType) = readNetwork(context)
        return NativeTelemetrySnapshot(
            batteryLevel = battLevel,
            batteryCharging = battCharging,
            networkConnected = netConnected,
            networkType = netType,
            clipboardText = "",
        )
    }

    private fun readBattery(context: Context): Pair<Float, Boolean> {
        return try {
            val status = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
            val level = status?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
            val scale = status?.getIntExtra(BatteryManager.EXTRA_SCALE, 100) ?: 100
            val plugged = status?.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) ?: 0
            val pct = if (level >= 0 && scale > 0) level.toFloat() / scale.toFloat() else 1.0f
            Pair(pct.coerceIn(0f, 1f), plugged != 0)
        } catch (_: Exception) {
            Pair(1.0f, true)
        }
    }

    private fun readNetwork(context: Context): Pair<Boolean, String> {
        return try {
            val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
                ?: return Pair(false, "unknown")
            val net = cm.activeNetwork ?: return Pair(false, "none")
            val caps = cm.getNetworkCapabilities(net) ?: return Pair(false, "none")
            val type = when {
                caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "wifi"
                caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "cellular"
                caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "ethernet"
                else -> "unknown"
            }
            val connected = caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            Pair(connected, type)
        } catch (_: Exception) {
            Pair(true, "unknown")
        }
    }

    private fun readClipboard(context: Context): String {
        return try {
            val cb = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
            cb?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
                ?: ""
        } catch (_: Exception) {
            ""
        }
    }

    private fun parseKeyAndValue(arg: String): Pair<String, String> {
        val trimmed = arg.trim()
        if (trimmed.startsWith("{")) {
            try {
                val obj = JSONObject(trimmed)
                val argsArr = obj.optJSONArray("args")
                if (argsArr != null && argsArr.length() >= 2) {
                    return Pair(argsArr.optString(0, ""), argsArr.optString(1, ""))
                }
                if (argsArr != null && argsArr.length() == 1) {
                    return Pair(argsArr.optString(0, ""), "")
                }
                return Pair(
                    obj.optString("key", obj.optString("title", "")),
                    obj.optString("value", obj.optString("body", "")),
                )
            } catch (_: Exception) {
            }
        }
        val parts = arg.split("|", limit = 2)
        return if (parts.size > 1) Pair(parts[0], parts[1]) else Pair(arg, "")
    }

    fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        val pending = pendingPermCallbacks.remove(requestCode) ?: return
        val granted = permissions.isNotEmpty() && grantResults.isNotEmpty() &&
            grantResults.all { it == PackageManager.PERMISSION_GRANTED }
        pending.second.invoke(true, if (granted) "granted" else "denied", null)
    }

    fun onActivityResult(context: Context, requestCode: Int, resultCode: Int, data: Intent?) {
        val cb = pendingActivityCallback ?: return
        if (requestCode != pendingActivityRequestCode) return
        pendingActivityCallback = null
        pendingActivityRequestCode = 0

        if (resultCode != Activity.RESULT_OK) {
            cb(false, "", "CANCELLED: User cancelled native dialog or capture")
            return
        }
        when (requestCode) {
            REQ_FILE_PICK -> {
                val arr = JSONArray()
                val clip = data?.clipData
                if (clip != null) {
                    for (i in 0 until clip.itemCount) {
                        clip.getItemAt(i)?.uri?.let { u -> arr.put(describeUri(context, u)) }
                    }
                } else {
                    data?.data?.let { u -> arr.put(describeUri(context, u)) }
                }
                cb(true, arr.toString(), null)
            }
            REQ_FILE_SAVE, REQ_DIR_PICK -> {
                val uriStr = data?.data?.toString()
                if (uriStr.isNullOrBlank()) {
                    cb(false, "", "CANCELLED: No path selected")
                } else {
                    cb(true, uriStr, null)
                }
            }
            REQ_CAMERA_CAPTURE -> {
                @Suppress("DEPRECATION")
                val bmp = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    data?.extras?.getParcelable("data", Bitmap::class.java)
                } else {
                    data?.extras?.get("data") as? Bitmap
                }
                if (bmp != null) {
                    val outFile = File(context.cacheDir, "pingnative_cam_${UUID.randomUUID()}.jpg")
                    ByteArrayOutputStream().use { bos ->
                        bmp.compress(Bitmap.CompressFormat.JPEG, 92, bos)
                        outFile.writeBytes(bos.toByteArray())
                    }
                    val obj = JSONObject()
                        .put("uri", outFile.absolutePath)
                        .put("width", bmp.width)
                        .put("height", bmp.height)
                        .put("format", "jpeg")
                        .put("mimeType", "image/jpeg")
                    cb(true, obj.toString(), null)
                } else if (data?.data != null) {
                    cb(true, describeUri(context, data.data!!).toString(), null)
                } else {
                    cb(false, "", "HARDWARE_ERROR: Camera returned empty image data")
                }
            }
            REQ_VIDEO_CAPTURE -> {
                val uriStr = data?.data?.toString()
                if (uriStr.isNullOrBlank()) {
                    cb(false, "", "HARDWARE_ERROR: Video capture returned empty URI")
                } else {
                    val obj = JSONObject()
                        .put("uri", uriStr)
                        .put("durationMs", 0)
                        .put("mimeType", "video/mp4")
                    cb(true, obj.toString(), null)
                }
            }
            REQ_DEVICE_CREDENTIAL -> cb(true, "verified", null)
        }
    }

    private fun describeUri(context: Context, uri: Uri): JSONObject {
        var name = uri.lastPathSegment ?: "file"
        var size = 0L
        val mime = context.contentResolver.getType(uri) ?: "application/octet-stream"
        try {
            context.contentResolver.query(uri, null, null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    val sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE)
                    if (nameIdx >= 0) name = cursor.getString(nameIdx) ?: name
                    if (sizeIdx >= 0) size = cursor.getLong(sizeIdx)
                }
            }
        } catch (_: Exception) {
        }
        return JSONObject()
            .put("name", name)
            .put("uri", uri.toString())
            .put("mimeType", mime)
            .put("sizeBytes", size)
    }

    fun dispatch(
        view: View,
        context: Context,
        module: String,
        method: String,
        arg: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)? = null,
    ) {
        Log.i(TAG, "native.$module.$method (argLen=${arg.length})")
        when (module) {
            "haptics" -> {
                when (method) {
                    "impact" -> {
                        view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                        vibrateMs(context, when (arg) { "heavy" -> 32L; "light" -> 10L; else -> 18L })
                    }
                    "notification" -> vibrateMs(context, 25L)
                    else -> view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                }
                onResult?.invoke(true, "true", null)
            }
            "vibration" -> {
                if (method == "cancel") {
                    cancelVibration(context)
                } else {
                    val ms = arg.toLongOrNull()?.coerceIn(10L, 5000L) ?: 200L
                    vibrateMs(context, ms)
                }
                onResult?.invoke(true, "true", null)
            }
            "toast" -> {
                val msg = arg.ifBlank { "PingNative" }
                val dur = if (arg.length > 60) Toast.LENGTH_LONG else Toast.LENGTH_SHORT
                Toast.makeText(context, msg, dur).show()
                onResult?.invoke(true, "true", null)
            }
            "dialog" -> {
                val act = context as? Activity
                if (act != null && !act.isFinishing) {
                    AlertDialog.Builder(act)
                        .setTitle(PingNativeAppConfig.APP_NAME)
                        .setMessage(arg.ifBlank { "Alert" })
                        .setPositiveButton("OK") { _, _ -> onResult?.invoke(true, "true", null) }
                        .show()
                } else {
                    onResult?.invoke(false, "false", "UNAVAILABLE: Dialog requires an active Activity")
                }
            }
            "clipboard" -> {
                if (method == "write") {
                    val cb = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                    cb?.setPrimaryClip(ClipData.newPlainText("PingNative", arg))
                    onResult?.invoke(true, "true", null)
                } else if (method == "read") {
                    onResult?.invoke(true, readClipboard(context), null)
                }
            }
            "battery" -> {
                val (pct, charging) = readBattery(context)
                val formatted = "${kotlin.math.round(pct * 100f).toInt()}% (${if (charging) "charging" else "battery"})"
                onResult?.invoke(true, formatted, null)
            }
            "network" -> {
                val (connected, netType) = readNetwork(context)
                onResult?.invoke(true, if (connected) "connected ($netType)" else "offline", null)
            }
            "fetch" -> handleFetch(method, arg, onResult)
            "webview" -> handleWebViewModal(context, method, arg, onResult)
            "secureStorage", "keystore" -> handleSecureStorage(context, method, arg, onResult)
            "filesystem" -> handleFilesystem(context, method, arg, onResult)
            "flashlight" -> {
                when (method) {
                    "turnOn" -> setTorch(context, true)
                    "turnOff" -> setTorch(context, false)
                    "toggle" -> setTorch(context, !torchEnabled)
                }
                onResult?.invoke(true, torchEnabled.toString(), null)
            }
            "share" -> {
                if (method == "canShare") {
                    onResult?.invoke(true, "true", null)
                    return
                }
                val (titleOrText, urlVal) = parseKeyAndValue(arg)
                val shareBody = if (urlVal.isNotBlank() && titleOrText.isNotBlank()) "$titleOrText\n$urlVal" else arg
                val intent = Intent(Intent.ACTION_SEND).apply {
                    type = "text/plain"
                    putExtra(Intent.EXTRA_TEXT, shareBody)
                    if (context !is Activity) addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
                val chooser = Intent.createChooser(intent, "Share")
                if (context !is Activity) chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                context.startActivity(chooser)
                onResult?.invoke(true, "true", null)
            }
            "camera" -> handleCamera(context, method, onResult)
            "videoRecorder" -> handleVideoRecorder(context, method, onResult)
            "microphone", "audioRecorder" -> handleMicrophone(context, method, onResult)
            "audioPlayer" -> handleAudioPlayer(method, arg, onResult)
            "geolocation" -> handleGeolocation(context, method, arg, onResult)
            "bluetooth", "bluetoothLE" -> handleBluetooth(context, module, method, onResult)
            "biometrics", "fingerprint" -> handleBiometrics(context, method, arg, onResult)
            "contacts" -> handleContacts(context, method, onResult)
            "filePicker" -> handleFilePicker(context, method, arg, onResult)
            "notifications", "localNotifications" -> handleNotifications(context, method, arg, onResult)
            "backgroundTask" -> handleBackgroundTask(method, arg, onResult)
            "accelerometer", "gyroscope", "magnetometer", "barometer", "proximity", "ambientLight", "motion", "orientation" ->
                handleSensor(context, module, method, onResult)
            "phone" -> {
                if (method == "dial" && arg.isNotBlank()) {
                    val intent = Intent(Intent.ACTION_DIAL, Uri.parse("tel:$arg"))
                    if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    context.startActivity(intent)
                }
                onResult?.invoke(true, "true", null)
            }
            "sms" -> {
                if (arg.isNotBlank()) {
                    val intent = Intent(Intent.ACTION_SENDTO, Uri.parse("smsto:$arg"))
                    if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    context.startActivity(intent)
                }
                onResult?.invoke(true, "true", null)
            }
            "email" -> {
                val intent = Intent(Intent.ACTION_SENDTO, Uri.parse("mailto:$arg"))
                if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                context.startActivity(intent)
                onResult?.invoke(true, "true", null)
            }
            "maps" -> {
                val uri = if (arg.isNotBlank()) Uri.parse("geo:0,0?q=${Uri.encode(arg)}") else Uri.parse("geo:0,0")
                val intent = Intent(Intent.ACTION_VIEW, uri)
                if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                context.startActivity(intent)
                onResult?.invoke(true, "true", null)
            }
            "deepLinks" -> {
                if (method == "openUrl" && arg.isNotBlank()) {
                    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(arg))
                    if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    context.startActivity(intent)
                }
                onResult?.invoke(true, "true", null)
            }
            "app" -> {
                when (method) {
                    "openSettings" -> {
                        val intent = Intent(
                            Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                            Uri.fromParts("package", context.packageName, null),
                        )
                        if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                        context.startActivity(intent)
                    }
                    "exit" -> (context as? Activity)?.finish()
                }
                onResult?.invoke(true, "true", null)
            }
            "permissions" -> handlePermissions(context, method, arg, onResult)
            else -> onResult?.invoke(false, "", "UNSUPPORTED: Unknown Android native module $module.$method")
        }
    }

    private fun handleFetch(
        method: String,
        arg: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        bgExecutor.execute {
            try {
                val trimmed = arg.trim()
                var httpMethod = "GET"
                var urlStr = trimmed
                var reqBody = ""
                var timeoutMs = 10_000
                val customHeaders = mutableMapOf<String, String>()
                if (trimmed.startsWith("{")) {
                    val json = JSONObject(trimmed)
                    urlStr = json.optString("url", "").trim()
                    httpMethod = json.optString("method", "GET").trim().uppercase().ifEmpty { "GET" }
                    reqBody = json.optString("body", "")
                    val argsArr = json.optJSONArray("args")
                    if (urlStr.isEmpty() && argsArr != null && argsArr.length() > 0) {
                        when (argsArr.length()) {
                            1 -> urlStr = argsArr.optString(0, "").trim()
                            2 -> {
                                httpMethod = "POST"
                                urlStr = argsArr.optString(0, "").trim()
                                reqBody = argsArr.optString(1, "")
                            }
                            else -> {
                                httpMethod = argsArr.optString(0, "GET").trim().uppercase().ifEmpty { "GET" }
                                urlStr = argsArr.optString(1, "").trim()
                                reqBody = argsArr.optString(2, "")
                            }
                        }
                    }
                    timeoutMs = json.optInt("timeoutMs", 10_000).coerceIn(200, 60_000)
                    json.optJSONObject("headers")?.let { hdrObj ->
                        val keys = hdrObj.keys()
                        while (keys.hasNext()) {
                            val k = keys.next()
                            customHeaders[k] = hdrObj.optString(k, "")
                        }
                    }
                } else {
                    val parts = arg.split("|", limit = 3)
                    httpMethod = when (parts.size) {
                        3 -> parts[0].trim().uppercase()
                        2 -> "POST"
                        else -> "GET"
                    }
                    urlStr = when (parts.size) {
                        3 -> parts[1].trim()
                        2 -> parts[0].trim()
                        else -> trimmed
                    }
                    reqBody = when (parts.size) {
                        3 -> parts[2]
                        2 -> parts[1]
                        else -> ""
                    }
                }
                fun executeRequest(targetUrl: String): Pair<Int, String> {
                    val conn = (java.net.URL(targetUrl).openConnection() as java.net.HttpURLConnection).apply {
                        requestMethod = httpMethod
                        connectTimeout = timeoutMs
                        readTimeout = timeoutMs
                        var hasContentType = false
                        for ((k, v) in customHeaders) {
                            if (k.equals("content-type", ignoreCase = true)) hasContentType = true
                            setRequestProperty(k, v)
                        }
                        if (reqBody.isNotEmpty() && httpMethod != "GET" && httpMethod != "HEAD") {
                            doOutput = true
                            if (!hasContentType) {
                                setRequestProperty("Content-Type", "application/json")
                            }
                            outputStream.use { it.write(reqBody.toByteArray(Charsets.UTF_8)) }
                        }
                    }
                    val code = conn.responseCode
                    val stream = if (code in 200..399) conn.inputStream else (conn.errorStream ?: conn.inputStream)
                    val text = stream?.bufferedReader()?.use { it.readText() } ?: ""
                    conn.disconnect()
                    return Pair(code, text)
                }

                val (code, text) = try {
                    executeRequest(urlStr)
                } catch (ce: java.net.ConnectException) {
                    val emuUrl = urlStr
                        .replace("://localhost:", "://10.0.2.2:")
                        .replace("://127.0.0.1:", "://10.0.2.2:")
                    if (emuUrl != urlStr) {
                        executeRequest(emuUrl)
                    } else {
                        throw ce
                    }
                }
                if (method == "response") {
                    val respObj = JSONObject()
                        .put("__type", "Response")
                        .put("ok", code in 200..399)
                        .put("status", code)
                        .put("statusText", if (code in 200..399) "OK" else "HTTP $code")
                        .put("body", text)
                    val parsedData: Any = try {
                        org.json.JSONTokener(text.trim()).nextValue() ?: JSONObject.NULL
                    } catch (_: Exception) {
                        JSONObject.NULL
                    }
                    respObj.put("data", parsedData)
                    onResult?.invoke(true, respObj.toString(), null)
                } else if (code >= 400) {
                    onResult?.invoke(false, "", "HTTP $code: $text")
                } else {
                    onResult?.invoke(true, text, null)
                }
            } catch (e: java.net.SocketTimeoutException) {
                onResult?.invoke(false, "", "TIMEOUT: ${e.message ?: "Request timed out"}")
            } catch (e: Exception) {
                onResult?.invoke(false, "", e.message ?: "Network error")
            }
        }
    }

    private fun handleFilesystem(
        context: Context,
        method: String,
        arg: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        val root = File(context.filesDir, "files").apply { mkdirs() }
        fun safeFile(rel: String): File? {
            val target = File(root, rel.trim()).canonicalFile
            val rootCanon = root.canonicalFile
            return if (target.path == rootCanon.path || target.path.startsWith(rootCanon.path + File.separator)) {
                target
            } else {
                null
            }
        }
        when (method) {
            "writeFile" -> {
                val (rel, data) = parseKeyAndValue(arg)
                val f = safeFile(rel)
                if (f == null) {
                    onResult?.invoke(false, "false", "INVALID_ARGUMENT: Path outside app files dir")
                } else {
                    f.parentFile?.mkdirs()
                    f.writeText(data)
                    onResult?.invoke(true, "true", null)
                }
            }
            "readFile" -> {
                val f = safeFile(arg)
                if (f == null || !f.exists()) {
                    onResult?.invoke(false, "", "HARDWARE_ERROR: File not found")
                } else {
                    onResult?.invoke(true, f.readText(), null)
                }
            }
            "deleteFile" -> {
                val f = safeFile(arg)
                if (f == null) {
                    onResult?.invoke(false, "false", "INVALID_ARGUMENT")
                } else {
                    val ok = if (f.isDirectory) f.deleteRecursively() else f.delete()
                    onResult?.invoke(ok, ok.toString(), null)
                }
            }
            "exists" -> {
                val ok = safeFile(arg)?.exists() == true
                onResult?.invoke(true, ok.toString(), null)
            }
            "listDir" -> {
                val dir = if (arg.isBlank()) root else safeFile(arg)
                val list = dir?.list()?.sorted()?.joinToString(", ") ?: ""
                onResult?.invoke(true, list, null)
            }
        }
    }

    private fun handleCamera(
        context: Context,
        method: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        if (method == "hasFlash") {
            val cm = context.getSystemService(Context.CAMERA_SERVICE) as? CameraManager
            val hasFlash = try {
                cm?.cameraIdList?.any { id ->
                    cm.getCameraCharacteristics(id).get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true
                } == true
            } catch (_: Exception) {
                false
            }
            onResult?.invoke(true, hasFlash.toString(), null)
            return
        }
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            onResult?.invoke(false, "", "PERMISSION_DENIED: Android CAMERA permission not granted")
            return
        }
        val act = context as? Activity
        if (act == null || act.isFinishing) {
            onResult?.invoke(false, "", "UNAVAILABLE: Camera capture requires an active Android Activity")
            return
        }
        val intent = Intent(MediaStore.ACTION_IMAGE_CAPTURE)
        if (intent.resolveActivity(context.packageManager) == null) {
            onResult?.invoke(false, "", "UNAVAILABLE: No Android camera capture handler available")
            return
        }
        pendingActivityRequestCode = REQ_CAMERA_CAPTURE
        pendingActivityCallback = onResult
        @Suppress("DEPRECATION")
        act.startActivityForResult(intent, REQ_CAMERA_CAPTURE)
    }

    private fun handleVideoRecorder(
        context: Context,
        method: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        if (method == "stop") {
            onResult?.invoke(true, "true", null)
            return
        }
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            onResult?.invoke(false, "", "PERMISSION_DENIED: Android CAMERA permission not granted")
            return
        }
        val act = context as? Activity
        if (act == null || act.isFinishing) {
            onResult?.invoke(false, "", "UNAVAILABLE: Video capture requires an active Android Activity")
            return
        }
        val intent = Intent(MediaStore.ACTION_VIDEO_CAPTURE)
        pendingActivityRequestCode = REQ_VIDEO_CAPTURE
        pendingActivityCallback = onResult
        @Suppress("DEPRECATION")
        act.startActivityForResult(intent, REQ_VIDEO_CAPTURE)
    }

    private fun handleMicrophone(
        context: Context,
        method: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        if (method == "stop") {
            val rec = mediaRecorder
            val file = activeRecordingFile
            if (rec == null) {
                onResult?.invoke(false, "", "INVALID_ARGUMENT: No active microphone recording")
                return
            }
            try {
                rec.stop()
                rec.release()
                val dur = (System.currentTimeMillis() - recordingStartMs).coerceAtLeast(0L)
                val obj = JSONObject()
                    .put("uri", file?.absolutePath ?: "")
                    .put("durationMs", dur)
                    .put("mimeType", "audio/mp4")
                    .put("sizeBytes", file?.length() ?: 0L)
                mediaRecorder = null
                activeRecordingFile = null
                onResult?.invoke(true, obj.toString(), null)
            } catch (e: Exception) {
                mediaRecorder = null
                onResult?.invoke(false, "", "HARDWARE_ERROR: ${e.message}")
            }
            return
        }
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            onResult?.invoke(false, "", "PERMISSION_DENIED: Android RECORD_AUDIO permission not granted")
            return
        }
        try {
            val out = File(context.cacheDir, "pingnative_rec_${UUID.randomUUID()}.m4a")
            @Suppress("DEPRECATION")
            val rec = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) MediaRecorder(context) else MediaRecorder()
            rec.setAudioSource(MediaRecorder.AudioSource.MIC)
            rec.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            rec.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
            rec.setOutputFile(out.absolutePath)
            rec.prepare()
            rec.start()
            mediaRecorder = rec
            activeRecordingFile = out
            recordingStartMs = System.currentTimeMillis()
            onResult?.invoke(true, "true", null)
        } catch (e: Exception) {
            onResult?.invoke(false, "", "HARDWARE_ERROR: ${e.message}")
        }
    }

    private fun handleAudioPlayer(
        method: String,
        arg: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        try {
            when (method) {
                "play" -> {
                    val uriText = arg.trim()
                    if (uriText.isEmpty()) {
                        val mp = mediaPlayer
                        if (mp == null) {
                            onResult?.invoke(false, "", "INVALID_ARGUMENT: Audio URI is required")
                        } else {
                            mp.start()
                            onResult?.invoke(true, "true", null)
                        }
                        return
                    }
                    val f = File(uriText)
                    if (!uriText.startsWith("http") && !uriText.startsWith("content://") && !f.exists()) {
                        onResult?.invoke(false, "", "INVALID_ARGUMENT: Audio file not found at $uriText")
                        return
                    }
                    mediaPlayer?.release()
                    val mp = MediaPlayer().apply {
                        setAudioAttributes(
                            AudioAttributes.Builder()
                                .setUsage(AudioAttributes.USAGE_MEDIA)
                                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                                .build(),
                        )
                        setDataSource(uriText)
                        prepare()
                        start()
                    }
                    mediaPlayer = mp
                    onResult?.invoke(true, "true", null)
                }
                "pause" -> {
                    mediaPlayer?.pause()
                    onResult?.invoke(true, "true", null)
                }
                "stop" -> {
                    mediaPlayer?.stop()
                    mediaPlayer?.release()
                    mediaPlayer = null
                    onResult?.invoke(true, "true", null)
                }
                "seek" -> {
                    val ms = ((arg.trim().toDoubleOrNull() ?: 0.0) * 1000.0).toInt().coerceAtLeast(0)
                    mediaPlayer?.seekTo(ms)
                    onResult?.invoke(true, "true", null)
                }
                "setVolume" -> {
                    val v = (arg.trim().toFloatOrNull() ?: 1.0f).coerceIn(0f, 1f)
                    mediaPlayer?.setVolume(v, v)
                    onResult?.invoke(true, "true", null)
                }
                else -> onResult?.invoke(false, "", "UNSUPPORTED: Unknown audioPlayer.$method")
            }
        } catch (e: Exception) {
            onResult?.invoke(false, "", "HARDWARE_ERROR: ${e.message}")
        }
    }

    @SuppressLint("MissingPermission")
    private fun handleGeolocation(
        context: Context,
        method: String,
        arg: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        if (method != "getCurrentPosition") {
            onResult?.invoke(false, "", "UNSUPPORTED: geolocation.$method")
            return
        }
        val fine = ContextCompat.checkSelfPermission(context, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
        val coarse = ContextCompat.checkSelfPermission(context, Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED
        if (!fine && !coarse) {
            onResult?.invoke(false, "", "PERMISSION_DENIED: Android location permission not granted")
            return
        }
        val lm = context.getSystemService(Context.LOCATION_SERVICE) as? LocationManager
        if (lm == null) {
            onResult?.invoke(false, "", "UNAVAILABLE: Android LocationManager unavailable")
            return
        }
        val provider = when {
            lm.isProviderEnabled(LocationManager.GPS_PROVIDER) -> LocationManager.GPS_PROVIDER
            lm.isProviderEnabled(LocationManager.NETWORK_PROVIDER) -> LocationManager.NETWORK_PROVIDER
            else -> {
                onResult?.invoke(false, "", "UNAVAILABLE: Location providers disabled")
                return
            }
        }
        val done = AtomicBoolean(false)
        val listener = object : LocationListener {
            override fun onLocationChanged(loc: Location) {
                if (!done.compareAndSet(false, true)) return
                lm.removeUpdates(this)
                val obj = JSONObject()
                    .put("latitude", loc.latitude)
                    .put("longitude", loc.longitude)
                    .put("accuracy", loc.accuracy.toDouble())
                    .put("altitude", loc.altitude)
                    .put("speed", loc.speed.toDouble())
                    .put("timestamp", loc.time)
                onResult?.invoke(true, obj.toString(), null)
            }
            @Deprecated("Deprecated in Java")
            override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) {}
        }
        lm.requestLocationUpdates(provider, 0L, 0f, listener, Looper.getMainLooper())
        val timeoutMs = arg.trim().toLongOrNull()?.coerceIn(500L, 15_000L) ?: 5_000L
        mainHandler.postDelayed({
            if (done.compareAndSet(false, true)) {
                lm.removeUpdates(listener)
                onResult?.invoke(false, "", "TIMEOUT: Timed out waiting for Android location fix")
            }
        }, timeoutMs)
    }

    @SuppressLint("MissingPermission")
    private fun handleBluetooth(
        context: Context,
        module: String,
        method: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        val bm = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
        val adapter = bm?.adapter
        if (method == "isEnabled") {
            onResult?.invoke(true, (adapter?.isEnabled == true).toString(), null)
            return
        }
        if (adapter == null) {
            onResult?.invoke(false, "", "UNAVAILABLE: Bluetooth hardware unavailable")
            return
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.BLUETOOTH_SCAN) != PackageManager.PERMISSION_GRANTED
        ) {
            onResult?.invoke(false, "", "PERMISSION_DENIED: Android BLUETOOTH_SCAN permission required")
            return
        }
        if (!adapter.isEnabled) {
            onResult?.invoke(false, "", "UNAVAILABLE: Bluetooth adapter powered off")
            return
        }
        if (method != "scan") {
            onResult?.invoke(false, "", "UNSUPPORTED: $module.$method requires paired device channel")
            return
        }
        val scanner = adapter.bluetoothLeScanner
        if (scanner == null) {
            onResult?.invoke(false, "", "UNAVAILABLE: BluetoothLeScanner unavailable")
            return
        }
        val found = ConcurrentHashMap<String, JSONObject>()
        val cb = object : ScanCallback() {
            override fun onScanResult(callbackType: Int, result: ScanResult) {
                val dev = result.device ?: return
                val addr = dev.address ?: return
                found[addr] = JSONObject()
                    .put("id", addr)
                    .put("name", result.scanRecord?.deviceName ?: dev.name ?: "BLE Device")
                    .put("rssi", result.rssi)
                    .put("connected", false)
            }
        }
        scanner.startScan(cb)
        mainHandler.postDelayed({
            try {
                scanner.stopScan(cb)
            } catch (_: Exception) {
            }
            val arr = JSONArray()
            found.values.forEach { arr.put(it) }
            onResult?.invoke(true, arr.toString(), null)
        }, 1500L)
    }

    private fun handleBiometrics(
        context: Context,
        method: String,
        arg: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        val hasHw = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            try {
                val bmgr = context.getSystemService(BiometricManager::class.java)
                @Suppress("DEPRECATION")
                bmgr?.canAuthenticate() == BiometricManager.BIOMETRIC_SUCCESS
            } catch (_: SecurityException) {
                false
            }
        } else {
            context.packageManager.hasSystemFeature(PackageManager.FEATURE_FINGERPRINT)
        }
        if (method == "getBiometryType") {
            onResult?.invoke(true, if (hasHw) "fingerprint" else "none", null)
            return
        }
        if (method != "authenticate") {
            onResult?.invoke(false, "", "UNSUPPORTED: biometrics.$method")
            return
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P && hasHw) {
            val prompt = BiometricPrompt.Builder(context)
                .setTitle(PingNativeAppConfig.APP_NAME)
                .setSubtitle(arg.ifBlank { "Authenticate to continue" })
                .setNegativeButton("Cancel", context.mainExecutor) { _, _ ->
                    onResult?.invoke(false, "", "CANCELLED: Biometric authentication cancelled")
                }
                .build()
            prompt.authenticate(
                CancellationSignal(),
                context.mainExecutor,
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult?) {
                        onResult?.invoke(true, "verified", null)
                    }
                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) {
                        val prefix = if (errorCode == BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED) "CANCELLED" else "PERMISSION_DENIED"
                        onResult?.invoke(false, "", "$prefix: ${errString ?: "Biometric failed"}")
                    }
                },
            )
            return
        }
        val act = context as? Activity
        val km = context.getSystemService(Context.KEYGUARD_SERVICE) as? KeyguardManager
        @Suppress("DEPRECATION")
        val credIntent = km?.createConfirmDeviceCredentialIntent(PingNativeAppConfig.APP_NAME, arg.ifBlank { "Authenticate" })
        if (act != null && credIntent != null) {
            pendingActivityRequestCode = REQ_DEVICE_CREDENTIAL
            pendingActivityCallback = onResult
            @Suppress("DEPRECATION")
            act.startActivityForResult(credIntent, REQ_DEVICE_CREDENTIAL)
        } else {
            onResult?.invoke(false, "", "UNAVAILABLE: Biometric authentication unavailable on this device")
        }
    }

    private fun handleContacts(
        context: Context,
        method: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        if (method != "getAll") {
            onResult?.invoke(false, "", "UNSUPPORTED: contacts.$method")
            return
        }
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.READ_CONTACTS) != PackageManager.PERMISSION_GRANTED) {
            onResult?.invoke(false, "", "PERMISSION_DENIED: Android READ_CONTACTS permission required")
            return
        }
        bgExecutor.execute {
            val out = JSONArray()
            try {
                context.contentResolver.query(
                    ContactsContract.Contacts.CONTENT_URI,
                    arrayOf(ContactsContract.Contacts._ID, ContactsContract.Contacts.DISPLAY_NAME_PRIMARY),
                    null,
                    null,
                    null,
                )?.use { cursor ->
                    val idCol = cursor.getColumnIndex(ContactsContract.Contacts._ID)
                    val nameCol = cursor.getColumnIndex(ContactsContract.Contacts.DISPLAY_NAME_PRIMARY)
                    while (cursor.moveToNext() && out.length() < 200) {
                        val cid = if (idCol >= 0) cursor.getString(idCol) else continue
                        val name = if (nameCol >= 0) cursor.getString(nameCol) ?: "Contact" else "Contact"
                        out.put(
                            JSONObject()
                                .put("id", cid)
                                .put("name", name)
                                .put("phones", JSONArray())
                                .put("emails", JSONArray()),
                        )
                    }
                }
                onResult?.invoke(true, out.toString(), null)
            } catch (e: Exception) {
                onResult?.invoke(false, "", "HARDWARE_ERROR: ${e.message}")
            }
        }
    }

    private fun handleFilePicker(
        context: Context,
        method: String,
        arg: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        val act = context as? Activity
        if (act == null || act.isFinishing) {
            onResult?.invoke(false, "", "UNAVAILABLE: File picker requires an active Android Activity")
            return
        }
        when (method) {
            "pickSaveFile" -> {
                val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                    addCategory(Intent.CATEGORY_OPENABLE)
                    type = "*/*"
                    if (arg.isNotBlank()) putExtra(Intent.EXTRA_TITLE, arg.trim())
                }
                pendingActivityRequestCode = REQ_FILE_SAVE
                pendingActivityCallback = onResult
                @Suppress("DEPRECATION")
                act.startActivityForResult(intent, REQ_FILE_SAVE)
            }
            "pickDirectory" -> {
                val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                pendingActivityRequestCode = REQ_DIR_PICK
                pendingActivityCallback = onResult
                @Suppress("DEPRECATION")
                act.startActivityForResult(intent, REQ_DIR_PICK)
            }
            else -> {
                val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                    addCategory(Intent.CATEGORY_OPENABLE)
                    type = "*/*"
                    if (method == "pickMultiple") putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                }
                pendingActivityRequestCode = REQ_FILE_PICK
                pendingActivityCallback = onResult
                @Suppress("DEPRECATION")
                act.startActivityForResult(intent, REQ_FILE_PICK)
            }
        }
    }

    private fun handleNotifications(
        context: Context,
        method: String,
        arg: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
        if (nm == null) {
            onResult?.invoke(false, "", "UNAVAILABLE: NotificationManager unavailable")
            return
        }
        if (method == "cancel") {
            val id = arg.trim().toIntOrNull() ?: arg.trim().hashCode()
            nm.cancel(id)
            onResult?.invoke(true, "true", null)
            return
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            onResult?.invoke(false, "", "PERMISSION_DENIED: POST_NOTIFICATIONS permission required on Android 13+")
            return
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val chan = NotificationChannel(NOTIFICATION_CHANNEL_ID, PingNativeAppConfig.APP_NAME, NotificationManager.IMPORTANCE_DEFAULT)
            nm.createNotificationChannel(chan)
        }
        val (title, body) = parseKeyAndValue(arg)
        val nid = (System.currentTimeMillis() and 0x7FFFFFFF).toInt()
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(context, NOTIFICATION_CHANNEL_ID)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(context)
        }
        builder
            .setContentTitle(title.ifBlank { PingNativeAppConfig.APP_NAME })
            .setContentText(body)
            .setSmallIcon(android.R.drawable.ic_dialog_info)
        nm.notify(nid, builder.build())
        onResult?.invoke(true, nid.toString(), null)
    }

    private fun handleBackgroundTask(
        method: String,
        taskId: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        val tid = taskId.trim()
        if (tid.isEmpty()) {
            onResult?.invoke(false, "false", "INVALID_ARGUMENT: Background task ID required")
            return
        }
        if (method == "register") {
            activeBackgroundTasks[tid] = true
        } else {
            activeBackgroundTasks.remove(tid)
        }
        onResult?.invoke(true, "true", null)
    }

    private fun handleSensor(
        context: Context,
        module: String,
        method: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        val sm = context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
        val sensorType = when (module) {
            "accelerometer", "motion" -> Sensor.TYPE_ACCELEROMETER
            "gyroscope" -> Sensor.TYPE_GYROSCOPE
            "magnetometer" -> Sensor.TYPE_MAGNETIC_FIELD
            "barometer" -> Sensor.TYPE_PRESSURE
            "proximity" -> Sensor.TYPE_PROXIMITY
            "ambientLight" -> Sensor.TYPE_LIGHT
            "orientation" -> Sensor.TYPE_ROTATION_VECTOR
            else -> -1
        }
        val sensor = if (sensorType != -1) sm?.getDefaultSensor(sensorType) else null
        if (method == "isAvailable") {
            onResult?.invoke(true, (sensor != null).toString(), null)
            return
        }
        if (sm == null || sensor == null) {
            onResult?.invoke(false, "", "UNAVAILABLE: $module hardware sensor unavailable on this device")
            return
        }
        val done = AtomicBoolean(false)
        val listener = object : SensorEventListener {
            override fun onSensorChanged(ev: SensorEvent) {
                if (!done.compareAndSet(false, true)) return
                sm.unregisterListener(this)
                val v = ev.values
                val obj = JSONObject()
                    .put("x", (v.getOrNull(0) ?: 0f).toDouble())
                    .put("y", (v.getOrNull(1) ?: 0f).toDouble())
                    .put("z", (v.getOrNull(2) ?: 0f).toDouble())
                    .put("timestamp", System.currentTimeMillis())
                onResult?.invoke(true, obj.toString(), null)
            }
            override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}
        }
        sm.registerListener(listener, sensor, SensorManager.SENSOR_DELAY_UI)
        mainHandler.postDelayed({
            if (done.compareAndSet(false, true)) {
                sm.unregisterListener(listener)
                onResult?.invoke(false, "", "TIMEOUT: Sensor reading timed out")
            }
        }, 1200L)
    }

    private fun handlePermissions(
        context: Context,
        method: String,
        arg: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        val perms = mapPermissionList(arg)
        if (method == "check") {
            if (perms.isEmpty()) {
                onResult?.invoke(true, "granted", null)
            } else {
                val allGranted = perms.all {
                    ContextCompat.checkSelfPermission(context, it) == PackageManager.PERMISSION_GRANTED
                }
                onResult?.invoke(true, if (allGranted) "granted" else "prompt", null)
            }
            return
        }
        if (method == "request") {
            if (perms.isEmpty()) {
                onResult?.invoke(true, "granted", null)
                return
            }
            val act = context as? Activity
            if (act == null || act.isFinishing) {
                onResult?.invoke(false, "denied", "UNAVAILABLE: Requesting permissions requires an active Activity")
                return
            }
            val code = nextPermReqCode++
            if (onResult != null) {
                pendingPermCallbacks[code] = Pair(arg, onResult)
            }
            ActivityCompat.requestPermissions(act, perms, code)
        }
    }

    private fun mapPermissionList(name: String): Array<String> {
        return when (name.trim().lowercase()) {
            "camera" -> arrayOf(Manifest.permission.CAMERA)
            "microphone", "audiorecorder" -> arrayOf(Manifest.permission.RECORD_AUDIO)
            "location", "geolocation" -> arrayOf(Manifest.permission.ACCESS_FINE_LOCATION)
            "bluetooth", "bluetoothle" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                arrayOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT)
            } else {
                arrayOf(Manifest.permission.ACCESS_FINE_LOCATION)
            }
            "notifications", "localnotifications" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                arrayOf(Manifest.permission.POST_NOTIFICATIONS)
            } else emptyArray()
            "contacts" -> arrayOf(Manifest.permission.READ_CONTACTS)
            "calendar" -> arrayOf(Manifest.permission.READ_CALENDAR)
            "phone" -> arrayOf(Manifest.permission.CALL_PHONE)
            "sms" -> arrayOf(Manifest.permission.SEND_SMS)
            else -> emptyArray()
        }
    }

    private fun vibrateMs(context: Context, ms: Long) {
        try {
            val vibrator = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                val vm = context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager
                vm?.defaultVibrator
            } else {
                @Suppress("DEPRECATION")
                context.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
            }
            if (vibrator?.hasVibrator() == true) {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    vibrator.vibrate(VibrationEffect.createOneShot(ms, VibrationEffect.DEFAULT_AMPLITUDE))
                } else {
                    @Suppress("DEPRECATION")
                    vibrator.vibrate(ms)
                }
            }
        } catch (_: Exception) {
        }
    }

    private fun cancelVibration(context: Context) {
        try {
            val vibrator = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                (context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager)?.defaultVibrator
            } else {
                @Suppress("DEPRECATION")
                context.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
            }
            vibrator?.cancel()
        } catch (_: Exception) {
        }
    }

    private fun setTorch(context: Context, enabled: Boolean) {
        try {
            val cm = context.getSystemService(Context.CAMERA_SERVICE) as? CameraManager ?: return
            for (id in cm.cameraIdList) {
                val chars = cm.getCameraCharacteristics(id)
                val hasFlash = chars.get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true
                val facing = chars.get(CameraCharacteristics.LENS_FACING)
                if (hasFlash && facing == CameraCharacteristics.LENS_FACING_BACK) {
                    cm.setTorchMode(id, enabled)
                    torchEnabled = enabled
                    return
                }
            }
        } catch (e: Exception) {
            Log.w(TAG, "Torch toggle failed: ${e.message}")
        }
    }

    private const val KEYSTORE_ALIAS = "pingnative_master_aes_key"
    private const val SECURE_PREFS_NAME = "pingnative_secure_vault"

    private fun getOrCreateKeystoreSecretKey(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(KEYSTORE_ALIAS, null) as? SecretKey)?.let { return it }
        val keyGen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        val spec = KeyGenParameterSpec.Builder(
            KEYSTORE_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        keyGen.init(spec)
        return keyGen.generateKey()
    }

    private fun handleSecureStorage(
        context: Context,
        method: String,
        arg: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        try {
            val prefs = context.getSharedPreferences(SECURE_PREFS_NAME, Context.MODE_PRIVATE)
            when (method) {
                "isAvailable" -> {
                    getOrCreateKeystoreSecretKey()
                    onResult?.invoke(true, "true", null)
                }
                "set" -> {
                    val (rawKey, plain) = parseKeyAndValue(arg)
                    val key = rawKey.trim()
                    if (key.isEmpty()) {
                        onResult?.invoke(false, "false", "INVALID_ARGUMENT: Secure key must not be empty")
                        return
                    }
                    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                    cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKeystoreSecretKey())
                    val iv = cipher.iv
                    val ciphertext = cipher.doFinal(plain.toByteArray(Charsets.UTF_8))
                    val combined = ByteArray(1 + iv.size + ciphertext.size)
                    combined[0] = iv.size.toByte()
                    System.arraycopy(iv, 0, combined, 1, iv.size)
                    System.arraycopy(ciphertext, 0, combined, 1 + iv.size, ciphertext.size)
                    val encoded = Base64.encodeToString(combined, Base64.NO_WRAP)
                    prefs.edit().putString(key, encoded).apply()
                    Log.i(TAG, "AndroidKeyStore AES-256-GCM sealed key=$key bytes=${combined.size}")
                    onResult?.invoke(true, "true", null)
                }
                "get" -> {
                    val key = arg.trim()
                    val encoded = prefs.getString(key, null)
                    if (encoded == null) {
                        onResult?.invoke(true, "", null)
                        return
                    }
                    val raw = Base64.decode(encoded, Base64.NO_WRAP)
                    if (raw.size < 2) {
                        onResult?.invoke(false, "", "HARDWARE_ERROR: Corrupt encrypted entry")
                        return
                    }
                    val ivLen = raw[0].toInt() and 0xFF
                    if (1 + ivLen >= raw.size) {
                        onResult?.invoke(false, "", "HARDWARE_ERROR: Invalid GCM IV length")
                        return
                    }
                    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                    val spec = GCMParameterSpec(128, raw, 1, ivLen)
                    cipher.init(Cipher.DECRYPT_MODE, getOrCreateKeystoreSecretKey(), spec)
                    val plain = cipher.doFinal(raw, 1 + ivLen, raw.size - 1 - ivLen)
                    Log.i(TAG, "AndroidKeyStore AES-256-GCM unsealed key=$key")
                    onResult?.invoke(true, String(plain, Charsets.UTF_8), null)
                }
                "has" -> onResult?.invoke(true, prefs.contains(arg.trim()).toString(), null)
                "remove" -> {
                    prefs.edit().remove(arg.trim()).apply()
                    onResult?.invoke(true, "true", null)
                }
                "clear" -> {
                    prefs.edit().clear().apply()
                    onResult?.invoke(true, "true", null)
                }
                else -> onResult?.invoke(false, "", "UNSUPPORTED: Unknown secureStorage.$method")
            }
        } catch (e: Exception) {
            onResult?.invoke(false, "", "HARDWARE_ERROR: Android Keystore failed (${e.message})")
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun handleWebViewModal(
        context: Context,
        method: String,
        arg: String,
        onResult: ((ok: Boolean, valueText: String, errorText: String?) -> Unit)?,
    ) {
        if (method != "openCheckoutModal") {
            onResult?.invoke(false, "", "UNSUPPORTED: Unknown webview.$method")
            return
        }
        val act = context as? Activity
        if (act == null || act.isFinishing || act.isDestroyed) {
            onResult?.invoke(false, "", "UNAVAILABLE: Active Android Activity required for WebView modal")
            return
        }
        val (title, html) = try {
            val obj = JSONObject(arg)
            Pair(
                obj.optString("title", "Checkout"),
                obj.optString("html", ""),
            )
        } catch (e: Exception) {
            onResult?.invoke(false, "", "INVALID_ARGUMENT: Invalid webview modal payload (${e.message})")
            return
        }
        if (html.isEmpty()) {
            onResult?.invoke(false, "", "INVALID_ARGUMENT: Empty checkout HTML")
            return
        }
        mainHandler.post {
            val sent = AtomicBoolean(false)
            var dialogRef: Dialog? = null
            var webViewRef: WebView? = null
            fun finish(ok: Boolean, payload: String, err: String?) {
                if (!sent.compareAndSet(false, true)) return
                mainHandler.post {
                    try {
                        dialogRef?.dismiss()
                    } catch (_: Exception) {
                    }
                    try {
                        webViewRef?.stopLoading()
                        webViewRef?.destroy()
                    } catch (_: Exception) {
                    }
                    onResult?.invoke(ok, payload, err)
                }
            }

            try {
                val dialog = Dialog(act, android.R.style.Theme_DeviceDefault_Light_NoActionBar_Fullscreen)
                dialogRef = dialog

                val root = LinearLayout(act).apply {
                    orientation = LinearLayout.VERTICAL
                    layoutParams = ViewGroup.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.MATCH_PARENT,
                    )
                    setBackgroundColor(android.graphics.Color.WHITE)
                }

                val header = LinearLayout(act).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setBackgroundColor(android.graphics.Color.parseColor("#0F172A"))
                    setPadding(32, 20, 20, 20)
                }
                val titleView = TextView(act).apply {
                    text = title
                    setTextColor(android.graphics.Color.WHITE)
                    textSize = 15f
                    layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
                }
                val closeBtn = Button(act).apply {
                    text = "Close"
                    setTextColor(android.graphics.Color.WHITE)
                    setBackgroundColor(android.graphics.Color.TRANSPARENT)
                    setOnClickListener {
                        finish(true, """{"kind":"dismiss"}""", null)
                    }
                }
                header.addView(titleView)
                header.addView(closeBtn)

                val wv = WebView(act).apply {
                    layoutParams = LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        0,
                        1f,
                    )
                    settings.javaScriptEnabled = true
                    settings.domStorageEnabled = true
                    settings.javaScriptCanOpenWindowsAutomatically = true
                    webViewClient = WebViewClient()
                    webChromeClient = WebChromeClient()
                }
                webViewRef = wv

                class PnBridge {
                    @JavascriptInterface
                    fun postCallback(payloadJson: String) {
                        finish(true, payloadJson, null)
                    }
                }
                wv.addJavascriptInterface(PnBridge(), "PingNativeBridge")

                root.addView(header)
                root.addView(wv)
                dialog.setContentView(root)
                dialog.setOnDismissListener {
                    finish(true, """{"kind":"dismiss"}""", null)
                }
                dialog.show()
                wv.loadDataWithBaseURL("http://127.0.0.1/", html, "text/html", "utf-8", null)
            } catch (e: Exception) {
                finish(false, "", "HARDWARE_ERROR: Android WebView failed (${e.message})")
            }
        }
    }
}
