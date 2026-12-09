package ru.gymn19.schedulewidget.data

import org.json.JSONArray
import org.json.JSONObject
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit

data class LessonGroupItem(
    val subject: String,
    val teacher: String = "",
    val room: String = "",
    val replaced: Boolean = false,
    val cancelled: Boolean = false,
    val status: String? = null
)

data class LessonItem(
    val num: Int,
    val subject: String,
    val room: String,
    val time: String,
    val replaced: Boolean,
    val cancelled: Boolean = false,
    val note: String? = null,
    val teacher: String? = null,
    val groups: List<LessonGroupItem> = emptyList()
)

data class ScheduleResponse(
    val className: String,
    val date: String,
    val dayName: String,
    val releaseReason: String? = null,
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
            obj.put("cancelled", l.cancelled)
            if (l.note != null) obj.put("note", l.note) else obj.put("note", JSONObject.NULL)
            if (!l.teacher.isNullOrBlank()) obj.put("teacher", l.teacher)
            if (l.groups.isNotEmpty()) {
                val groupsArr = JSONArray()
                for (g in l.groups) {
                    groupsArr.put(JSONObject().apply {
                        put("subject", g.subject)
                        put("teacher", g.teacher)
                        put("room", g.room)
                        put("replaced", g.replaced)
                        put("cancelled", g.cancelled)
                        if (!g.status.isNullOrBlank()) put("status", g.status)
                    })
                }
                obj.put("groups", groupsArr)
            }
            arr.put(obj)
        }
        return JSONObject().apply {
            put("className", className)
            put("date", date)
            put("dayName", dayName)
            if (releaseReason != null) put("releaseReason", releaseReason) else put("releaseReason", JSONObject.NULL)
            put("lessons", arr)
        }.toString()
    }

    companion object {
        fun fromJsonString(raw: String): ScheduleResponse? = runCatching {
            val obj = JSONObject(raw)
            val className = obj.optString("className", "")
            val date = obj.optString("date", "")
            val dayName = obj.optString("dayName", "")
            val releaseReason = if (obj.isNull("releaseReason")) null
            else obj.optString("releaseReason", "").takeIf { it.isNotBlank() }

            val arr = obj.optJSONArray("lessons") ?: JSONArray()
            val list = buildList(arr.length()) {
                for (i in 0 until arr.length()) {
                    val item = arr.optJSONObject(i) ?: continue
                    val noteVal = if (item.isNull("note")) null
                    else item.optString("note", "").takeIf { it.isNotBlank() }
                    val teacherVal = if (item.isNull("teacher")) null
                    else item.optString("teacher", "").takeIf { it.isNotBlank() }
                    val groupsArr = item.optJSONArray("groups")
                    val groupsList = if (groupsArr == null) emptyList() else buildList(groupsArr.length()) {
                        for (j in 0 until groupsArr.length()) {
                            val gObj = groupsArr.optJSONObject(j) ?: continue
                            val statusVal = if (gObj.isNull("status")) null
                            else gObj.optString("status", "").takeIf { it.isNotBlank() }
                            add(
                                LessonGroupItem(
                                    subject = gObj.optString("subject", ""),
                                    teacher = gObj.optString("teacher", ""),
                                    room = gObj.optString("room", ""),
                                    replaced = gObj.optBoolean("replaced", false),
                                    cancelled = gObj.optBoolean("cancelled", false),
                                    status = statusVal
                                )
                            )
                        }
                    }
                    add(
                        LessonItem(
                            num = item.optInt("num", 0),
                            subject = item.optString("subject", ""),
                            room = item.optString("room", ""),
                            time = item.optString("time", ""),
                            replaced = item.optBoolean("replaced", false),
                            cancelled = item.optBoolean("cancelled", false),
                            note = noteVal,
                            teacher = teacherVal,
                            groups = groupsList
                        )
                    )
                }
            }
            ScheduleResponse(className, date, dayName, releaseReason, list)
        }.getOrNull()
    }
}

data class TeacherLessonItem(
    val num: Int,
    val time: String,
    val className: String,
    val subject: String,
    val room: String,
    val replaced: Boolean,
    val cancelled: Boolean,
    val note: String?
)

data class TeacherScheduleResponse(
    val teacherName: String,
    val date: String,
    val dayName: String,
    val lessons: List<TeacherLessonItem>
) {
    fun toJsonString(): String {
        val arr = JSONArray()
        for (l in lessons) {
            arr.put(JSONObject().apply {
                put("num", l.num)
                put("time", l.time)
                put("className", l.className)
                put("subject", l.subject)
                put("room", l.room)
                put("replaced", l.replaced)
                put("cancelled", l.cancelled)
                if (l.note != null) put("note", l.note) else put("note", JSONObject.NULL)
            })
        }
        return JSONObject().apply {
            put("teacherName", teacherName)
            put("date", date)
            put("dayName", dayName)
            put("lessons", arr)
        }.toString()
    }

    companion object {
        fun fromJsonString(raw: String): TeacherScheduleResponse? = runCatching {
            val obj = JSONObject(raw)
            val arr = obj.optJSONArray("lessons") ?: JSONArray()
            val list = buildList(arr.length()) {
                for (i in 0 until arr.length()) {
                    val item = arr.optJSONObject(i) ?: continue
                    val noteVal = if (item.isNull("note")) null
                    else item.optString("note", "").takeIf { it.isNotBlank() }
                    add(
                        TeacherLessonItem(
                            num = item.optInt("num", 0),
                            time = item.optString("time", ""),
                            className = item.optString("className", ""),
                            subject = item.optString("subject", ""),
                            room = item.optString("room", ""),
                            replaced = item.optBoolean("replaced", false),
                            cancelled = item.optBoolean("cancelled", false),
                            note = noteVal
                        )
                    )
                }
            }
            TeacherScheduleResponse(
                teacherName = obj.optString("teacherName", ""),
                date = obj.optString("date", ""),
                dayName = obj.optString("dayName", ""),
                lessons = list
            )
        }.getOrNull()
    }
}

data class FreeRoomsByLesson(
    val num: Int,
    val time: String,
    val freeRooms: List<String>,
    val busyCount: Int
)

data class FreeRoomsResponse(
    val date: String,
    val dayName: String,
    val totalRooms: Int,
    val byLesson: List<FreeRoomsByLesson>
) {
    fun toJsonString(): String {
        val arr = JSONArray()
        for (item in byLesson) {
            arr.put(JSONObject().apply {
                put("num", item.num)
                put("time", item.time)
                put("freeRooms", JSONArray(item.freeRooms))
                put("busyCount", item.busyCount)
            })
        }
        return JSONObject().apply {
            put("date", date)
            put("dayName", dayName)
            put("totalRooms", totalRooms)
            put("byLesson", arr)
        }.toString()
    }

    companion object {
        fun fromJsonString(raw: String): FreeRoomsResponse? = runCatching {
            val obj = JSONObject(raw)
            val arr = obj.optJSONArray("byLesson") ?: JSONArray()
            val list = buildList(arr.length()) {
                for (i in 0 until arr.length()) {
                    val item = arr.optJSONObject(i) ?: continue
                    val roomsArr = item.optJSONArray("freeRooms") ?: JSONArray()
                    val rooms = buildList(roomsArr.length()) {
                        for (j in 0 until roomsArr.length()) {
                            val r = roomsArr.optString(j).trim()
                            if (r.isNotEmpty()) add(r)
                        }
                    }
                    add(
                        FreeRoomsByLesson(
                            num = item.optInt("num", 0),
                            time = item.optString("time", ""),
                            freeRooms = rooms,
                            busyCount = item.optInt("busyCount", 0)
                        )
                    )
                }
            }
            FreeRoomsResponse(
                date = obj.optString("date", ""),
                dayName = obj.optString("dayName", ""),
                totalRooms = obj.optInt("totalRooms", 0),
                byLesson = list
            )
        }.getOrNull()
    }
}

sealed class LessonTimingState {
    data class Active(val minutesLeft: Long) : LessonTimingState()
    data class Upcoming(val minutesUntil: Long) : LessonTimingState()
    data object Normal : LessonTimingState()
}

data class BellStatus(
    val currentLesson: LessonItem?,
    val nextLesson: LessonItem?,
    val targetEndMillis: Long?,
    val isBreak: Boolean
)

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
            if (lesson.cancelled) continue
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

    fun computeBellStatus(
        lessons: List<LessonItem>,
        scheduleDate: String,
        nowDate: LocalDate = ru.gymn19.schedulewidget.util.ScheduleDateHelper.todayMsk(),
        nowTime: LocalTime = ru.gymn19.schedulewidget.util.ScheduleDateHelper.nowTimeMsk()
    ): BellStatus? {
        if (scheduleDate != nowDate.toString()) return null
        val activeLessons = lessons.filter { !it.cancelled }
        if (activeLessons.isEmpty()) return null

        val zone = ru.gymn19.schedulewidget.util.ScheduleDateHelper.MSK_OFFSET
        for (idx in activeLessons.indices) {
            val lesson = activeLessons[idx]
            val (start, end) = parseTimeRange(lesson.time) ?: continue
            if (!nowTime.isBefore(start) && nowTime.isBefore(end)) {
                val endMillis = nowDate.atTime(end).atZone(zone).toInstant().toEpochMilli()
                val next = activeLessons.getOrNull(idx + 1)
                return BellStatus(
                    currentLesson = lesson,
                    nextLesson = next,
                    targetEndMillis = endMillis,
                    isBreak = false
                )
            }
            if (nowTime.isBefore(start)) {
                val startMillis = nowDate.atTime(start).atZone(zone).toInstant().toEpochMilli()
                return BellStatus(
                    currentLesson = null,
                    nextLesson = lesson,
                    targetEndMillis = startMillis,
                    isBreak = true
                )
            }
        }
        return null
    }

    fun lastLessonEndTime(lessons: List<LessonItem>): LocalTime? {
        return lessons
            .filter { !it.cancelled && !it.subject.trim().equals("Окно", ignoreCase = true) }
            .mapNotNull { parseTimeRange(it.time)?.second }
            .maxOrNull()
    }

    fun nextBoundaryMillis(
        lessons: List<LessonItem>,
        scheduleDate: String,
        nowDate: LocalDate = ru.gymn19.schedulewidget.util.ScheduleDateHelper.todayMsk(),
        nowTime: LocalTime = ru.gymn19.schedulewidget.util.ScheduleDateHelper.nowTimeMsk()
    ): Long? {
        if (scheduleDate != nowDate.toString()) return null
        var earliest: LocalTime? = null
        for (lesson in lessons) {
            if (lesson.cancelled) continue
            val (start, end) = parseTimeRange(lesson.time) ?: continue
            if (start.isAfter(nowTime) && (earliest == null || start.isBefore(earliest))) {
                earliest = start
            }
            if (end.isAfter(nowTime) && (earliest == null || end.isBefore(earliest))) {
                earliest = end
            }
        }
        val target = earliest ?: return null
        val zone = ru.gymn19.schedulewidget.util.ScheduleDateHelper.MSK_OFFSET
        return nowDate.atTime(target).atZone(zone).toInstant().toEpochMilli() + 500L
    }
}
