package io.github.CyberTimon.RapidRAW

import android.content.Intent
import android.graphics.Color
import android.graphics.PixelFormat
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.Settings
import android.util.Log
import android.view.HapticFeedbackConstants
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.WebView
import android.widget.FrameLayout
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference

class MainActivity : TauriActivity() {
  private val safeMarginBackgroundColor = Color.rgb(24, 24, 24)
  private var webView: WebView? = null
  private var rootContainer: ViewGroup? = null
  private var vulkanSurfaceView: SurfaceView? = null
  private val surfaceExecutor = Executors.newSingleThreadExecutor()
  private val pendingLaunchUri = AtomicReference<String?>(null)

  private val folderPickerLauncher = registerForActivityResult(
    ActivityResultContracts.OpenDocumentTree()
  ) { uri: Uri? ->
    val resolvedPath = if (uri != null) {
      runCatching {
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        contentResolver.takePersistableUriPermission(uri, flags)
      }
      resolveTreeUriToPath(uri) ?: ""
    } else {
      ""
    }
    val escaped = resolvedPath.replace("\\", "\\\\").replace("'", "\\'")
    webView?.post {
      webView?.evaluateJavascript(
        "window.dispatchEvent(new CustomEvent('android-dir-picked', { detail: '$escaped' }))",
        null
      )
    }
  }

  private external fun nativeInitObservability(
    extFilesDir: String,
    versionName: String,
    versionCode: Long,
  )

  private external fun nativeOnSurfaceCreated(surface: Surface, width: Int, height: Int)
  private external fun nativeOnSurfaceChanged(width: Int, height: Int)
  private external fun nativeOnSurfaceDestroyed()

  override fun onCreate(savedInstanceState: Bundle?) {
    // Load librapidraw_lib early and install crash/log observability BEFORE Tauri boots.
    try {
      System.loadLibrary("rapidraw_lib")
      val extDir = (getExternalFilesDir(null) ?: filesDir).absolutePath
      nativeInitObservability(extDir, BuildConfig.VERSION_NAME, BuildConfig.VERSION_CODE.toLong())
    } catch (_: Throwable) {
      // Fallback if library name differs or tests run without native init
    }

    extractIncomingMediaUri(intent)
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)

    val rootView: View = findViewById(android.R.id.content)
    rootView.setBackgroundColor(safeMarginBackgroundColor)

    ViewCompat.setOnApplyWindowInsetsListener(rootView) { view, insets ->
      val systemBars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
      )
      val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
      val imeVisible = insets.isVisible(WindowInsetsCompat.Type.ime())
      val bottomPadding = if (imeVisible) ime.bottom else systemBars.bottom

      view.setPadding(
        systemBars.left,
        systemBars.top,
        systemBars.right,
        bottomPadding,
      )

      val density = resources.displayMetrics.density.coerceAtLeast(1f)
      val topDp = (systemBars.top / density)
      val rightDp = (systemBars.right / density)
      val bottomDp = (bottomPadding / density)
      val leftDp = (systemBars.left / density)
      val js = """
        (function(){
          var s = document.documentElement.style;
          s.setProperty('--safe-top', '${topDp}px');
          s.setProperty('--safe-right', '${rightDp}px');
          s.setProperty('--safe-bottom', '${bottomDp}px');
          s.setProperty('--safe-left', '${leftDp}px');
          window.dispatchEvent(new CustomEvent('android-insets', {
            detail: { top: ${topDp}, right: ${rightDp}, bottom: ${bottomDp}, left: ${leftDp}, imeVisible: ${imeVisible} }
          }));
        })();
      """.trimIndent()
      webView?.post { webView?.evaluateJavascript(js, null) }

      insets
    }

    ViewCompat.requestApplyInsets(rootView)
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    extractIncomingMediaUri(intent)?.let { uriStr ->
      val escaped = uriStr.replace("\\", "\\\\").replace("'", "\\'")
      webView?.post {
        webView?.evaluateJavascript(
          "window.dispatchEvent(new CustomEvent('android-open-uri', { detail: '$escaped' }))",
          null
        )
      }
    }
  }

  private fun extractIncomingMediaUri(intent: Intent?): String? {
    if (intent == null) return null
    val uri: Uri? = when (intent.action) {
      Intent.ACTION_VIEW -> intent.data
      Intent.ACTION_SEND -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
      } else {
        @Suppress("DEPRECATION")
        intent.getParcelableExtra(Intent.EXTRA_STREAM)
      }
      else -> null
    }
    val str = uri?.toString()
    if (!str.isNullOrEmpty()) {
      pendingLaunchUri.set(str)
    }
    return str
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    this.webView = webView

    webView.setBackgroundColor(safeMarginBackgroundColor)
    webView.fitsSystemWindows = true
    webView.settings.useWideViewPort = true
    webView.addJavascriptInterface(AndroidBridge(), "AndroidBridge")

    webView.post { attachVulkanSurfaceBehindWebView(webView) }

    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        this@MainActivity.webView?.evaluateJavascript(
          "window.__handleAndroidBack && window.__handleAndroidBack()",
          null
        )
      }
    })
  }

  private fun attachVulkanSurfaceBehindWebView(webView: WebView) {
    if (vulkanSurfaceView != null) return
    val parent = (webView.parent as? ViewGroup)
      ?: findViewById<ViewGroup>(android.R.id.content)
      ?: return
    rootContainer = parent

    val surfaceView = SurfaceView(this).apply {
      visibility = View.INVISIBLE
      setZOrderOnTop(false)
      holder.setFormat(PixelFormat.RGBA_8888)
      layoutParams = FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.MATCH_PARENT,
      )
      holder.addCallback(object : SurfaceHolder.Callback {
        override fun surfaceCreated(holder: SurfaceHolder) {
          val surface = holder.surface
          val w = width.coerceAtLeast(1)
          val h = height.coerceAtLeast(1)
          Log.i("RapidRAW", "Vulkan SurfaceView surfaceCreated ${w}x${h}")
          surfaceExecutor.execute {
            runCatching { nativeOnSurfaceCreated(surface, w, h) }
          }
        }

        override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
          val w = width.coerceAtLeast(1)
          val h = height.coerceAtLeast(1)
          surfaceExecutor.execute {
            runCatching { nativeOnSurfaceChanged(w, h) }
          }
        }

        override fun surfaceDestroyed(holder: SurfaceHolder) {
          val latch = CountDownLatch(1)
          surfaceExecutor.execute {
            try {
              nativeOnSurfaceDestroyed()
            } finally {
              latch.countDown()
            }
          }
          runCatching { latch.await(250, TimeUnit.MILLISECONDS) }
        }
      })
    }

    vulkanSurfaceView = surfaceView
    parent.addView(surfaceView, 0)
    Log.i("RapidRAW", "Attached Vulkan SurfaceView behind WebView in ${parent.javaClass.simpleName}")
  }

  private fun resolveTreeUriToPath(treeUri: Uri): String? {
    return runCatching {
      val docId = DocumentsContract.getTreeDocumentId(treeUri) ?: return null
      val colonIdx = docId.indexOf(':')
      val volume = if (colonIdx >= 0) docId.substring(0, colonIdx) else docId
      val relPath = if (colonIdx >= 0) docId.substring(colonIdx + 1).trimStart('/') else ""
      when {
        volume.equals("primary", ignoreCase = true) -> {
          val base = Environment.getExternalStorageDirectory().absolutePath
          if (relPath.isEmpty()) base else "$base/$relPath"
        }
        volume.equals("home", ignoreCase = true) -> {
          val base = File(Environment.getExternalStorageDirectory(), "Documents").absolutePath
          if (relPath.isEmpty()) base else "$base/$relPath"
        }
        volume.equals("raw", ignoreCase = true) -> relPath.ifEmpty { null }
        volume.isNotEmpty() -> {
          val base = "/storage/$volume"
          if (relPath.isEmpty()) base else "$base/$relPath"
        }
        else -> null
      }
    }.getOrNull()
  }

  override fun onPause() {
    super.onPause()
    webView?.evaluateJavascript("window.__onAndroidPause && window.__onAndroidPause()", null)
  }

  override fun onDestroy() {
    surfaceExecutor.shutdownNow()
    super.onDestroy()
  }

  inner class AndroidBridge {
    @JavascriptInterface
    fun setVulkanSurfaceVisible(visible: Boolean) {
      runOnUiThread {
        vulkanSurfaceView?.visibility = if (visible) View.VISIBLE else View.INVISIBLE
      }
    }

    @JavascriptInterface
    fun setWebViewTransparent(transparent: Boolean) {
      runOnUiThread {
        val wv = webView ?: return@runOnUiThread
        val color = if (transparent) Color.TRANSPARENT else safeMarginBackgroundColor
        wv.setBackgroundColor(color)
        findViewById<View>(android.R.id.content)?.setBackgroundColor(safeMarginBackgroundColor)
      }
    }

    @JavascriptInterface
    fun hasAllFilesAccess(): Boolean =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        Environment.isExternalStorageManager()
      } else {
        true
      }

    @JavascriptInterface
    fun requestAllFilesAccess() {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        runOnUiThread {
          val intent = Intent(
            Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
            Uri.parse("package:$packageName")
          )
          runCatching { startActivity(intent) }.onFailure {
            startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
          }
        }
      }
    }

    @JavascriptInterface
    fun pickDirectory() {
      runOnUiThread {
        runCatching {
          folderPickerLauncher.launch(null)
        }.onFailure {
          webView?.post {
            webView?.evaluateJavascript(
              "window.dispatchEvent(new CustomEvent('android-dir-picked', { detail: '' }))",
              null
            )
          }
        }
      }
    }

    @JavascriptInterface
    fun openLogs() {
      runOnUiThread {
        DiagnosticsHelper.showLogDialog(this@MainActivity)
      }
    }

    @JavascriptInterface
    fun shareFile(path: String, mimeType: String) {
      runOnUiThread {
        runCatching {
          val file = File(path)
          val uri = FileProvider.getUriForFile(
            this@MainActivity,
            "$packageName.fileprovider",
            file
          )
          val shareIntent = Intent(Intent.ACTION_SEND).apply {
            type = mimeType.ifBlank { "*/*" }
            putExtra(Intent.EXTRA_STREAM, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
          }
          startActivity(Intent.createChooser(shareIntent, "Share"))
        }
      }
    }

    @JavascriptInterface
    fun performHaptic(kind: String) {
      runOnUiThread {
        val code = when (kind) {
          "level" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            HapticFeedbackConstants.CONFIRM
          } else {
            HapticFeedbackConstants.LONG_PRESS
          }
          else -> HapticFeedbackConstants.CLOCK_TICK
        }
        webView?.performHapticFeedback(code)
      }
    }

    @JavascriptInterface
    fun consumeLaunchUri(): String = pendingLaunchUri.getAndSet(null) ?: ""

    @JavascriptInterface
    fun getVersionLabel(): String = "${BuildConfig.VERSION_NAME} (v${BuildConfig.VERSION_CODE})"
  }
}
