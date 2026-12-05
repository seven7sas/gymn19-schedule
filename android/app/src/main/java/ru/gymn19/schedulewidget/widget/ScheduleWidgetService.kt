package ru.gymn19.schedulewidget.widget

import android.content.Context
import android.content.Intent
import android.graphics.Paint
import android.view.View
import android.widget.RemoteViews
import android.widget.RemoteViewsService
import androidx.core.content.ContextCompat
import ru.gymn19.schedulewidget.R
import ru.gymn19.schedulewidget.data.LessonItem
import ru.gymn19.schedulewidget.data.LessonTimingState
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.data.ScheduleTimeHelper
import ru.gymn19.schedulewidget.util.ScheduleDateHelper
import ru.gymn19.schedulewidget.util.SubgroupFilterManager
import java.time.LocalDate

class ScheduleWidgetService : RemoteViewsService() {
    override fun onGetViewFactory(intent: Intent): RemoteViewsFactory {
        return ScheduleRemoteViewsFactory(applicationContext)
    }
}

private class ScheduleRemoteViewsFactory(
    private val context: Context
) : RemoteViewsService.RemoteViewsFactory {

    private var lessons: List<LessonItem> = emptyList()
    private var timingStates: Map<Int, LessonTimingState> = emptyMap()

    override fun onCreate() = loadFromCache()

    override fun onDataSetChanged() = loadFromCache()

    override fun onDestroy() {
        lessons = emptyList()
        timingStates = emptyMap()
    }

    private fun loadFromCache() {
        val prefs = SchedulePrefs(context)
        val selectedClass = prefs.selectedClass
        if (selectedClass.isBlank()) {
            lessons = emptyList()
            timingStates = emptyMap()
            return
        }

        val today = LocalDate.now()
        val todaySchedule = prefs.getSchedule(selectedClass, today.toString())
        val target = ScheduleDateHelper.resolveWidgetTarget(
            manualDayIndexToday = prefs.getManualWidgetDayIndexToday(today),
            autoTomorrowEnabled = prefs.autoTomorrowEnabled,
            todaySchedule = todaySchedule,
            nowDate = today
        )

        val schedule = prefs.getSchedule(selectedClass, target.date.toString())
        if (schedule == null) {
            lessons = emptyList()
            timingStates = emptyMap()
            return
        }

        lessons = SubgroupFilterManager.applyFilter(schedule.lessons, prefs)
        timingStates = if (!target.isAutoTomorrow && ScheduleDateHelper.isRealToday(target.date, today)) {
            ScheduleTimeHelper.computeTimingStates(lessons, schedule.date, today)
        } else {
            emptyMap()
        }
    }

    override fun getCount(): Int = lessons.size

    override fun getViewAt(position: Int): RemoteViews {
        val item = lessons.getOrNull(position)
            ?: return RemoteViews(context.packageName, R.layout.widget_lesson_row)

        val themeMode = SchedulePrefs(context).themeMode
        val themedCtx = ScheduleWidgetProvider.resolveThemedContext(context, themeMode)
        val primaryColor = ContextCompat.getColor(themedCtx, R.color.text_primary)
        val secondaryColor = ContextCompat.getColor(themedCtx, R.color.text_secondary)
        val replacedColor = ContextCompat.getColor(themedCtx, R.color.accent_replaced)

        val views = RemoteViews(context.packageName, R.layout.widget_lesson_row)
        views.setTextViewText(R.id.tvRowNum, item.num.toString())
        views.setTextColor(R.id.tvRowNum, primaryColor)
        views.setTextViewText(R.id.tvRowSubject, item.subject.ifBlank { "Урок" })
        views.setTextViewText(R.id.tvRowTime, item.time)
        views.setTextColor(R.id.tvRowTime, secondaryColor)

        if (item.cancelled) {
            views.setInt(R.id.tvRowSubject, "setPaintFlags", Paint.STRIKE_THRU_TEXT_FLAG or Paint.ANTI_ALIAS_FLAG)
            views.setTextColor(R.id.tvRowSubject, secondaryColor)
        } else {
            views.setInt(R.id.tvRowSubject, "setPaintFlags", Paint.ANTI_ALIAS_FLAG)
            views.setTextColor(R.id.tvRowSubject, primaryColor)
        }

        val badgeBg = when (themeMode) {
            SchedulePrefs.THEME_DARK -> R.drawable.bg_badge_num_dark
            SchedulePrefs.THEME_LIGHT -> R.drawable.bg_badge_num_light
            else -> R.drawable.bg_badge_num
        }
        val roomBg = when (themeMode) {
            SchedulePrefs.THEME_DARK -> R.drawable.bg_room_pill_dark
            SchedulePrefs.THEME_LIGHT -> R.drawable.bg_room_pill_light
            else -> R.drawable.bg_room_pill
        }
        views.setInt(R.id.tvRowNum, "setBackgroundResource", badgeBg)
        views.setInt(R.id.tvRowRoom, "setBackgroundResource", roomBg)

        if (item.cancelled) {
            views.setViewVisibility(R.id.tvRowRoom, View.VISIBLE)
            views.setTextViewText(R.id.tvRowRoom, "Отмена")
            views.setTextColor(R.id.tvRowRoom, replacedColor)
        } else if (item.room.isNotBlank()) {
            views.setViewVisibility(R.id.tvRowRoom, View.VISIBLE)
            views.setTextViewText(R.id.tvRowRoom, item.room)
            views.setTextColor(R.id.tvRowRoom, primaryColor)
        } else {
            views.setViewVisibility(R.id.tvRowRoom, View.GONE)
        }

        if (!item.note.isNullOrBlank()) {
            views.setViewVisibility(R.id.tvRowNote, View.VISIBLE)
            views.setTextViewText(R.id.tvRowNote, item.note)
            views.setTextColor(R.id.tvRowNote, replacedColor)
        } else {
            views.setViewVisibility(R.id.tvRowNote, View.GONE)
        }

        val timing = if (item.cancelled) LessonTimingState.Normal else (timingStates[item.num] ?: LessonTimingState.Normal)
        val bgRes = when {
            item.replaced || item.cancelled -> when (themeMode) {
                SchedulePrefs.THEME_DARK -> R.drawable.bg_widget_row_replaced_dark
                SchedulePrefs.THEME_LIGHT -> R.drawable.bg_widget_row_replaced_light
                else -> R.drawable.bg_widget_row_replaced
            }
            timing !is LessonTimingState.Normal -> when (themeMode) {
                SchedulePrefs.THEME_DARK -> R.drawable.bg_widget_row_active_dark
                SchedulePrefs.THEME_LIGHT -> R.drawable.bg_widget_row_active_light
                else -> R.drawable.bg_widget_row_active
            }
            else -> when (themeMode) {
                SchedulePrefs.THEME_DARK -> R.drawable.bg_widget_row_normal_dark
                SchedulePrefs.THEME_LIGHT -> R.drawable.bg_widget_row_normal_light
                else -> R.drawable.bg_widget_row_normal
            }
        }
        views.setInt(R.id.widgetRowRoot, "setBackgroundResource", bgRes)
        views.setOnClickFillInIntent(R.id.widgetRowRoot, Intent())
        return views
    }

    override fun getLoadingView(): RemoteViews? = null
    override fun getViewTypeCount(): Int = 1
    override fun getItemId(position: Int): Long =
        lessons.getOrNull(position)?.num?.toLong() ?: position.toLong()

    override fun hasStableIds(): Boolean = true
}
