package dev.pingnative

import android.app.Activity
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import androidx.appcompat.app.AppCompatActivity
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsControllerCompat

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

    fun apply(
        activity: Activity,
        topBgColor: Int,
        bottomBgColor: Int,
        iconStyle: String = PingNativeAppConfig.SAFE_AREA_ICON_STYLE,
    ) {
        val window = activity.window
        WindowCompat.setDecorFitsSystemWindows(window, false)
        @Suppress("DEPRECATION")
        run {
            window.statusBarColor = Color.TRANSPARENT
            window.navigationBarColor = Color.TRANSPARENT
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            window.isStatusBarContrastEnforced = false
            window.isNavigationBarContrastEnforced = false
        }
        val controller = WindowInsetsControllerCompat(window, window.decorView)
        controller.isAppearanceLightStatusBars = shouldUseDarkIcons(topBgColor, iconStyle)
        controller.isAppearanceLightNavigationBars = shouldUseDarkIcons(bottomBgColor, iconStyle)
    }
}

class MainActivity : AppCompatActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val topColor = PingNativeSystemBars.parseHexColor(PingNativeAppConfig.SAFE_AREA_BG_COLOR)
        val bottomColor =
            PingNativeSystemBars.parseHexColor(PingNativeAppConfig.SAFE_AREA_BOTTOM_BG_COLOR)
        PingNativeSystemBars.apply(
            this,
            topColor,
            bottomColor,
            PingNativeAppConfig.SAFE_AREA_ICON_STYLE,
        )
        setContentView(PingNativeSurfaceView(this))
    }
}
