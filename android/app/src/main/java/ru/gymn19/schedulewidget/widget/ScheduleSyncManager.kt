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
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.data.ScheduleResponse
import ru.gymn19.schedulewidget.data.ScheduleTimeHelper
import ru.gymn19.schedulewidget.network.ScheduleApiClient
import ru.gymn19.schedulewidget.util.ScheduleChangeDetector
import ru.gymn19.schedulewidget.util.SharedPreferencesSnapshotStore
import java.time.LocalDate
import java.util.concurrent.TimeUnit

object ScheduleSyncManager {
    private const val WORK_NAME = "gymn19_schedule_periodic_sync"
    private const val ALARM_REQUEST_CODE = 1901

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

    suspend fun syncClassDate(
        context: Context,
        className: String,
        dateStr: String,
        silentSnapshot: Boolean = true
    ): Result<ScheduleResponse> {
        val prefs = SchedulePrefs(context)
        val result = ScheduleApiClient.fetchSchedule(className, dateStr)
        val schedule = result.getOrElse { return Result.failure(it) }

        prefs.saveSchedule(className, schedule)
        prefs.lastFetchMillis = System.currentTimeMillis()

        val notifyClass = prefs.resolveNotifyClass()
        if (silentSnapshot && notifyClass.equals(className, ignoreCase = true)) {
            val store = SharedPreferencesSnapshotStore(context)
            ScheduleChangeDetector.saveSnapshotSilently(store, notifyClass, schedule)
        }

        if (dateStr == LocalDate.now().toString()) {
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
    ): Result<ScheduleResponse> {
        val prefs = SchedulePrefs(context)
        val store = SharedPreferencesSnapshotStore(context)
        val today = LocalDate.now()
        val trackedDates = ScheduleChangeDetector.trackedSchoolDates(today)
        val notifyClass = prefs.resolveNotifyClass()
        val notifySameAsMain = className.isNotBlank() && notifyClass.equals(className, ignoreCase = true)

        var firstResult: Result<ScheduleResponse>? = null
        val allChanges = mutableListOf<String>()
        var firstChangedDate: String? = null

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
                    val dayChanges = ScheduleChangeDetector.detectAndUpdate(store, notifyClass, schedule, today)
                    if (dayChanges.isNotEmpty()) {
                        if (firstChangedDate == null) firstChangedDate = dateStr
                        allChanges.addAll(dayChanges)
                    }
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

                val dayChanges = ScheduleChangeDetector.detectAndUpdate(store, notifyClass, schedule, today)
                if (dayChanges.isNotEmpty()) {
                    if (firstChangedDate == null) firstChangedDate = dateStr
                    allChanges.addAll(dayChanges)
                }
            }
        }

        if (prefs.changeNotificationsEnabled && notifyClass.isNotBlank() &&
            allChanges.isNotEmpty() && firstChangedDate != null
        ) {
            ScheduleChangeNotifier.showChanges(context, notifyClass, allChanges, firstChangedDate)
        }

        return firstResult ?: Result.failure(IllegalStateException("No dates synced"))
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
