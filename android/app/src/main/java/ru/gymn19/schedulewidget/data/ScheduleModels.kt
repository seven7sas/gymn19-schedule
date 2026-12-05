package ru.gymn19.schedulewidget.data

import org.json.JSONArray
import org.json.JSONObject
import java.time.LocalDate
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit

data class LessonItem(
    val num: Int,
    val subject: String,
    val room: String,
    val time: String,
    val replaced: Boolean,
    val note: String?
)

data class ScheduleResponse(
    val className: String,
    val date: String,
    val dayName: String,
    val lessons: List<LessonItem>
) {
    fun toJsonString(): String {
        val arr = JSONArray()
        for (l in lessons) {
            val obj = JSONObject()
            obj.put("num", l.num)
            obj.put("subject", l.subject)
            obj.put("room", l.room)
            obj.put("time", l.time)
            obj.put("replaced", l.replaced)
            if (l.note != null) obj.put("note", l.note) else obj.put("note", JSONObject.NULL)
            arr.put(obj)
        }
        return JSONObject().apply {
            put("className", className)
            put("date", date)
            put("dayName", dayName)
            put("lessons", arr)
        }.toString()
    }

    companion object {
        fun fromJsonString(raw: String): ScheduleResponse? = runCatching {
            val obj = JSONObject(raw)
            val className = obj.optString("className", "")
            val date = obj.optString("date", "")
            val dayName = obj.optString("dayName", "")
            val arr = obj.optJSONArray("lessons") ?: JSONArray()
            val list = buildList(arr.length()) {
                for (i in 0 until arr.length()) {
                    val item = arr.optJSONObject(i) ?: continue
                    val noteVal = if (item.isNull("note")) null else item.optString("note").takeIf { it.isNotBlank() }
                    add(
                        LessonItem(
                            num = item.optInt("num", 0),
                            subject = item.optString("subject", ""),
                            room = item.optString("room", ""),
                            time = item.optString("time", ""),
                            replaced = item.optBoolean("replaced", false),
                            note = noteVal
                        )
                    )
                }
            }
            ScheduleResponse(className, date, dayName, list)
        }.getOrNull()
    }
}

sealed class LessonTimingState {
    data class Active(val minutesLeft: Long) : LessonTimingState()
    data class Upcoming(val minutesUntil: Long) : LessonTimingState()
    data object Normal : LessonTimingState()
}

object ScheduleTimeHelper {
    private val timeFormatter = DateTimeFormatter.ofPattern("H:mm")
    private val dashRegex = Regex("[–—-]")

    fun parseTimeRange(timeStr: String): Pair<LocalTime, LocalTime>? {
        val parts = timeStr.split(dashRegex).map { it.trim() }.filter { it.isNotEmpty() }
        if (parts.size != 2) return null
        return runCatching {
            val start = LocalTime.parse(parts[0], timeFormatter)
            val end = LocalTime.parse(parts[1], timeFormatter)
            start to end
        }.getOrNull()
    }

    /**
     * Determines which lesson index is currently active or next upcoming on [scheduleDate].
     * Returns map of lesson.num -> LessonTimingState.
     */
    fun computeTimingStates(
        lessons: List<LessonItem>,
        scheduleDate: String,
        nowDate: LocalDate = LocalDate.now(),
        nowTime: LocalTime = LocalTime.now()
    ): Map<Int, LessonTimingState> {
        if (scheduleDate != nowDate.toString()) return emptyMap()
        val result = mutableMapOf<Int, LessonTimingState>()

        var activeNum: Int? = null
        var nextNum: Int? = null
        var nextMinutes: Long = Long.MAX_VALUE

        for (lesson in lessons) {
            val (start, end) = parseTimeRange(lesson.time) ?: continue
            if (!nowTime.isBefore(start) && nowTime.isBefore(end)) {
                val left = ChronoUnit.MINUTES.between(nowTime, end).coerceAtLeast(1)
                activeNum = lesson.num
                result[lesson.num] = LessonTimingState.Active(left)
                break
            }
            if (nowTime.isBefore(start)) {
                val until = ChronoUnit.MINUTES.between(nowTime, start).coerceAtLeast(1)
                if (until < nextMinutes) {
                    nextMinutes = until
                    nextNum = lesson.num
                }
            }
        }

        if (activeNum == null && nextNum != null) {
            result[nextNum] = LessonTimingState.Upcoming(nextMinutes)
        }
        return result
    }

    /**
     * Finds the next bell boundary epoch millis (start or end of a lesson today) for AlarmManager.
     */
    fun nextBoundaryMillis(
        lessons: List<LessonItem>,
        scheduleDate: String,
        nowDate: LocalDate = LocalDate.now(),
        nowTime: LocalTime = LocalTime.now()
    ): Long? {
        if (scheduleDate != nowDate.toString()) return null
        var earliest: LocalTime? = null
        for (lesson in lessons) {
            val (start, end) = parseTimeRange(lesson.time) ?: continue
            if (start.isAfter(nowTime) && (earliest == null || start.isBefore(earliest))) {
                earliest = start
            }
            if (end.isAfter(nowTime) && (earliest == null || end.isBefore(earliest))) {
                earliest = end
            }
        }
        val target = earliest ?: return null
        val zone = java.time.ZoneId.systemDefault()
        return nowDate.atTime(target).atZone(zone).toInstant().toEpochMilli() + 1_500L
    }
}
