package ru.gymn19.schedulewidget.widget

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import ru.gymn19.schedulewidget.R
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.data.ScheduleTimeHelper
import ru.gymn19.schedulewidget.ui.MainActivity
import ru.gymn19.schedulewidget.util.ScheduleDateHelper
import java.time.DayOfWeek

data class BellNotificationSignature(
    val title: String,
    val text: String,
    val targetMillis: Long
)

object BellNotificationHelper {
    private const val LEGACY_CHANNEL_ID = "bell_countdown_channel"
    private const val LEGACY_CHANNEL_V2_ID = "bell_countdown_channel_v2"
    private const val CHANNEL_ID = "bell_countdown_channel_v3"
    private const val NOTIFICATION_ID = 1902

    @Volatile
    private var lastPostedSignature: BellNotificationSignature? = null

    fun shouldSkipUpdate(
        lastSignature: BellNotificationSignature?,
        nextSignature: BellNotificationSignature,
        isNotificationActive: Boolean
    ): Boolean {
        return isNotificationActive && lastSignature == nextSignature
    }

    fun updateNotification(context: Context) {
        val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
            ?: return
        val prefs = SchedulePrefs(context)

        if (!prefs.bellCountdownEnabled) {
            cancelNotification(manager)
            return
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS)
            != PackageManager.PERMISSION_GRANTED
        ) {
            return
        }

        val today = ScheduleDateHelper.todayMsk()
        if (today.dayOfWeek == DayOfWeek.SUNDAY || prefs.selectedClass.isBlank()) {
            cancelNotification(manager)
            return
        }

        val todayStr = today.toString()
        val schedule = prefs.getSchedule(prefs.selectedClass, todayStr)
        if (schedule == null) {
            cancelNotification(manager)
            return
        }

        val status = ScheduleTimeHelper.computeBellStatus(schedule.lessons, todayStr, today)
        val targetMillis = status?.targetEndMillis
        val remainingMs = if (targetMillis != null) targetMillis - System.currentTimeMillis() else 0L
        if (status == null || targetMillis == null || remainingMs <= 1_000L) {
            cancelNotification(manager)
            return
        }

        val title: String
        val text: String
        if (!status.isBreak && status.currentLesson != null) {
            val cur = status.currentLesson
            val roomPart = if (cur.room.isNotBlank()) " (каб. ${cur.room})" else ""
            title = "${cur.num} урок • ${cur.subject}$roomPart"
            text = status.nextLesson?.let { nxt ->
                val startTime = ScheduleTimeHelper.parseTimeRange(nxt.time)?.first?.toString() ?: ""
                val nxtRoom = if (nxt.room.isNotBlank()) " (каб. ${nxt.room})" else ""
                "Далее: ${nxt.subject}$nxtRoom в $startTime"
            } ?: "Последний урок"
        } else {
            val nxt = status.nextLesson
            title = if (nxt != null) "Перемена • до ${nxt.num} урока" else "Перемена"
            text = nxt?.let {
                val roomPart = if (it.room.isNotBlank()) " — каб. ${it.room}" else ""
                "Следующий: ${it.subject}$roomPart"
            } ?: ""
        }

        val nextSignature = BellNotificationSignature(title, text, targetMillis)
        val isActive = runCatching {
            manager.activeNotifications.any { it.id == NOTIFICATION_ID }
        }.getOrDefault(false)
        if (shouldSkipUpdate(lastPostedSignature, nextSignature, isActive)) {
            return
        }

        ensureChannel(manager)

        val openIntent = Intent(context, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val pi = PendingIntent.getActivity(
            context,
            0,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val notification = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_launcher_foreground)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setUsesChronometer(true)
            .setChronometerCountDown(true)
            .setWhen(targetMillis)
            .setTimeoutAfter(remainingMs)
            .setContentIntent(pi)
            .build()

        manager.notify(NOTIFICATION_ID, notification)
        lastPostedSignature = nextSignature
    }

    private fun cancelNotification(manager: NotificationManager) {
        lastPostedSignature = null
        manager.cancel(NOTIFICATION_ID)
    }

    private fun ensureChannel(manager: NotificationManager) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            runCatching { manager.deleteNotificationChannel(LEGACY_CHANNEL_ID) }
            runCatching { manager.deleteNotificationChannel(LEGACY_CHANNEL_V2_ID) }
            if (manager.getNotificationChannel(CHANNEL_ID) != null) {
                return
            }
            val channel = NotificationChannel(
                CHANNEL_ID,
                "Таймер до звонка",
                NotificationManager.IMPORTANCE_LOW
            ).apply {
                lockscreenVisibility = Notification.VISIBILITY_PUBLIC
                setSound(null, null)
                enableVibration(false)
                enableLights(false)
                setShowBadge(false)
            }
            manager.createNotificationChannel(channel)
        }
    }
}
