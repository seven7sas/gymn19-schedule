package ru.gymn19.schedulewidget.widget

import android.Manifest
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
import ru.gymn19.schedulewidget.ui.MainActivity
import java.time.LocalDate

object ScheduleChangeNotifier {
    private const val CHANNEL_ID = "schedule_changes_channel"
    private const val BASE_NOTIFICATION_ID = 2000
    const val EXTRA_TARGET_DATE = "extra_target_date"
    const val EXTRA_TARGET_CLASS = "extra_target_class"

    fun notificationIdForDate(dateStr: String): Int {
        return runCatching {
            BASE_NOTIFICATION_ID + (LocalDate.parse(dateStr).toEpochDay().toInt() and 0x7FFF)
        }.getOrDefault(BASE_NOTIFICATION_ID)
    }

    fun showChanges(
        context: Context,
        className: String,
        changes: List<String>,
        firstChangedDate: String
    ) {
        if (changes.isEmpty()) return

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS)
            != PackageManager.PERMISSION_GRANTED
        ) {
            return
        }

        val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
            ?: return
        ensureChannel(manager)

        val notificationId = notificationIdForDate(firstChangedDate)
        val openIntent = Intent(context, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
            putExtra(EXTRA_TARGET_DATE, firstChangedDate)
            putExtra(EXTRA_TARGET_CLASS, className)
        }
        val pi = PendingIntent.getActivity(
            context,
            notificationId,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val builder = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_launcher_foreground)
            .setAutoCancel(true)
            .setContentIntent(pi)
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)

        if (changes.size == 1) {
            builder
                .setContentTitle("$className • Новое изменение в расписании")
                .setContentText(changes[0])
                .setStyle(NotificationCompat.BigTextStyle().bigText(changes[0]))
        } else {
            val inbox = NotificationCompat.InboxStyle()
            for (line in changes.take(6)) {
                inbox.addLine("• $line")
            }
            if (changes.size > 6) {
                inbox.setSummaryText("И ещё ${changes.size - 6}")
            }
            builder
                .setContentTitle("$className • Изменения в расписании (${changes.size})")
                .setContentText(changes[0])
                .setStyle(inbox)
        }

        manager.notify(notificationId, builder.build())
    }

    private fun ensureChannel(manager: NotificationManager) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val channel = NotificationChannel(
                CHANNEL_ID,
                "Замены и отмены",
                NotificationManager.IMPORTANCE_DEFAULT
            )
            manager.createNotificationChannel(channel)
        }
    }
}
