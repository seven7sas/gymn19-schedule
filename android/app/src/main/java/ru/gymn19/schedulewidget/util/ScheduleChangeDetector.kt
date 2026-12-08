package ru.gymn19.schedulewidget.util

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONObject
import ru.gymn19.schedulewidget.data.ScheduleResponse
import ru.gymn19.schedulewidget.data.ScheduleTimeHelper
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import java.util.Locale

data class DaySnapshot(
    val releaseReason: String?,
    val isShortDay: Boolean,
    val changedLessons: Map<Int, String>
) {
    fun toJsonString(): String {
        val mapObj = JSONObject()
        for ((num, fp) in changedLessons) {
            mapObj.put(num.toString(), fp)
        }
        return JSONObject().apply {
            if (releaseReason != null) put("releaseReason", releaseReason) else put("releaseReason", JSONObject.NULL)
            put("isShortDay", isShortDay)
            put("changedLessons", mapObj)
        }.toString()
    }

    companion object {
        val EMPTY = DaySnapshot(releaseReason = null, isShortDay = false, changedLessons = emptyMap())

        fun fromJsonString(raw: String): DaySnapshot? = runCatching {
            val obj = JSONObject(raw)
            val releaseReason = if (obj.isNull("releaseReason")) null
            else obj.optString("releaseReason", "").takeIf { it.isNotBlank() }
            val isShortDay = obj.optBoolean("isShortDay", false)
            val mapObj = obj.optJSONObject("changedLessons") ?: JSONObject()
            val lessonsMap = buildMap {
                for (key in mapObj.keys()) {
                    val num = key.toIntOrNull() ?: continue
                    put(num, mapObj.optString(key, ""))
                }
            }
            DaySnapshot(releaseReason, isShortDay, lessonsMap)
        }.getOrNull()
    }
}

data class NotificationBatch(
    val firstChangedDate: String?,
    val lines: List<String>
)

interface SnapshotStore {
    fun isClassInitialized(className: String): Boolean
    fun markClassInitialized(className: String)
    fun getSnapshot(className: String, dateStr: String): DaySnapshot?
    fun saveSnapshot(className: String, dateStr: String, snapshot: DaySnapshot)
    fun clearClassSnapshots(className: String)
    fun pruneOlderThan(cutoffDate: LocalDate)
}

class SharedPreferencesSnapshotStore(context: Context) : SnapshotStore {
    private val prefs: SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    private fun norm(className: String): String =
        className.trim().lowercase(Locale.ROOT).replace(Regex("\\s+"), "_")

    private fun initKey(className: String): String = "notif_init_${norm(className)}"
    private fun key(className: String, dateStr: String): String = "notified_${norm(className)}_$dateStr"
    private fun legacyKey(className: String, dateStr: String): String = "snap_${norm(className)}_$dateStr"

    override fun isClassInitialized(className: String): Boolean {
        if (className.isBlank()) return false
        if (prefs.getBoolean(initKey(className), false)) return true
        // Migration from legacy snap_<cls>_* keys: treat already-tracked class as initialized
        val legacyPrefix = "snap_${norm(className)}_"
        val hasLegacy = prefs.all.keys.any { it.startsWith(legacyPrefix) }
        if (hasLegacy) {
            prefs.edit().putBoolean(initKey(className), true).apply()
        }
        return hasLegacy
    }

    override fun markClassInitialized(className: String) {
        if (className.isBlank()) return
        prefs.edit().putBoolean(initKey(className), true).apply()
    }

    override fun getSnapshot(className: String, dateStr: String): DaySnapshot? {
        if (className.isBlank() || dateStr.isBlank()) return null
        val raw = prefs.getString(key(className, dateStr), null)
            ?: prefs.getString(legacyKey(className, dateStr), null)
            ?: return null
        return DaySnapshot.fromJsonString(raw)
    }

    override fun saveSnapshot(className: String, dateStr: String, snapshot: DaySnapshot) {
        if (className.isBlank() || dateStr.isBlank()) return
        prefs.edit()
            .putString(key(className, dateStr), snapshot.toJsonString())
            .remove(legacyKey(className, dateStr))
            .apply()
    }

    override fun clearClassSnapshots(className: String) {
        if (className.isBlank()) return
        val n = norm(className)
        val prefix = "notified_${n}_"
        val legacyPrefix = "snap_${n}_"
        val initK = initKey(className)
        val editor = prefs.edit()
        var changed = false
        if (prefs.contains(initK)) {
            editor.remove(initK)
            changed = true
        }
        for (k in prefs.all.keys) {
            if (k.startsWith(prefix) || k.startsWith(legacyPrefix)) {
                editor.remove(k)
                changed = true
            }
        }
        if (changed) editor.apply()
    }

    override fun pruneOlderThan(cutoffDate: LocalDate) {
        val cutoffStr = cutoffDate.toString()
        val editor = prefs.edit()
        var changed = false
        for (k in prefs.all.keys) {
            if (!k.startsWith("notified_") && !k.startsWith("snap_")) continue
            val datePart = k.substringAfterLast("_")
            if (datePart.length == 10 && datePart < cutoffStr) {
                editor.remove(k)
                changed = true
            }
        }
        if (changed) editor.apply()
    }

    companion object {
        private const val PREFS_NAME = "gymn19_schedule_snapshots"
    }
}

object ScheduleChangeDetector {
    private val ruLocale = Locale("ru", "RU")
    private val shortDateFormatter = DateTimeFormatter.ofPattern("EE, d MMM", ruLocale)
    private val NOTIFY_START_MSK: LocalTime = LocalTime.of(7, 0)
    private val NOTIFY_END_MSK: LocalTime = LocalTime.of(22, 30)

    /**
     * Returns today + next school day (skipping Sunday).
     * - Mon..Fri: [today, today + 1]
     * - Saturday: [Saturday, Monday]
     * - Sunday: [Monday]
     */
    fun notifiableSchoolDates(today: LocalDate = ScheduleDateHelper.todayMsk()): List<LocalDate> {
        return when (today.dayOfWeek) {
            DayOfWeek.SUNDAY -> listOf(today.plusDays(1))
            DayOfWeek.SATURDAY -> listOf(today, today.plusDays(2))
            else -> listOf(today, today.plusDays(1))
        }
    }

    fun isWithinNotificationHours(nowTime: LocalTime = ScheduleDateHelper.nowTimeMsk()): Boolean {
        return !nowTime.isBefore(NOTIFY_START_MSK) && !nowTime.isAfter(NOTIFY_END_MSK)
    }

    fun buildSnapshot(schedule: ScheduleResponse): DaySnapshot {
        val isShort = schedule.lessons.any { lesson ->
            val range = ScheduleTimeHelper.parseTimeRange(lesson.time) ?: return@any false
            ChronoUnit.MINUTES.between(range.first, range.second) <= 35L
        }
        val changed = buildMap {
            for (l in schedule.lessons) {
                if (l.replaced || l.cancelled) {
                    put(l.num, "${l.subject}|${l.room}|${l.note.orEmpty()}|${l.cancelled}")
                }
            }
        }
        return DaySnapshot(
            releaseReason = schedule.releaseReason?.trim()?.takeIf { it.isNotEmpty() },
            isShortDay = isShort,
            changedLessons = changed
        )
    }

    /**
     * Processes a batch of schedules for the current notification window (today + next school day).
     * - First run / after class switch (`!isClassInitialized`): silently saves baseline even during quiet hours.
     * - Quiet hours (outside 07:00..22:30 MSK): defers notifications without updating stored snapshots.
     * - New date entering window for an initialized class: diffs against `DaySnapshot.EMPTY` so pre-posted
     *   substitutions trigger a notification on the eve of the day.
     */
    fun processWindow(
        store: SnapshotStore,
        className: String,
        schedules: List<ScheduleResponse>,
        today: LocalDate = ScheduleDateHelper.todayMsk(),
        nowTime: LocalTime = ScheduleDateHelper.nowTimeMsk()
    ): NotificationBatch {
        if (className.isBlank() || schedules.isEmpty()) {
            return NotificationBatch(null, emptyList())
        }
        store.pruneOlderThan(today.minusDays(7))

        if (!store.isClassInitialized(className)) {
            for (schedule in schedules) {
                if (schedule.date.isNotBlank()) {
                    store.saveSnapshot(className, schedule.date, buildSnapshot(schedule))
                }
            }
            store.markClassInitialized(className)
            return NotificationBatch(null, emptyList())
        }

        if (!isWithinNotificationHours(nowTime)) {
            return NotificationBatch(null, emptyList())
        }

        val allLines = mutableListOf<String>()
        var firstChangedDate: String? = null

        for (schedule in schedules) {
            if (schedule.date.isBlank()) continue
            val newSnap = buildSnapshot(schedule)
            val oldSnap = store.getSnapshot(className, schedule.date) ?: DaySnapshot.EMPTY
            store.saveSnapshot(className, schedule.date, newSnap)

            val diff = diffSnapshots(schedule, oldSnap, newSnap)
            if (diff.isNotEmpty()) {
                if (firstChangedDate == null) firstChangedDate = schedule.date
                allLines.addAll(diff)
            }
        }

        return NotificationBatch(firstChangedDate, allLines)
    }

    private fun diffSnapshots(
        schedule: ScheduleResponse,
        oldSnap: DaySnapshot,
        newSnap: DaySnapshot
    ): List<String> {
        val dayLabel = formatShortDay(schedule.date)
        val changes = mutableListOf<String>()

        if (!newSnap.releaseReason.isNullOrBlank() && newSnap.releaseReason != oldSnap.releaseReason) {
            changes.add("$dayLabel — Освобождение класса: ${newSnap.releaseReason}")
        }

        if (!oldSnap.isShortDay && newSnap.isShortDay) {
            changes.add("$dayLabel — Короткие звонки (уроки по 30 мин)")
        }

        for ((num, fp) in newSnap.changedLessons) {
            if (oldSnap.changedLessons[num] == fp) continue
            val lesson = schedule.lessons.find { it.num == num } ?: continue
            val line = if (lesson.cancelled) {
                "$dayLabel · $num ур. — Отмена: ${lesson.subject}"
            } else {
                val roomPart = if (lesson.room.isNotBlank()) " (${lesson.room})" else ""
                val notePart = if (!lesson.note.isNullOrBlank()) " · ${lesson.note}" else ""
                "$dayLabel · $num ур. — Замена: ${lesson.subject}$roomPart$notePart"
            }
            changes.add(line)
        }

        return changes
    }

    private fun formatShortDay(dateStr: String): String {
        return runCatching {
            val d = LocalDate.parse(dateStr)
            d.format(shortDateFormatter)
                .replaceFirstChar { if (it.isLowerCase()) it.titlecase(ruLocale) else it.toString() }
        }.getOrDefault(dateStr)
    }
}
