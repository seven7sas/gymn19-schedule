package ru.gymn19.schedulewidget.data

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import ru.gymn19.schedulewidget.util.ScheduleDateHelper
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter

class SchedulePrefs(context: Context) {
    private val prefs: SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    var selectedClass: String
        get() = prefs.getString(KEY_SELECTED_CLASS, "") ?: ""
        set(value) {
            prefs.edit().putString(KEY_SELECTED_CLASS, value.trim()).apply()
        }

    var lastFetchMillis: Long
        get() = prefs.getLong(KEY_LAST_FETCH_MILLIS, 0L)
        set(value) {
            prefs.edit().putLong(KEY_LAST_FETCH_MILLIS, value).apply()
        }

    var themeMode: String
        get() = prefs.getString(KEY_THEME_MODE, THEME_SYSTEM) ?: THEME_SYSTEM
        set(value) {
            prefs.edit().putString(KEY_THEME_MODE, value).apply()
        }

    fun canManualFetch(nowMillis: Long = System.currentTimeMillis()): Boolean {
        return nowMillis - lastFetchMillis >= MANUAL_COOLDOWN_MS
    }

    fun getWidgetDayIndex(today: LocalDate = LocalDate.now()): Int {
        val savedDate = prefs.getString(KEY_WIDGET_SELECTED_ON_DATE, null)
        val todayStr = today.toString()
        if (savedDate != todayStr) {
            return ScheduleDateHelper.defaultDayIndex(today)
        }
        return prefs.getInt(KEY_WIDGET_DAY_INDEX, ScheduleDateHelper.defaultDayIndex(today))
            .coerceIn(0, 5)
    }

    fun setWidgetDayIndex(dayIndex: Int, today: LocalDate = LocalDate.now()) {
        prefs.edit()
            .putInt(KEY_WIDGET_DAY_INDEX, dayIndex.coerceIn(0, 5))
            .putString(KEY_WIDGET_SELECTED_ON_DATE, today.toString())
            .apply()
    }

    fun saveClassesList(classes: List<String>) {
        val arr = JSONArray(classes)
        prefs.edit().putString(KEY_CLASSES_JSON, arr.toString()).apply()
    }

    fun getClassesList(): List<String> {
        val raw = prefs.getString(KEY_CLASSES_JSON, null) ?: return emptyList()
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

    private fun scheduleKey(className: String, dateStr: String): String {
        val norm = className.trim().lowercase().replace(" ", "_")
        return "sched_${norm}_$dateStr"
    }

    private fun scheduleTsKey(className: String, dateStr: String): String {
        val norm = className.trim().lowercase().replace(" ", "_")
        return "sched_ts_${norm}_$dateStr"
    }

    fun saveSchedule(className: String, schedule: ScheduleResponse, nowMillis: Long = System.currentTimeMillis()) {
        val dateStr = schedule.date
        if (className.isBlank() || dateStr.isBlank()) return
        prefs.edit()
            .putString(scheduleKey(className, dateStr), schedule.toJsonString())
            .putLong(scheduleTsKey(className, dateStr), nowMillis)
            .apply()
    }

    fun getSchedule(className: String, dateStr: String): ScheduleResponse? {
        if (className.isBlank() || dateStr.isBlank()) return null
        val raw = prefs.getString(scheduleKey(className, dateStr), null) ?: return null
        return ScheduleResponse.fromJsonString(raw)
    }

    fun isScheduleFresh(
        className: String,
        dateStr: String,
        maxAgeMs: Long = WIDGET_DAY_CACHE_TTL_MS,
        nowMillis: Long = System.currentTimeMillis()
    ): Boolean {
        if (getSchedule(className, dateStr) == null) return false
        val ts = prefs.getLong(scheduleTsKey(className, dateStr), 0L)
        return ts > 0L && (nowMillis - ts) < maxAgeMs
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
        private const val KEY_WIDGET_DAY_INDEX = "widget_day_index"
        private const val KEY_WIDGET_SELECTED_ON_DATE = "widget_selected_on_date"
        private const val KEY_THEME_MODE = "app_theme_mode"

        const val THEME_SYSTEM = "system"
        const val THEME_LIGHT = "light"
        const val THEME_DARK = "dark"

        const val MANUAL_COOLDOWN_MS = 20_000L
        const val WIDGET_DAY_CACHE_TTL_MS = 15 * 60 * 1000L
    }
}
