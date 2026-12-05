package ru.gymn19.schedulewidget.widget

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import ru.gymn19.schedulewidget.data.SchedulePrefs
import java.time.LocalDate

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        ScheduleSyncManager.ensurePeriodicSyncScheduled(context)
        ScheduleWidgetProvider.notifyAllWidgets(context)
        BellNotificationHelper.updateNotification(context)

        val prefs = SchedulePrefs(context)
        val cls = prefs.selectedClass
        if (cls.isNotBlank()) {
            val todaySchedule = prefs.getSchedule(cls, LocalDate.now().toString())
            ScheduleSyncManager.scheduleNextBellAlarm(context, todaySchedule)
        }
    }
}
