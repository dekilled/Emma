package app.lumna.harness

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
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
import androidx.core.content.FileProvider
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import org.json.JSONObject

class MainActivity : TauriActivity() {
  private var webView: WebView? = null

  // Atualização pendente, vinda do manifesto oficial. Só a tela manda baixar e instalar.
  private data class Update(val version: String, val versionCode: Long, val apk: String, val sha256: String)
  @Volatile private var pending: Update? = null
  @Volatile private var downloaded: File? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    this.webView = webView
    webView.addJavascriptInterface(Bridge(), "LumnaAndroid")
  }

  /** Avisa a tela do andamento da atualização, sem bloquear a interface. */
  private fun emit(event: JSONObject) {
    val js = "window.dispatchEvent(new CustomEvent('lumna-update',{detail:JSON.parse(" +
      JSONObject.quote(event.toString()) + ")}))"
    webView?.post { webView?.evaluateJavascript(js, null) }
  }

  private fun fail(message: String) = emit(JSONObject().put("type", "error").put("message", message))

  private fun installedCode(): Long {
    val info = packageManager.getPackageInfo(packageName, 0)
    return if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else @Suppress("DEPRECATION") info.versionCode.toLong()
  }

  private fun open(url: String): HttpURLConnection {
    val conn = URL(url).openConnection() as HttpURLConnection
    conn.instanceFollowRedirects = true
    conn.connectTimeout = 15_000
    conn.readTimeout = 60_000
    conn.setRequestProperty("User-Agent", "Lumna-Android")
    return conn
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

    /** Notificação pedida por um plug-in (permissão conferida no núcleo antes). */
    @JavascriptInterface
    fun notify(title: String, body: String) = runOnUiThread {
      if (Build.VERSION.SDK_INT >= 33 &&
        checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
        requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 2)
      }
      val manager = getSystemService(NotificationManager::class.java)
      if (Build.VERSION.SDK_INT >= 26) {
        manager.createNotificationChannel(
          NotificationChannel("lumna-plugins", "Plug-ins do Lumna", NotificationManager.IMPORTANCE_DEFAULT))
      }
      val open = PendingIntent.getActivity(
        this@MainActivity, 0, Intent(this@MainActivity, MainActivity::class.java),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
      val note = android.app.Notification.Builder(this@MainActivity, "lumna-plugins")
        .setSmallIcon(android.R.drawable.ic_dialog_info)
        .setContentTitle(title.take(80))
        .setContentText(body.take(240))
        .setContentIntent(open)
        .setAutoCancel(true)
        .build()
      manager.notify((System.currentTimeMillis() % Int.MAX_VALUE).toInt(), note)
    }

    @JavascriptInterface
    fun appVersion(): String {
      val info = packageManager.getPackageInfo(packageName, 0)
      return JSONObject()
        .put("version", info.versionName ?: "")
        .put("versionCode", installedCode())
        .toString()
    }

    /** Busca o manifesto da última versão publicada. Nada baixa sem a pessoa tocar. */
    @JavascriptInterface
    fun checkUpdate() {
      Thread {
        try {
          val conn = open(MANIFEST)
          if (conn.responseCode == 404) {
            fail("Ainda não há nenhuma versão publicada para atualizar.")
            return@Thread
          }
          if (conn.responseCode !in 200..299) {
            fail("O GitHub respondeu ${conn.responseCode} ao buscar a atualização. Tente de novo daqui a pouco.")
            return@Thread
          }
          val manifest = JSONObject(conn.inputStream.bufferedReader().readText())
          val apk = manifest.optString("apk")
          val sha = manifest.optString("sha256").lowercase()
          val code = manifest.optLong("versionCode")
          val version = manifest.optString("version")
          // Só o repositório oficial, só APK de release, só com hash conferível.
          // A versão vira nome de arquivo, então ela também precisa ter formato fechado.
          if (!apk.startsWith(APK_PREFIX) || !apk.endsWith(".apk") || code <= 0 ||
            !version.matches(Regex("[0-9]+(\\.[0-9]+){1,3}([.-][0-9A-Za-z.-]+)?")) ||
            !sha.matches(Regex("[0-9a-f]{64}"))) {
            fail("A atualização publicada veio num formato que o app não reconhece. Nada foi baixado.")
            return@Thread
          }
          val update = Update(version, code, apk, sha)
          pending = update
          downloaded = null
          emit(JSONObject()
            .put("type", "checked")
            .put("available", code > installedCode())
            .put("version", update.version)
            .put("versionCode", code)
            .put("notes", manifest.optString("notes"))
            .put("published_at", manifest.optString("published_at")))
        } catch (e: Exception) {
          fail("Não consegui verificar a atualização. Confira a internet e tente de novo.")
        }
      }.start()
    }

    /** Baixa o APK da atualização verificada e confere o SHA-256 antes de liberar a instalação. */
    @JavascriptInterface
    fun downloadUpdate() {
      val update = pending
      if (update == null) {
        fail("Verifique a atualização primeiro.")
        return
      }
      Thread {
        val dir = File(cacheDir, "updates").apply { mkdirs() }
        val part = File(dir, "Lumna-${update.version}.apk.part")
        val target = File(dir, "Lumna-${update.version}.apk")
        try {
          val conn = open(update.apk)
          if (conn.responseCode !in 200..299) {
            fail("O GitHub respondeu ${conn.responseCode} ao baixar a atualização. Tente de novo daqui a pouco.")
            return@Thread
          }
          val total = conn.contentLengthLong
          val digest = MessageDigest.getInstance("SHA-256")
          var done = 0L
          var shown = -1
          conn.inputStream.use { input ->
            part.outputStream().use { output ->
              val buffer = ByteArray(64 * 1024)
              while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                output.write(buffer, 0, read)
                digest.update(buffer, 0, read)
                done += read
                if (total > 0) {
                  val percent = (done * 100 / total).toInt()
                  if (percent != shown) {
                    shown = percent
                    emit(JSONObject().put("type", "progress").put("percent", percent))
                  }
                }
              }
            }
          }
          val hash = digest.digest().joinToString("") { "%02x".format(it) }
          if (hash != update.sha256) {
            part.delete()
            fail("O arquivo baixado não confere com o publicado, então foi descartado. Tente baixar de novo.")
            return@Thread
          }
          if (target.exists()) target.delete()
          if (!part.renameTo(target)) {
            fail("Não consegui guardar a atualização baixada neste aparelho.")
            return@Thread
          }
          downloaded = target
          emit(JSONObject().put("type", "ready").put("version", update.version))
        } catch (e: Exception) {
          part.delete()
          fail("O download da atualização falhou. Confira a internet e tente de novo.")
        }
      }.start()
    }

    /** Abre o instalador do Android. Quem confirma a instalação é sempre a pessoa. */
    @JavascriptInterface
    fun installUpdate() = runOnUiThread {
      val file = downloaded
      if (file == null || !file.exists()) {
        fail("Baixe a atualização primeiro.")
        return@runOnUiThread
      }
      if (Build.VERSION.SDK_INT >= 26 && !packageManager.canRequestPackageInstalls()) {
        emit(JSONObject().put("type", "permission"))
        try {
          startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName")))
        } catch (e: android.content.ActivityNotFoundException) {
          startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))
        }
        return@runOnUiThread
      }
      val uri = FileProvider.getUriForFile(this@MainActivity, "$packageName.fileprovider", file)
      val intent = Intent(Intent.ACTION_VIEW)
        .setDataAndType(uri, "application/vnd.android.package-archive")
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
      try {
        startActivity(intent)
      } catch (e: android.content.ActivityNotFoundException) {
        fail("Este aparelho não tem um instalador de APK disponível.")
      }
    }
  }

  private companion object {
    const val MANIFEST = "https://github.com/dekilled/Emma/releases/latest/download/update.json"
    const val APK_PREFIX = "https://github.com/dekilled/Emma/releases/download/"
  }
}
