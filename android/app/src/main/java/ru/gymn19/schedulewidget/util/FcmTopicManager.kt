package ru.gymn19.schedulewidget.util

import android.content.Context
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import ru.gymn19.schedulewidget.data.SchedulePrefs
import java.util.Locale

data class TopicDelta(
    val toSubscribe: Set<String>,
    val toUnsubscribe: Set<String>
)

object FcmTopicManager {
    const val GLOBAL_TOPIC = "gymn19_all"
    private const val PREFS_NAME = "gymn19_fcm_topics"
    private const val KEY_SUBSCRIBED_TOPICS = "subscribed_fcm_topics"

    /**
     * Deterministic ASCII FCM topic name for a class: `cls_<lowercase_utf8_hex>`.
     * Matches Rust `class_to_fcm_topic` byte-for-byte.
     */
    fun classToTopic(className: String): String {
        val normalized = className.trim().lowercase(Locale.ROOT)
        val bytes = normalized.toByteArray(Charsets.UTF_8)
        val sb = StringBuilder(4 + bytes.size * 2)
        sb.append("cls_")
        for (b in bytes) {
            sb.append(String.format(Locale.US, "%02x", b.toInt() and 0xFF))
        }
        return sb.toString()
    }

    fun computeTargetTopics(selectedClass: String, notifyClass: String): Set<String> {
        val targets = LinkedHashSet<String>()
        targets.add(GLOBAL_TOPIC)
        if (selectedClass.isNotBlank()) {
            targets.add(classToTopic(selectedClass))
        }
        if (notifyClass.isNotBlank()) {
            targets.add(classToTopic(notifyClass))
        }
        return targets
    }

    fun computeDelta(currentTopics: Set<String>, targetTopics: Set<String>): TopicDelta {
        val toSubscribe = targetTopics - currentTopics
        val toUnsubscribe = currentTopics - targetTopics
        return TopicDelta(toSubscribe = toSubscribe, toUnsubscribe = toUnsubscribe)
    }

    fun syncTopics(context: Context) {
        val appContext = context.applicationContext
        val firebaseReady = runCatching {
            FirebaseApp.getApps(appContext).isNotEmpty()
        }.getOrDefault(false)
        if (!firebaseReady) return

        val prefs = SchedulePrefs(appContext)
        val targetTopics = computeTargetTopics(prefs.selectedClass, prefs.resolveNotifyClass())

        val topicPrefs = appContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val currentTopics = topicPrefs.getStringSet(KEY_SUBSCRIBED_TOPICS, emptySet())
            ?.toSet()
            .orEmpty()

        val delta = computeDelta(currentTopics, targetTopics)
        if (delta.toSubscribe.isEmpty() && delta.toUnsubscribe.isEmpty()) {
            return
        }

        val messaging = runCatching { FirebaseMessaging.getInstance() }.getOrNull() ?: return
        for (topic in delta.toUnsubscribe) {
            runCatching { messaging.unsubscribeFromTopic(topic) }
        }
        for (topic in delta.toSubscribe) {
            runCatching { messaging.subscribeToTopic(topic) }
        }

        topicPrefs.edit().putStringSet(KEY_SUBSCRIBED_TOPICS, targetTopics).apply()
    }
}
