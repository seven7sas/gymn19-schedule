package ru.gymn19.schedulewidget.data

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter

class SchedulePrefs(context: Context) {
    private val prefs: SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    var selectedClass: String
        get() = prefs.getString(KEY_SELECTED_CLASS, "") ?: ""
        set(value) = prefs.edit().putString(KEY_SELECTED_CLASS, value.trim()).apply()

    var lastFetchMillis: Long
        get() = prefs.getLong(KEY_LAST_FETCH_MILLIS, 0L)
        set(value) = prefs.edit().putLong(KEY_LAST_FETCH_MILLIS, value).apply()

    var themeMode: String
        get() = prefs.getString(KEY_THEME_MODE, THEME_SYSTEM) ?: THEME_SYSTEM
        set(value) = prefs.edit().putString(KEY_THEME_MODE, value).apply()

    var autoTomorrowEnabled: Boolean
        get() = prefs.getBoolean(KEY_AUTO_TOMORROW, true)
        set(value) = prefs.edit().putBoolean(KEY_AUTO_TOMORROW, value).apply()

    var bellCountdownEnabled: Boolean
        get() = prefs.getBoolean(KEY_BELL_COUNTDOWN, false)
        set(value) = prefs.edit().putBoolean(KEY_BELL_COUNTDOWN, value).apply()

    var lastUpdateCheckMillis: Long
        get() = prefs.getLong(KEY_LAST_UPDATE_CHECK, 0L)
        set(value) = prefs.edit().putLong(KEY_LAST_UPDATE_CHECK, value).apply()

    fun canManualFetch(nowMillis: Long = System.currentTimeMillis()): Boolean {
        return nowMillis - lastFetchMillis >= MANUAL_COOLDOWN_MS
    }

    fun getManualWidgetDayIndexToday(today: LocalDate = LocalDate.now()): Int? {
        val savedDate = prefs.getString(KEY_WIDGET_SELECTED_ON_DATE, null)
        if (savedDate != today.toString()) return null
        val idx = prefs.getInt(KEY_WIDGET_DAY_INDEX, -1)
        return if (idx in 0..5) idx else null
    }

    fun setWidgetDayIndex(dayIndex: Int, today: LocalDate = LocalDate.now()) {
        prefs.edit()
            .putInt(KEY_WIDGET_DAY_INDEX, dayIndex.coerceIn(0, 5))
            .putString(KEY_WIDGET_SELECTED_ON_DATE, today.toString())
            .apply()
    }

    fun clearManualWidgetDay() {
        prefs.edit()
            .remove(KEY_WIDGET_DAY_INDEX)
            .remove(KEY_WIDGET_SELECTED_ON_DATE)
            .apply()
    }

    fun saveClassesList(classes: List<String>) {
        prefs.edit().putString(KEY_CLASSES_JSON, JSONArray(classes).toString()).apply()
    }

    fun getClassesList(): List<String> = readStringList(KEY_CLASSES_JSON)

    fun saveTeachersList(teachers: List<String>, nowMillis: Long = System.currentTimeMillis()) {
        prefs.edit()
            .putString(KEY_TEACHERS_JSON, JSONArray(teachers).toString())
            .putLong(KEY_TEACHERS_TS, nowMillis)
            .apply()
    }

    fun getTeachersList(): List<String> = readStringList(KEY_TEACHERS_JSON)

    fun isTeachersListFresh(nowMillis: Long = System.currentTimeMillis()): Boolean {
        val ts = prefs.getLong(KEY_TEACHERS_TS, 0L)
        return ts > 0L && (nowMillis - ts) < TEACHERS_TTL_MS && getTeachersList().isNotEmpty()
    }

    private fun readStringList(key: String): List<String> {
        val raw = prefs.getString(key, null) ?: return emptyList()
        return runCatching {
            val arr = JSONArray(raw)
            buildList(arr.length()) {
                for (i in 0 until arr.length()) {
                    val v = arr.optString(i).trim()
                    if (v.isNotEmpty()) add(v)
                }
            }
        }.getOrDefault(emptyList())
    }

    private fun normKey(s: String): String = s.trim().lowercase().replace(" ", "_")

    fun saveSchedule(className: String, schedule: ScheduleResponse, nowMillis: Long = System.currentTimeMillis()) {
        val dateStr = schedule.date
        if (className.isBlank() || dateStr.isBlank()) return
        val k = normKey(className)
        prefs.edit()
            .putString("sched_${k}_$dateStr", schedule.toJsonString())
            .putLong("sched_ts_${k}_$dateStr", nowMillis)
            .apply()
    }

    fun getSchedule(className: String, dateStr: String): ScheduleResponse? {
        if (className.isBlank() || dateStr.isBlank()) return null
        val raw = prefs.getString("sched_${normKey(className)}_$dateStr", null) ?: return null
        return ScheduleResponse.fromJsonString(raw)
    }

    fun getAllCachedSchedulesForClass(className: String): List<ScheduleResponse> {
        if (className.isBlank()) return emptyList()
        val prefix = "sched_${normKey(className)}_"
        return prefs.all.entries
            .filter { it.key.startsWith(prefix) && it.value is String }
            .mapNotNull { ScheduleResponse.fromJsonString(it.value as String) }
    }

    fun isScheduleFresh(
        className: String,
        dateStr: String,
        maxAgeMs: Long = WIDGET_DAY_CACHE_TTL_MS,
        nowMillis: Long = System.currentTimeMillis()
    ): Boolean {
        if (getSchedule(className, dateStr) == null) return false
        val ts = prefs.getLong("sched_ts_${normKey(className)}_$dateStr", 0L)
        return ts > 0L && (nowMillis - ts) < maxAgeMs
    }

    fun saveTeacherSchedule(teacherName: String, schedule: TeacherScheduleResponse, nowMillis: Long = System.currentTimeMillis()) {
        if (teacherName.isBlank() || schedule.date.isBlank()) return
        val k = normKey(teacherName)
        prefs.edit()
            .putString("tsched_${k}_${schedule.date}", schedule.toJsonString())
            .putLong("tsched_ts_${k}_${schedule.date}", nowMillis)
            .apply()
    }

    fun getTeacherScheduleIfFresh(
        teacherName: String,
        dateStr: String,
        nowMillis: Long = System.currentTimeMillis()
    ): TeacherScheduleResponse? {
        val k = normKey(teacherName)
        val ts = prefs.getLong("tsched_ts_${k}_$dateStr", 0L)
        if (ts <= 0L || (nowMillis - ts) >= DIRECTORY_TTL_MS) return null
        val raw = prefs.getString("tsched_${k}_$dateStr", null) ?: return null
        return TeacherScheduleResponse.fromJsonString(raw)
    }

    fun saveFreeRooms(response: FreeRoomsResponse, nowMillis: Long = System.currentTimeMillis()) {
        if (response.date.isBlank()) return
        prefs.edit()
            .putString("rooms_${response.date}", response.toJsonString())
            .putLong("rooms_ts_${response.date}", nowMillis)
            .apply()
    }

    fun getFreeRoomsIfFresh(
        dateStr: String,
        nowMillis: Long = System.currentTimeMillis()
    ): FreeRoomsResponse? {
        val ts = prefs.getLong("rooms_ts_$dateStr", 0L)
        if (ts <= 0L || (nowMillis - ts) >= DIRECTORY_TTL_MS) return null
        val raw = prefs.getString("rooms_$dateStr", null) ?: return null
        return FreeRoomsResponse.fromJsonString(raw)
    }

    fun getSubgroupChoices(): Map<String, Int> {
        val raw = prefs.getString(KEY_SUBGROUP_CHOICES, null) ?: return emptyMap()
        return runCatching {
            val obj = JSONObject(raw)
            buildMap {
                for (key in obj.keys()) {
                    put(key, obj.optInt(key, 0).coerceIn(0, 2))
                }
            }
        }.getOrDefault(emptyMap())
    }

    fun saveSubgroupChoices(choices: Map<String, Int>) {
        val obj = JSONObject()
        for ((k, v) in choices) {
            if (v in 1..2) obj.put(k, v)
        }
        prefs.edit().putString(KEY_SUBGROUP_CHOICES, obj.toString()).apply()
    }

    fun formatLastUpdateTime(): String {
        val ts = lastFetchMillis
        if (ts <= 0L) return "--:--"
        val time = Instant.ofEpochMilli(ts).atZone(ZoneId.systemDefault()).toLocalTime()
        return time.format(DateTimeFormatter.ofPattern("HH:mm"))
    }

    companion object {
        private const val PREFS_NAME = "gymn19_schedule_prefs"
        private const val KEY_SELECTED_CLASS = "selected_class"
        private const val KEY_LAST_FETCH_MILLIS = "last_fetch_millis"
        private const val KEY_CLASSES_JSON = "cached_classes_json"
        private const val KEY_TEACHERS_JSON = "cached_teachers_json"
        private const val KEY_TEACHERS_TS = "cached_teachers_ts"
        private const val KEY_WIDGET_DAY_INDEX = "widget_day_index"
        private const val KEY_WIDGET_SELECTED_ON_DATE = "widget_selected_on_date"
        private const val KEY_THEME_MODE = "app_theme_mode"
        private const val KEY_AUTO_TOMORROW = "auto_tomorrow_enabled"
        private const val KEY_BELL_COUNTDOWN = "bell_countdown_enabled"
        private const val KEY_LAST_UPDATE_CHECK = "last_update_check_millis"
        private const val KEY_SUBGROUP_CHOICES = "subgroup_choices_json"

        const val THEME_SYSTEM = "system"
        const val THEME_LIGHT = "light"
        const val THEME_DARK = "dark"

        const val MANUAL_COOLDOWN_MS = 20_000L
        const val WIDGET_DAY_CACHE_TTL_MS = 15 * 60 * 1000L
        const val DIRECTORY_TTL_MS = 10 * 60 * 1000L
        const val TEACHERS_TTL_MS = 24 * 60 * 60 * 1000L
    }
}
