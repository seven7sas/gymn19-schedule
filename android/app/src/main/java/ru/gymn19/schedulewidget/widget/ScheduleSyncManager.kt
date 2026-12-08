package ru.gymn19.schedulewidget.widget

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.data.ScheduleResponse
import ru.gymn19.schedulewidget.data.ScheduleTimeHelper
import ru.gymn19.schedulewidget.network.ScheduleApiClient
import ru.gymn19.schedulewidget.util.ScheduleChangeDetector
import ru.gymn19.schedulewidget.util.ScheduleDateHelper
import ru.gymn19.schedulewidget.util.SharedPreferencesSnapshotStore
import java.util.concurrent.TimeUnit

object ScheduleSyncManager {
    private const val WORK_NAME = "gymn19_schedule_periodic_sync"
    private const val ALARM_REQUEST_CODE = 1901
    private val backgroundSyncMutex = Mutex()

    fun ensurePeriodicSyncScheduled(context: Context) {
        val constraints = Constraints.Builder()
            .setRequiredNetworkType(NetworkType.CONNECTED)
            .build()

        val request = PeriodicWorkRequestBuilder<ScheduleSyncWorker>(15, TimeUnit.MINUTES)
            .setConstraints(constraints)
            .build()

        WorkManager.getInstance(context.applicationContext).enqueueUniquePeriodicWork(
            WORK_NAME,
            ExistingPeriodicWorkPolicy.UPDATE,
            request
        )
    }

    /**
     * Manual / UI / widget fetch for a single date.
     * Intentionally does NOT touch notification snapshots so browsing future days
     * never suppresses eve-of-day change notifications.
     */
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

        if (dateStr == ScheduleDateHelper.todayMsk().toString()) {
            scheduleNextBellAlarm(context, schedule)
            BellNotificationHelper.updateNotification(context)
        }
        ScheduleWidgetProvider.notifyAllWidgets(context)
        return Result.success(schedule)
    }

    suspend fun syncBackground(
        context: Context,
        className: String,
        rev: String? = null
    ): Result<ScheduleResponse> = backgroundSyncMutex.withLock {
        val prefs = SchedulePrefs(context)
        val store = SharedPreferencesSnapshotStore(context)
        val today = ScheduleDateHelper.todayMsk()
        val nowTime = ScheduleDateHelper.nowTimeMsk()
        val trackedDates = ScheduleChangeDetector.notifiableSchoolDates(today)
        val notifyClass = prefs.resolveNotifyClass()
        val notifySameAsMain = className.isNotBlank() && notifyClass.equals(className, ignoreCase = true)

        var firstResult: Result<ScheduleResponse>? = null
        val notifySchedules = mutableListOf<ScheduleResponse>()

        if (className.isNotBlank()) {
            for (date in trackedDates) {
                val dateStr = date.toString()
                val res = ScheduleApiClient.fetchSchedule(className, dateStr, rev = rev)
                if (firstResult == null) {
                    firstResult = res
                }
                val schedule = res.getOrNull() ?: continue
                prefs.saveSchedule(className, schedule)
                prefs.lastFetchMillis = System.currentTimeMillis()

                if (notifySameAsMain) {
                    notifySchedules.add(schedule)
                }

                if (date == today) {
                    scheduleNextBellAlarm(context, schedule)
                    BellNotificationHelper.updateNotification(context)
                }
            }
            ScheduleWidgetProvider.notifyAllWidgets(context)
        }

        if (notifyClass.isNotBlank() && !notifySameAsMain) {
            for (date in trackedDates) {
                val dateStr = date.toString()
                val res = ScheduleApiClient.fetchSchedule(notifyClass, dateStr, rev = rev)
                if (firstResult == null) {
                    firstResult = res
                }
                val schedule = res.getOrNull() ?: continue
                prefs.saveSchedule(notifyClass, schedule)
                notifySchedules.add(schedule)
            }
        }

        if (notifyClass.isNotBlank() && notifySchedules.isNotEmpty()) {
            val batch = ScheduleChangeDetector.processWindow(
                store = store,
                className = notifyClass,
                schedules = notifySchedules,
                today = today,
                nowTime = nowTime
            )
            if (prefs.changeNotificationsEnabled && batch.lines.isNotEmpty() && batch.firstChangedDate != null) {
                ScheduleChangeNotifier.showChanges(
                    context = context,
                    className = notifyClass,
                    changes = batch.lines,
                    firstChangedDate = batch.firstChangedDate
                )
            }
        }

        firstResult ?: Result.failure(IllegalStateException("No dates synced"))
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
            val canExact = android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.S ||
                alarmManager.canScheduleExactAlarms()
            if (canExact) {
                alarmManager.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, pi)
            } else {
                alarmManager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, pi)
            }
        }
    }
}
