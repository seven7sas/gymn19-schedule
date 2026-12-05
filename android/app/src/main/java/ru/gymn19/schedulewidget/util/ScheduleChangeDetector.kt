package ru.gymn19.schedulewidget.util

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONObject
import ru.gymn19.schedulewidget.data.ScheduleResponse
import ru.gymn19.schedulewidget.data.ScheduleTimeHelper
import java.time.DayOfWeek
import java.time.LocalDate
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

interface SnapshotStore {
    fun getSnapshot(className: String, dateStr: String): DaySnapshot?
    fun saveSnapshot(className: String, dateStr: String, snapshot: DaySnapshot)
    fun clearClassSnapshots(className: String)
    fun pruneOlderThan(cutoffDate: LocalDate)
}

class SharedPreferencesSnapshotStore(context: Context) : SnapshotStore {
    private val prefs: SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    private fun key(className: String, dateStr: String): String {
        val norm = className.trim().lowercase().replace(" ", "_")
        return "snap_${norm}_$dateStr"
    }

    override fun getSnapshot(className: String, dateStr: String): DaySnapshot? {
        if (className.isBlank() || dateStr.isBlank()) return null
        val raw = prefs.getString(key(className, dateStr), null) ?: return null
        return DaySnapshot.fromJsonString(raw)
    }

    override fun saveSnapshot(className: String, dateStr: String, snapshot: DaySnapshot) {
        if (className.isBlank() || dateStr.isBlank()) return
        prefs.edit().putString(key(className, dateStr), snapshot.toJsonString()).apply()
    }

    override fun clearClassSnapshots(className: String) {
        if (className.isBlank()) return
        val prefix = "snap_${className.trim().lowercase().replace(" ", "_")}_"
        val editor = prefs.edit()
        var changed = false
        for (k in prefs.all.keys) {
            if (k.startsWith(prefix)) {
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
            if (!k.startsWith("snap_")) continue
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

    /**
     * Returns today + next 2 school days (skipping Sunday).
     */
    fun trackedSchoolDates(today: LocalDate = LocalDate.now()): List<LocalDate> {
        val result = ArrayList<LocalDate>(3)
        var cursor = today
        while (result.size < 3) {
            if (cursor.dayOfWeek != DayOfWeek.SUNDAY) {
                result.add(cursor)
            }
            cursor = cursor.plusDays(1)
        }
        return result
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
     * Saves the snapshot silently (used on manual refresh in MainActivity or initial baseline).
     */
    fun saveSnapshotSilently(
        store: SnapshotStore,
        className: String,
        schedule: ScheduleResponse,
        today: LocalDate = LocalDate.now()
    ) {
        if (className.isBlank() || schedule.date.isBlank()) return
        store.pruneOlderThan(today.minusDays(3))
        store.saveSnapshot(className, schedule.date, buildSnapshot(schedule))
    }

    /**
     * Compares [schedule] against the stored snapshot for `(className, schedule.date)`.
     * On first run for this `(className, date)` (no prior snapshot), saves silently and returns empty list.
     */
    fun detectAndUpdate(
        store: SnapshotStore,
        className: String,
        schedule: ScheduleResponse,
        today: LocalDate = LocalDate.now()
    ): List<String> {
        if (className.isBlank() || schedule.date.isBlank()) return emptyList()
        store.pruneOlderThan(today.minusDays(3))

        val newSnap = buildSnapshot(schedule)
        val oldSnap = store.getSnapshot(className, schedule.date)
        store.saveSnapshot(className, schedule.date, newSnap)

        if (oldSnap == null) {
            return emptyList()
        }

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
