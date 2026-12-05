package ru.gymn19.schedulewidget.sync

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import ru.gymn19.schedulewidget.data.ScheduleDateHelper
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.data.ScheduleResponse
import ru.gymn19.schedulewidget.data.ScheduleTimeHelper
import ru.gymn19.schedulewidget.network.ScheduleApiClient
import ru.gymn19.schedulewidget.widget.BellAlarmReceiver
import ru.gymn19.schedulewidget.widget.ScheduleWidgetProvider
import java.time.LocalDate
import java.time.LocalTime
import java.util.concurrent.TimeUnit

object ScheduleSyncManager {
    private const val WORK_NAME = "gymn19_schedule_periodic_sync"
    private const val ALARM_REQUEST_CODE = 1901

    fun ensurePeriodicSyncScheduled(context: Context) {
        val constraints = Constraints.Builder()
            .setRequiredNetworkType(NetworkType.CONNECTED)
            .build()

        val request = PeriodicWorkRequestBuilder<ScheduleSyncWorker>(30, TimeUnit.MINUTES)
            .setConstraints(constraints)
            .build()

        WorkManager.getInstance(context.applicationContext).enqueueUniquePeriodicWork(
            WORK_NAME,
            ExistingPeriodicWorkPolicy.KEEP,
            request
        )
    }

    suspend fun syncClassDate(
        context: Context,
        className: String,
        dateStr: String
    ): Result<ScheduleResponse> {
        val prefs = SchedulePrefs(context)
        val result = ScheduleApiClient.fetchSchedule(className, dateStr)
        val schedule = result.getOrElse { return Result.failure(it) }

        prefs.saveSchedule(className, schedule)
        prefs.lastFetchMillis = System.currentTimeMillis()

        if (dateStr == LocalDate.now().toString()) {
            scheduleNextBellAlarm(context, schedule)
        }
        ScheduleWidgetProvider.notifyAllWidgets(context)
        return Result.success(schedule)
    }

    suspend fun syncBackground(context: Context, className: String): Result<ScheduleResponse> {
        val today = LocalDate.now()
        val currentSchoolDate = ScheduleDateHelper.dateForIndex(
            ScheduleDateHelper.defaultDayIndex(today),
            today
        )
        val res = syncClassDate(context, className, currentSchoolDate.toString())

        // After 15:00, also prefetch tomorrow so next day is ready
        if (LocalTime.now().isAfter(LocalTime.of(15, 0))) {
            val tomorrow = today.plusDays(1)
            ScheduleApiClient.fetchSchedule(className, tomorrow.toString())
                .onSuccess { SchedulePrefs(context).saveSchedule(className, it) }
        }
        return res
    }

    fun scheduleNextBellAlarm(context: Context, todaySchedule: ScheduleResponse?) {
        val schedule = todaySchedule ?: return
        val triggerAt = ScheduleTimeHelper.nextBoundaryMillis(schedule.lessons, schedule.date)
            ?: return

        val alarmManager = context.getSystemService(Context.ALARM_SERVICE) as? AlarmManager ?: return
        val intent = Intent(context.applicationContext, BellAlarmReceiver::class.java)
        val pi = PendingIntent.getBroadcast(
            context.applicationContext,
            ALARM_REQUEST_CODE,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        runCatching {
            alarmManager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, pi)
        }
    }
}
