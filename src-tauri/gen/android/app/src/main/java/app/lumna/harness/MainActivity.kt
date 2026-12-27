package app.lumna.harness

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.core.content.ContextCompat
import java.io.File

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    webView.addJavascriptInterface(Bridge(), "LumnaAndroid")
  }

  /** A tela só carrega arquivos do próprio app, então só ela alcança esta ponte. */
  inner class Bridge {
    /** Documentos/Lumna, ou vazio enquanto a pessoa não liberar o acesso aos arquivos. */
    @JavascriptInterface
    fun filesDir(): String {
      if (!canAskFiles() || !Environment.isExternalStorageManager()) return ""
      @Suppress("DEPRECATION")
      val docs = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOCUMENTS)
      return File(docs, "Lumna").absolutePath
    }

    @JavascriptInterface
    fun canAskFiles() = Build.VERSION.SDK_INT >= 30

    @JavascriptInterface
    fun askFiles() = runOnUiThread {
      val app = Uri.parse("package:$packageName")
      try {
        startActivity(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, app))
      } catch (e: android.content.ActivityNotFoundException) {
        startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, app))
      }
    }

    @JavascriptInterface
    fun keepAlive(on: Boolean) = runOnUiThread {
      val service = Intent(this@MainActivity, TaskService::class.java)
      if (!on) {
        stopService(service)
        return@runOnUiThread
      }
      if (Build.VERSION.SDK_INT >= 33 &&
        checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
        requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
      }
      // O Android recusa em alguns casos (limite diário, app em segundo plano). A tarefa segue
      // enquanto der e, se o sistema fechar o app, continua do último passo salvo.
      try {
        ContextCompat.startForegroundService(this@MainActivity, service)
      } catch (e: IllegalStateException) {
        android.util.Log.w("Lumna", "Sem serviço em segundo plano", e)
      }
    }
  }
}
