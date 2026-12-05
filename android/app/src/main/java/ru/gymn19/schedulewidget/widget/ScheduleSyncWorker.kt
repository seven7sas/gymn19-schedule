package ru.gymn19.schedulewidget.widget

import android.content.Context
import androidx.work.CoroutineWorker
import androidx.work.WorkerParameters
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.util.UsagePingManager
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalTime

class ScheduleSyncWorker(
    appContext: Context,
    params: WorkerParameters
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result {
        val nowDate = LocalDate.now()
        val nowTime = LocalTime.now()

        // Skip network requests on Sunday or outside 06:30..17:00
        if (nowDate.dayOfWeek == DayOfWeek.SUNDAY ||
            nowTime.isBefore(LocalTime.of(6, 30)) ||
            nowTime.isAfter(LocalTime.of(17, 0))
        ) {
            return Result.success()
        }

        val prefs = SchedulePrefs(applicationContext)
        UsagePingManager.pingIfNeeded(applicationContext)
        val selectedClass = prefs.selectedClass
        if (selectedClass.isBlank() && prefs.resolveNotifyClass().isBlank()) {
            return Result.success()
        }

        return ScheduleSyncManager.syncBackground(applicationContext, selectedClass)
            .fold(
                onSuccess = { Result.success() },
                onFailure = { Result.retry() }
            )
    }
}
