package dev.pingnative

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.bluetooth.BluetoothManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.provider.MediaStore
import android.provider.Settings
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import android.view.HapticFeedbackConstants
import android.view.View
import android.widget.Toast
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import org.json.JSONObject
import java.security.KeyStore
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
    private var torchEnabled = false

    fun collectTelemetry(context: Context): NativeTelemetrySnapshot {
        val (battLevel, battCharging) = readBattery(context)
        val (netConnected, netType) = readNetwork(context)
        val clipText = readClipboard(context)
        return NativeTelemetrySnapshot(
            batteryLevel = battLevel,
            batteryCharging = battCharging,
            networkConnected = netConnected,
            networkType = netType,
            clipboardText = clipText,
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

    /** Parses structured JSON `{"key": ..., "value": ..., "args": [...]}` payloads safely. */
    fun parseKeyAndValue(arg: String): Pair<String, String> {
        val trimmed = arg.trim()
        if (trimmed.startsWith("{")) {
            try {
                val obj = org.json.JSONObject(trimmed)
                val argsArr = obj.optJSONArray("args")
                if (argsArr != null) {
                    if (argsArr.length() >= 2) {
                        return Pair(argsArr.optString(0, ""), argsArr.optString(1, ""))
                    }
                    if (argsArr.length() == 1) {
                        return Pair(argsArr.optString(0, ""), "")
                    }
                }
                return Pair(obj.optString("key", ""), obj.optString("value", ""))
            } catch (_: Exception) {
                // Fall back to direct/legacy parsing below only when payload is not valid JSON.
            }
        }
        val idx = arg.indexOf('|')
        return if (idx >= 0) {
            Pair(arg.substring(0, idx), arg.substring(idx + 1))
        } else {
            Pair(arg, "")
        }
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
            }
            "vibration" -> {
                if (method == "cancel") {
                    cancelVibration(context)
                } else {
                    val ms = arg.toLongOrNull()?.coerceIn(10L, 5000L) ?: 200L
                    vibrateMs(context, ms)
                }
            }
            "toast" -> {
                val msg = arg.ifBlank { "PingNative" }
                val dur = if (arg.length > 60) Toast.LENGTH_LONG else Toast.LENGTH_SHORT
                Toast.makeText(context, msg, dur).show()
            }
            "dialog" -> {
                val act = context as? Activity
                if (act != null && !act.isFinishing) {
                    AlertDialog.Builder(act)
                        .setTitle(PingNativeAppConfig.APP_NAME)
                        .setMessage(arg.ifBlank { "Alert" })
                        .setPositiveButton("OK", null)
                        .show()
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
            "fetch" -> {
                Thread {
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
                        val conn = (java.net.URL(urlStr).openConnection() as java.net.HttpURLConnection).apply {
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
                        if (code >= 400) {
                            onResult?.invoke(false, "", "HTTP $code: $text")
                        } else {
                            onResult?.invoke(true, text, null)
                        }
                    } catch (e: java.net.SocketTimeoutException) {
                        onResult?.invoke(false, "", "TIMEOUT: ${e.message ?: "Request timed out"}")
                    } catch (e: Exception) {
                        onResult?.invoke(false, "", e.message ?: "Network error")
                    }
                }.start()
            }
            "secureStorage", "keystore" -> {
                handleSecureStorage(context, method, arg, onResult)
            }
            "filesystem" -> {
                val root = java.io.File(context.filesDir, "files").apply { mkdirs() }
                fun safeFile(rel: String): java.io.File? {
                    val target = java.io.File(root, rel.trim()).canonicalFile
                    val rootCanon = root.canonicalFile
                    return if (target.path == rootCanon.path || target.path.startsWith(rootCanon.path + java.io.File.separator)) {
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
            "flashlight" -> {
                when (method) {
                    "turnOn" -> setTorch(context, true)
                    "turnOff" -> setTorch(context, false)
                    "toggle" -> setTorch(context, !torchEnabled)
                }
            }
            "share" -> {
                val intent = Intent(Intent.ACTION_SEND).apply {
                    type = "text/plain"
                    putExtra(Intent.EXTRA_TEXT, arg)
                    if (context !is Activity) addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
                val chooser = Intent.createChooser(intent, "Share")
                if (context !is Activity) chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                context.startActivity(chooser)
            }
            "camera" -> {
                if (method == "capture") {
                    val act = context as? Activity
                    val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
                    if (!granted && act != null) {
                        ActivityCompat.requestPermissions(act, arrayOf(Manifest.permission.CAMERA), 9101)
                        return
                    }
                    val intent = Intent(MediaStore.ACTION_IMAGE_CAPTURE)
                    if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    try {
                        context.startActivity(intent)
                    } catch (e: Exception) {
                        Toast.makeText(context, "Camera unavailable: ${e.message}", Toast.LENGTH_SHORT).show()
                    }
                }
            }
            "phone" -> {
                if (method == "dial" && arg.isNotBlank()) {
                    val intent = Intent(Intent.ACTION_DIAL, Uri.parse("tel:$arg"))
                    if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    context.startActivity(intent)
                }
            }
            "sms" -> {
                if (arg.isNotBlank()) {
                    val intent = Intent(Intent.ACTION_SENDTO, Uri.parse("smsto:$arg"))
                    if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    context.startActivity(intent)
                }
            }
            "email" -> {
                val intent = Intent(Intent.ACTION_SENDTO, Uri.parse("mailto:$arg"))
                if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                context.startActivity(intent)
            }
            "maps" -> {
                val uri = if (arg.isNotBlank()) Uri.parse("geo:0,0?q=${Uri.encode(arg)}") else Uri.parse("geo:0,0")
                val intent = Intent(Intent.ACTION_VIEW, uri)
                if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                context.startActivity(intent)
            }
            "deepLinks" -> {
                if (method == "openUrl" && arg.isNotBlank()) {
                    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(arg))
                    if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    context.startActivity(intent)
                }
            }
            "bluetooth", "bluetoothLE" -> {
                val bm = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
                if (bm?.adapter?.isEnabled == false) {
                    val intent = Intent(Settings.ACTION_BLUETOOTH_SETTINGS)
                    if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    context.startActivity(intent)
                }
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
            }
            "permissions" -> {
                if (method == "request") {
                    val act = context as? Activity ?: return
                    val perms = mapPermissionList(arg)
                    if (perms.isNotEmpty()) {
                        ActivityCompat.requestPermissions(act, perms, 9100)
                    }
                }
            }
        }
    }

    private fun mapPermissionList(name: String): Array<String> {
        return when (name.trim().lowercase()) {
            "camera" -> arrayOf(Manifest.permission.CAMERA)
            "microphone" -> arrayOf(Manifest.permission.RECORD_AUDIO)
            "location" -> arrayOf(Manifest.permission.ACCESS_FINE_LOCATION)
            "bluetooth" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                arrayOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT)
            } else {
                arrayOf(Manifest.permission.ACCESS_FINE_LOCATION)
            }
            "notifications" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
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
                "has" -> {
                    onResult?.invoke(true, prefs.contains(arg.trim()).toString(), null)
                }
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
}
