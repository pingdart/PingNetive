package dev.pingnative

import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.WindowInsetsController
import android.view.WindowManager

object PingNativeSystemBars {
    fun parseHexColor(hex: String, fallback: Int = Color.WHITE): Int {
        return try {
            Color.parseColor(hex.trim())
        } catch (_: IllegalArgumentException) {
            fallback
        }
    }

    fun shouldUseDarkIcons(bgColor: Int, iconStyle: String): Boolean {
        return when (iconStyle.lowercase()) {
            "dark" -> true
            "light" -> false
            else -> {
                // "auto": compute relative luminance so icons stay readable on any background color.
                val r = Color.red(bgColor) / 255.0
                val g = Color.green(bgColor) / 255.0
                val b = Color.blue(bgColor) / 255.0
                val luminance = 0.299 * r + 0.587 * g + 0.114 * b
                luminance >= 0.5
            }
        }
    }

    @Suppress("DEPRECATION")
    fun apply(
        activity: Activity,
        topBgColor: Int,
        bottomBgColor: Int,
        iconStyle: String = PingNativeAppConfig.SAFE_AREA_ICON_STYLE,
    ) {
        val window = activity.window
        window.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS)
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            window.isStatusBarContrastEnforced = false
            window.isNavigationBarContrastEnforced = false
        }
        val lightStatus = shouldUseDarkIcons(topBgColor, iconStyle)
        val lightNav = shouldUseDarkIcons(bottomBgColor, iconStyle)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false)
            window.insetsController?.let { ctrl ->
                val statusMask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                val navMask = WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
                ctrl.setSystemBarsAppearance(if (lightStatus) statusMask else 0, statusMask)
                ctrl.setSystemBarsAppearance(if (lightNav) navMask else 0, navMask)
            }
        } else {
            var flags = View.SYSTEM_UI_FLAG_LAYOUT_STABLE or
                View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or
                View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
            if (lightStatus && Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
                flags = flags or View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
            }
            if (lightNav && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                flags = flags or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
            }
            window.decorView.systemUiVisibility = flags
        }
    }
}

class MainActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(PingNativeSurfaceView(this))
        val topColor = PingNativeSystemBars.parseHexColor(PingNativeAppConfig.SAFE_AREA_BG_COLOR)
        val bottomColor =
            PingNativeSystemBars.parseHexColor(PingNativeAppConfig.SAFE_AREA_BOTTOM_BG_COLOR)
        PingNativeSystemBars.apply(
            this,
            topColor,
            bottomColor,
            PingNativeAppConfig.SAFE_AREA_ICON_STYLE,
        )
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        PingNativeNativeFeatures.onActivityResult(this, requestCode, resultCode, data)
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        PingNativeNativeFeatures.onRequestPermissionsResult(requestCode, permissions, grantResults)
    }

    override fun onDestroy() {
        super.onDestroy()
        PingNativeNativeFeatures.cleanup()
    }
}
