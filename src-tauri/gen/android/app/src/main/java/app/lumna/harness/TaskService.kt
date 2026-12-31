package app.lumna.harness

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder

/** Notificação fixa enquanto a Emma trabalha, para o Android não congelar a tarefa. */
class TaskService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    getSystemService(NotificationManager::class.java)
      .createNotificationChannel(NotificationChannel(CHANNEL, "Tarefas em andamento", NotificationManager.IMPORTANCE_LOW))
    val open = PendingIntent.getActivity(
      this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
    val note = Notification.Builder(this, CHANNEL)
      .setSmallIcon(R.drawable.ic_task)
      .setContentTitle("Emma está trabalhando")
      .setContentText("Toque para acompanhar")
      .setContentIntent(open)
      .setOngoing(true)
      .build()
    try {
      if (Build.VERSION.SDK_INT >= 29) {
        startForeground(1, note, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
      } else {
        startForeground(1, note)
      }
    } catch (e: IllegalStateException) {
      stopSelf()
    }
    return START_NOT_STICKY
  }

  /** Android 15 em diante: acabaram as 6 horas diárias em segundo plano. */
  override fun onTimeout(startId: Int, fgsType: Int) = stopSelf()

  private companion object {
    const val CHANNEL = "tarefas"
  }
}
