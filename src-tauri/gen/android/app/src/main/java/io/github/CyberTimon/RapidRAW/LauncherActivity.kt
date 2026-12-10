package io.github.CyberTimon.RapidRAW

import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.view.Gravity
import android.view.ViewGroup
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

/**
 * Pure Kotlin bootstrap / crash-catcher activity.
 * NEVER loads librapidraw_lib.so or references TauriActivity so crash diagnostics survive native startup faults.
 */
class LauncherActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)

        val forceDiagnostics = intent?.getBooleanExtra("force_diagnostics", false) == true
        if (!forceDiagnostics && !DiagnosticsHelper.hasPendingCrash(this)) {
            forwardToMainAndFinish()
            return
        }

        val report = DiagnosticsHelper.buildReport(this)

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#111318"))
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        }

        ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
            )
            v.setPadding(bars.left + 28, bars.top + 24, bars.right + 28, bars.bottom + 24)
            insets
        }

        val title = TextView(this).apply {
            text = "RapidRAW Diagnostics & Crash Catcher"
            textSize = 18f
            setTypeface(null, Typeface.BOLD)
            setTextColor(Color.parseColor("#F3F4F6"))
        }
        val subtitle = TextView(this).apply {
            text = "A previous session terminated unexpectedly (${BuildConfig.VERSION_NAME} v${BuildConfig.VERSION_CODE})."
            textSize = 13f
            setTextColor(Color.parseColor("#9CA3AF"))
            setPadding(0, 6, 0, 18)
        }

        val logText = TextView(this).apply {
            text = report
            typeface = Typeface.MONOSPACE
            textSize = 11f
            setTextColor(Color.parseColor("#E5E7EB"))
            setTextIsSelectable(true)
            setPadding(20, 16, 20, 16)
        }

        val scroll = ScrollView(this).apply {
            background = GradientDrawable().apply {
                setColor(Color.parseColor("#1A1D24"))
                cornerRadius = 18f
                setStroke(2, Color.parseColor("#2D323E"))
            }
            addView(logText)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }

        val buttonRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 18, 0, 0)
        }

        fun makeBtn(label: String, bgHex: String, onClick: () -> Unit): Button =
            Button(this).apply {
                text = label
                isAllCaps = false
                textSize = 14f
                setTextColor(Color.WHITE)
                background = GradientDrawable().apply {
                    setColor(Color.parseColor(bgHex))
                    cornerRadius = 16f
                }
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    setMargins(8, 0, 8, 0)
                }
                setPadding(16, 22, 16, 22)
                setOnClickListener { onClick() }
            }

        buttonRow.addView(makeBtn("Copy", "#374151") { DiagnosticsHelper.copyReport(this, report) })
        buttonRow.addView(makeBtn("Share", "#374151") { DiagnosticsHelper.shareReport(this, report) })
        buttonRow.addView(
            makeBtn("Clear & Launch", "#2563EB") {
                DiagnosticsHelper.clearCrashMarkers(this)
                forwardToMainAndFinish()
            }
        )

        root.addView(title)
        root.addView(subtitle)
        root.addView(scroll)
        root.addView(buttonRow)
        setContentView(root)
        ViewCompat.requestApplyInsets(root)
    }

    private fun forwardToMainAndFinish() {
        val next = Intent(this, MainActivity::class.java).apply {
            if (intent != null) {
                action = intent.action
                data = intent.data
                type = intent.type
                intent.extras?.let { putExtras(it) }
                addFlags(intent.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION)
                if (intent.clipData != null) {
                    clipData = intent.clipData
                }
            }
        }
        startActivity(next)
        finish()
    }
}
