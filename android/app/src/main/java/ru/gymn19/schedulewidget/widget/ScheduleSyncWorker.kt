package ru.gymn19.schedulewidget.widget

import android.content.Context
import androidx.work.CoroutineWorker
import androidx.work.WorkerParameters
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.util.FcmTopicManager
import ru.gymn19.schedulewidget.util.ScheduleDateHelper
import ru.gymn19.schedulewidget.util.UsagePingManager
import java.time.LocalTime

class ScheduleSyncWorker(
    appContext: Context,
    params: WorkerParameters
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result {
        val nowTime = ScheduleDateHelper.nowTimeMsk()

        // Skip network requests only overnight (23:00..06:30 MSK); Sunday and evenings are synced
        // because substitutions for the next school day are frequently posted then.
        if (nowTime.isBefore(LocalTime.of(6, 30)) ||
            nowTime.isAfter(LocalTime.of(23, 0))
        ) {
            return Result.success()
        }

        val prefs = SchedulePrefs(applicationContext)
        FcmTopicManager.syncTopics(applicationContext)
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
