package ru.gymn19.schedulewidget.widget

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.util.ScheduleDateHelper

class BellAlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        ScheduleWidgetProvider.notifyAllWidgets(context)
        BellNotificationHelper.updateNotification(context)
        val prefs = SchedulePrefs(context)
        val cls = prefs.selectedClass
        if (cls.isNotBlank()) {
            val cachedToday = prefs.getSchedule(cls, ScheduleDateHelper.todayMsk().toString())
            ScheduleSyncManager.scheduleNextBellAlarm(context, cachedToday)
        }
    }
}
