package ru.gymn19.schedulewidget.widget

import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.util.FcmTopicManager

class ScheduleFirebaseMessagingService : FirebaseMessagingService() {

    override fun onNewToken(token: String) {
        super.onNewToken(token)
        FcmTopicManager.syncTopics(applicationContext)
    }

    override fun onMessageReceived(message: RemoteMessage) {
        super.onMessageReceived(message)
        val data = message.data
        if (data["type"] != "schedule_changed") return

        val rev = data["rev"]?.trim()?.takeIf { it.isNotEmpty() }
        val prefs = SchedulePrefs(applicationContext)
        val selectedClass = prefs.selectedClass
        if (selectedClass.isBlank() && prefs.resolveNotifyClass().isBlank()) return

        runBlocking(Dispatchers.IO) {
            withTimeoutOrNull(15_000L) {
                runCatching {
                    ScheduleSyncManager.syncBackground(
                        context = applicationContext,
                        className = selectedClass,
                        rev = rev
                    )
                }
            }
        }
    }
}
