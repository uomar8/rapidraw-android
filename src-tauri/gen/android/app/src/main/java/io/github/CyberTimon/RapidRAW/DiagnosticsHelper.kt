package io.github.CyberTimon.RapidRAW

import android.app.Activity
import android.app.ActivityManager
import android.app.AlertDialog
import android.app.ApplicationExitInfo
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.os.Build
import android.widget.HorizontalScrollView
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.core.content.FileProvider
import java.io.BufferedReader
import java.io.File
import java.io.InputStreamReader
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

object DiagnosticsHelper {
    private const val PREFS_NAME = "rapidraw_diagnostics"
    private const val KEY_LAST_EXIT_TS = "last_seen_exit_ts"
    private const val CRASH_FLAG_NAME = "crash-pending.flag"
    private const val CRASH_LOG_NAME = "rapidraw-crash.log"
    private const val LAST_LOG_NAME = "rapidraw-last.log"
    private const val PREV_LOG_NAME = "rapidraw-prev.log"

    private fun logDir(context: Context): File =
        context.getExternalFilesDir(null) ?: context.filesDir

    fun hasPendingCrash(context: Context): Boolean {
        val dir = logDir(context)
        if (File(dir, CRASH_FLAG_NAME).exists()) return true
        val crashFile = File(dir, CRASH_LOG_NAME)
        if (crashFile.exists() && crashFile.length() > 0L) return true

        val latestCrashExit = getRecentExits(context, 3).firstOrNull { isCrashExit(it) }
        if (latestCrashExit != null) {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            val lastSeen = prefs.getLong(KEY_LAST_EXIT_TS, 0L)
            if (latestCrashExit.timestamp > lastSeen) {
                return true
            }
        }
        return false
    }

    fun clearCrashMarkers(context: Context) {
        val dir = logDir(context)
        runCatching { File(dir, CRASH_FLAG_NAME).delete() }
        runCatching { File(dir, CRASH_LOG_NAME).delete() }
        val latestTs = getRecentExits(context, 1).firstOrNull()?.timestamp ?: 0L
        if (latestTs > 0L) {
            context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putLong(KEY_LAST_EXIT_TS, latestTs)
                .apply()
        }
    }

    fun buildReport(context: Context): String {
        val sb = StringBuilder(8192)
        val dir = logDir(context)

        sb.appendLine("====================================================")
        sb.appendLine("RapidRAW Android Diagnostics Report")
        sb.appendLine("App: ${BuildConfig.VERSION_NAME} (versionCode=${BuildConfig.VERSION_CODE})")
        sb.appendLine("OS: Android ${Build.VERSION.RELEASE} (SDK ${Build.VERSION.SDK_INT})")
        sb.appendLine("ABI: ${Build.SUPPORTED_ABIS.joinToString(", ")}")
        sb.appendLine("Hardware: ${Build.HARDWARE} / Board: ${Build.BOARD}")
        sb.appendLine("Fingerprint: ${Build.FINGERPRINT}")
        sb.appendLine("====================================================")
        sb.appendLine()

        // 1. ApplicationExitInfo
        sb.appendLine("--- 1. ApplicationExitInfo (Recent Process Exits) ---")
        val exits = getRecentExits(context, 5)
        if (exits.isEmpty()) {
            sb.appendLine("(no recorded process exits)")
        } else {
            val fmt = SimpleDateFormat("yyyy-MM-dd HH:mm:ss.SSS", Locale.US)
            for (exit in exits) {
                sb.appendLine(
                    "[${fmt.format(Date(exit.timestamp))}] reason=${reasonName(exit.reason)} " +
                        "status=${exit.status} desc=${exit.description ?: "-"}"
                )
                runCatching {
                    exit.traceInputStream?.use { stream ->
                        val trace = stream.bufferedReader().readLines().takeLast(30)
                        if (trace.isNotEmpty()) {
                            sb.appendLine("  trace tail:")
                            trace.forEach { sb.appendLine("    $it") }
                        }
                    }
                }
            }
        }
        sb.appendLine()

        // 2. Native / Panic crash log
        sb.appendLine("--- 2. Crash Log ($CRASH_LOG_NAME) ---")
        val crashText = readFullIfExists(File(dir, CRASH_LOG_NAME))
        sb.appendLine(crashText ?: "(none)")
        sb.appendLine()

        // 3. Current/Last session log BEFORE Prev session log!
        sb.appendLine("--- 3. Last Session Log ($LAST_LOG_NAME, tail 150 lines) ---")
        sb.appendLine(readTailLines(File(dir, LAST_LOG_NAME), 150) ?: "(empty)")
        sb.appendLine()

        // 4. Previous session log (tail 60 lines)
        sb.appendLine("--- 4. Previous Session Log ($PREV_LOG_NAME, tail 60 lines) ---")
        sb.appendLine(readTailLines(File(dir, PREV_LOG_NAME), 60) ?: "(none)")
        sb.appendLine()

        // 5. Logcat tail 120 lines
        sb.appendLine("--- 5. Logcat (tail 120 lines) ---")
        sb.appendLine(readLogcatTail(120))

        return sb.toString()
    }

    fun copyReport(context: Context, report: String) {
        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        cm?.setPrimaryClip(ClipData.newPlainText("RapidRAW Diagnostics", report))
        Toast.makeText(context, "Diagnostics report copied to clipboard", Toast.LENGTH_SHORT).show()
    }

    fun shareReport(context: Context, report: String) {
        val outFile = File(logDir(context), "rapidraw-diagnostics.txt")
        outFile.writeText(report)
        val uri = FileProvider.getUriForFile(
            context,
            "${context.packageName}.fileprovider",
            outFile
        )
        val intent = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_SUBJECT, "RapidRAW Android Diagnostics (${BuildConfig.VERSION_NAME})")
            putExtra(Intent.EXTRA_STREAM, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            if (context !is Activity) addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(Intent.createChooser(intent, "Share RapidRAW Diagnostics"))
    }

    fun showLogDialog(activity: Activity) {
        val report = buildReport(activity)
        val textView = TextView(activity).apply {
            text = report
            typeface = Typeface.MONOSPACE
            textSize = 11f
            setTextColor(Color.parseColor("#E5E7EB"))
            setPadding(28, 24, 28, 24)
            setTextIsSelectable(true)
        }
        val hScroll = HorizontalScrollView(activity).apply { addView(textView) }
        val vScroll = ScrollView(activity).apply {
            setBackgroundColor(Color.parseColor("#111318"))
            addView(hScroll)
        }
        AlertDialog.Builder(activity, android.R.style.Theme_DeviceDefault_Dialog_Alert)
            .setTitle("RapidRAW Logs & Diagnostics (${BuildConfig.VERSION_NAME})")
            .setView(vScroll)
            .setPositiveButton("Copy") { _, _ -> copyReport(activity, report) }
            .setNeutralButton("Share") { _, _ -> shareReport(activity, report) }
            .setNegativeButton("Close", null)
            .show()
    }

    private fun getRecentExits(context: Context, max: Int): List<ApplicationExitInfo> {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return emptyList()
        val am = context.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager ?: return emptyList()
        return runCatching {
            am.getHistoricalProcessExitReasons(context.packageName, 0, max)
        }.getOrDefault(emptyList())
    }

    private fun isCrashExit(info: ApplicationExitInfo): Boolean = when (info.reason) {
        ApplicationExitInfo.REASON_CRASH,
        ApplicationExitInfo.REASON_CRASH_NATIVE,
        ApplicationExitInfo.REASON_ANR,
        ApplicationExitInfo.REASON_LOW_MEMORY,
        ApplicationExitInfo.REASON_SIGNALED -> true
        else -> false
    }

    private fun reasonName(reason: Int): String = when (reason) {
        ApplicationExitInfo.REASON_EXIT_SELF -> "EXIT_SELF"
        ApplicationExitInfo.REASON_SIGNALED -> "SIGNALED"
        ApplicationExitInfo.REASON_LOW_MEMORY -> "LOW_MEMORY"
        ApplicationExitInfo.REASON_CRASH -> "CRASH_JAVA"
        ApplicationExitInfo.REASON_CRASH_NATIVE -> "CRASH_NATIVE"
        ApplicationExitInfo.REASON_ANR -> "ANR"
        ApplicationExitInfo.REASON_INITIALIZATION_FAILURE -> "INIT_FAILURE"
        ApplicationExitInfo.REASON_PERMISSION_CHANGE -> "PERMISSION_CHANGE"
        ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE -> "EXCESSIVE_RESOURCE"
        ApplicationExitInfo.REASON_USER_REQUESTED -> "USER_REQUESTED"
        ApplicationExitInfo.REASON_USER_STOPPED -> "USER_STOPPED"
        ApplicationExitInfo.REASON_DEPENDENCY_DIED -> "DEPENDENCY_DIED"
        ApplicationExitInfo.REASON_OTHER -> "OTHER"
        else -> "UNKNOWN($reason)"
    }

    private fun readFullIfExists(file: File): String? =
        if (file.exists() && file.length() > 0L) runCatching { file.readText() }.getOrNull() else null

    private fun readTailLines(file: File, limit: Int): String? {
        if (!file.exists() || file.length() == 0L) return null
        return runCatching {
            val deque = ArrayDeque<String>(limit)
            file.bufferedReader().useLines { seq ->
                seq.forEach { line ->
                    if (deque.size >= limit) deque.removeFirst()
                    deque.addLast(line)
                }
            }
            if (deque.isEmpty()) "(empty)" else deque.joinToString("\n")
        }.getOrNull()
    }

    private fun readLogcatTail(lines: Int): String = runCatching {
        val proc = Runtime.getRuntime().exec(arrayOf("logcat", "-d", "-v", "threadtime", "-t", lines.toString()))
        BufferedReader(InputStreamReader(proc.inputStream)).use { it.readText() }
    }.getOrElse { "(logcat unavailable: ${it.message})" }
}
