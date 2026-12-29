package dev.dioxus.main

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import android.view.View
import android.webkit.WebView
import androidx.activity.addCallback
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

typealias BuildConfig = com.jksongs.wready.BuildConfig

class MainActivity : WryActivity() {
    override val handleBackNavigation = false
    private var page: WebView? = null

    override fun onWebViewCreate(webView: WebView) {
        page = webView
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val content = findViewById<View>(android.R.id.content)
        content.setBackgroundColor(0xFF181816.toInt())
        WindowCompat.getInsetsController(window, content).isAppearanceLightStatusBars = false
        WindowCompat.setDecorFitsSystemWindows(window, false)
        // The page gets the room that the status bar and the keyboard leave
        ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
            val bars = WindowInsetsCompat.Type.systemBars() or
                WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
            val room = insets.getInsets(bars)
            view.setPadding(room.left, room.top, room.right, room.bottom)
            WindowInsetsCompat.CONSUMED
        }
        // Back closes what is open over the script, and then leaves the app without ending it
        onBackPressedDispatcher.addCallback(this) {
            val web = page
            if (web == null) moveTaskToBack(true)
            else web.evaluateJavascript("window.wreadyBack ? window.wreadyBack() : false") {
                if (it != "true") moveTaskToBack(true)
            }
        }
        if (!Environment.isExternalStorageManager()) {
            val ask = Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION
            startActivity(Intent(ask, Uri.parse("package:$packageName")))
        }
    }
}
