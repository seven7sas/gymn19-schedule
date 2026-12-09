package ru.gymn19.schedulewidget.widget

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.util.ScheduleDateHelper

class BellAlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        ScheduleWidgetProvider.notifyAllWidgets(context)
        BellNotificationHelper.updateNotification(context)
        val prefs = SchedulePrefs(context)
        val cls = prefs.selectedClass
        if (cls.isNotBlank()) {
            val today = ScheduleDateHelper.todayMsk()
            val cachedToday = prefs.getSchedule(cls, today.toString())
            ScheduleSyncManager.scheduleNextBellAlarm(context, cachedToday)

            val target = ScheduleDateHelper.resolveWidgetTarget(
                manualDayIndexToday = prefs.getManualWidgetDayIndexToday(today),
                autoTomorrowEnabled = prefs.autoTomorrowEnabled,
                todaySchedule = cachedToday,
                nowDate = today
            )
            val targetDateStr = target.date.toString()
            if (target.isAutoTomorrow && prefs.getSchedule(cls, targetDateStr) == null) {
                val pendingResult = goAsync()
                CoroutineScope(SupervisorJob() + Dispatchers.IO).launch {
                    try {
                        ScheduleSyncManager.syncClassDate(context, cls, targetDateStr)
                    } finally {
                        pendingResult.finish()
                    }
                }
            }
        }
    }
}
