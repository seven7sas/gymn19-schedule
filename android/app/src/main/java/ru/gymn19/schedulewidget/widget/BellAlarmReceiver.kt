package ru.gymn19.schedulewidget.widget

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.sync.ScheduleSyncManager
import java.time.LocalDate

class BellAlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        // Redraw widgets from local cache only (0 network requests)
        ScheduleWidgetProvider.notifyAllWidgets(context)
        val prefs = SchedulePrefs(context)
        val cls = prefs.selectedClass
        if (cls.isNotBlank()) {
            val cachedToday = prefs.getSchedule(cls, LocalDate.now().toString())
            ScheduleSyncManager.scheduleNextBellAlarm(context, cachedToday)
        }
    }
}
