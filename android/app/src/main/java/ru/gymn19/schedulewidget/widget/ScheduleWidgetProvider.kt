package ru.gymn19.schedulewidget.widget

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.Bundle
import android.view.View
import android.widget.RemoteViews
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import ru.gymn19.schedulewidget.R
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.ui.MainActivity
import ru.gymn19.schedulewidget.util.ScheduleDateHelper

class ScheduleWidgetProvider : AppWidgetProvider() {

    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray
    ) {
        ScheduleSyncManager.ensurePeriodicSyncScheduled(context)
        for (appWidgetId in appWidgetIds) {
            updateWidget(context, appWidgetManager, appWidgetId)
        }
    }

    override fun onAppWidgetOptionsChanged(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetId: Int,
        newOptions: Bundle
    ) {
        super.onAppWidgetOptionsChanged(context, appWidgetManager, appWidgetId, newOptions)
        updateWidget(context, appWidgetManager, appWidgetId)
    }

    override fun onReceive(context: Context, intent: Intent) {
        super.onReceive(context, intent)
        when (intent.action) {
            Intent.ACTION_CONFIGURATION_CHANGED -> notifyAllWidgets(context)
            ACTION_REFRESH -> {
                val prefs = SchedulePrefs(context)
                val selectedClass = prefs.selectedClass
                if (selectedClass.isBlank() || !prefs.canManualFetch()) {
                    notifyAllWidgets(context)
                    return
                }
                prefs.recordManualAttempt()
                val today = ScheduleDateHelper.todayMsk()
                val target = ScheduleDateHelper.resolveWidgetTarget(
                    prefs.getManualWidgetDayIndexToday(today),
                    prefs.autoTomorrowEnabled,
                    prefs.getSchedule(selectedClass, today.toString()),
                    today
                )
                val pendingResult = goAsync()
                CoroutineScope(SupervisorJob() + Dispatchers.IO).launch {
                    try {
                        ScheduleSyncManager.syncClassDate(context, selectedClass, target.date.toString())
                    } finally {
                        pendingResult.finish()
                    }
                }
            }
            ACTION_SELECT_DAY -> {
                val dayIndex = intent.getIntExtra(EXTRA_DAY_INDEX, -1)
                if (dayIndex !in 0..5) return

                val prefs = SchedulePrefs(context)
                val selectedClass = prefs.selectedClass
                val today = ScheduleDateHelper.todayMsk()
                val todaySchedule = if (selectedClass.isNotBlank()) {
                    prefs.getSchedule(selectedClass, today.toString())
                } else {
                    null
                }
                val autoTarget = ScheduleDateHelper.resolveWidgetTarget(
                    manualDayIndexToday = null,
                    autoTomorrowEnabled = prefs.autoTomorrowEnabled,
                    todaySchedule = todaySchedule,
                    nowDate = today
                )
                if (dayIndex == autoTarget.dayIndex) {
                    prefs.clearManualWidgetDay()
                } else {
                    prefs.setWidgetDayIndex(dayIndex, today)
                }

                if (selectedClass.isBlank()) {
                    notifyAllWidgets(context)
                    return
                }

                val targetDate = ScheduleDateHelper.dateForIndex(dayIndex, today).toString()
                if (prefs.isScheduleFresh(selectedClass, targetDate)) {
                    notifyAllWidgets(context)
                } else {
                    notifyAllWidgets(context)
                    val pendingResult = goAsync()
                    CoroutineScope(SupervisorJob() + Dispatchers.IO).launch {
                        try {
                            ScheduleSyncManager.syncClassDate(context, selectedClass, targetDate)
                        } finally {
                            pendingResult.finish()
                        }
                    }
                }
            }
        }
    }

    companion object {
        const val ACTION_REFRESH = "ru.gymn19.schedulewidget.ACTION_REFRESH"
        const val ACTION_SELECT_DAY = "ru.gymn19.schedulewidget.ACTION_SELECT_DAY"
        const val EXTRA_DAY_INDEX = "extra_day_index"

        private val DAY_VIEW_IDS = intArrayOf(
            R.id.tvWidgetDay0,
            R.id.tvWidgetDay1,
            R.id.tvWidgetDay2,
            R.id.tvWidgetDay3,
            R.id.tvWidgetDay4,
            R.id.tvWidgetDay5
        )

        fun notifyAllWidgets(context: Context) {
            val appCtx = context.applicationContext
            val manager = AppWidgetManager.getInstance(appCtx)
            val ids = manager.getAppWidgetIds(
                ComponentName(appCtx, ScheduleWidgetProvider::class.java)
            )
            if (ids.isEmpty()) return
            manager.notifyAppWidgetViewDataChanged(ids, R.id.lvWidgetLessons)
            for (id in ids) {
                updateWidget(appCtx, manager, id)
            }
        }

        fun resolveThemedContext(context: Context, themeMode: String): Context {
            val nightMask = when (themeMode) {
                SchedulePrefs.THEME_DARK -> Configuration.UI_MODE_NIGHT_YES
                SchedulePrefs.THEME_LIGHT -> Configuration.UI_MODE_NIGHT_NO
                else -> return context
            }
            val config = Configuration(context.resources.configuration)
            config.uiMode = (config.uiMode and Configuration.UI_MODE_NIGHT_MASK.inv()) or nightMask
            return context.createConfigurationContext(config)
        }

        private fun updateWidget(
            context: Context,
            appWidgetManager: AppWidgetManager,
            appWidgetId: Int
        ) {
            val prefs = SchedulePrefs(context)
            val themeMode = prefs.themeMode
            val themedCtx = resolveThemedContext(context, themeMode)
            val selectedClass = prefs.selectedClass
            val today = ScheduleDateHelper.todayMsk()
            val todaySchedule = if (selectedClass.isNotBlank()) {
                prefs.getSchedule(selectedClass, today.toString())
            } else {
                null
            }
            val target = ScheduleDateHelper.resolveWidgetTarget(
                manualDayIndexToday = prefs.getManualWidgetDayIndexToday(today),
                autoTomorrowEnabled = prefs.autoTomorrowEnabled,
                todaySchedule = todaySchedule,
                nowDate = today
            )
            val cached = if (selectedClass.isNotBlank()) {
                prefs.getSchedule(selectedClass, target.date.toString())
            } else {
                null
            }

            val views = RemoteViews(context.packageName, R.layout.widget_schedule)

            val containerBg = when (themeMode) {
                SchedulePrefs.THEME_DARK -> R.drawable.bg_widget_container_dark
                SchedulePrefs.THEME_LIGHT -> R.drawable.bg_widget_container_light
                else -> R.drawable.bg_widget_container
            }
            val classPillBg = when (themeMode) {
                SchedulePrefs.THEME_DARK -> R.drawable.bg_class_pill_dark
                SchedulePrefs.THEME_LIGHT -> R.drawable.bg_class_pill_light
                else -> R.drawable.bg_class_pill
            }
            views.setInt(android.R.id.background, "setBackgroundResource", containerBg)
            views.setInt(R.id.tvWidgetClass, "setBackgroundResource", classPillBg)

            val accentColor = ContextCompat.getColor(themedCtx, R.color.accent_primary)
            val primaryColor = ContextCompat.getColor(themedCtx, R.color.text_primary)
            val secondaryColor = ContextCompat.getColor(themedCtx, R.color.text_secondary)
            val replacedColor = ContextCompat.getColor(themedCtx, R.color.accent_replaced)

            views.setTextViewText(R.id.tvWidgetClass, selectedClass.ifBlank { "Класс" })
            views.setTextColor(R.id.tvWidgetClass, accentColor)

            val headerDayText = if (target.isAutoTomorrow) {
                "${ScheduleDateHelper.SHORT_DAY_NAMES[target.dayIndex]} • Завтра"
            } else {
                ScheduleDateHelper.formatHeaderDate(target.date, today)
            }
            views.setTextViewText(R.id.tvWidgetDay, headerDayText)
            views.setTextColor(R.id.tvWidgetDay, primaryColor)
            views.setTextViewText(R.id.tvWidgetTime, prefs.formatLastUpdateTime())
            views.setTextColor(R.id.tvWidgetTime, secondaryColor)
            views.setInt(R.id.btnWidgetRefresh, "setColorFilter", primaryColor)

            val realTodayIdx = ScheduleDateHelper.realTodayIndex(today)
            val daySelectedBg = when (themeMode) {
                SchedulePrefs.THEME_DARK -> R.drawable.bg_widget_day_selected_dark
                SchedulePrefs.THEME_LIGHT -> R.drawable.bg_widget_day_selected_light
                else -> R.drawable.bg_widget_day_selected
            }
            val dayTodayBg = when (themeMode) {
                SchedulePrefs.THEME_DARK -> R.drawable.bg_widget_day_today_dark
                SchedulePrefs.THEME_LIGHT -> R.drawable.bg_widget_day_today_light
                else -> R.drawable.bg_widget_day_today
            }

            for (i in 0..5) {
                val viewId = DAY_VIEW_IDS[i]
                val baseName = ScheduleDateHelper.SHORT_DAY_NAMES[i]
                val isSelected = i == target.dayIndex
                val isToday = realTodayIdx == i

                views.setTextViewText(viewId, if (isToday) "•$baseName" else baseName)
                when {
                    isSelected -> {
                        views.setInt(viewId, "setBackgroundResource", daySelectedBg)
                        views.setTextColor(viewId, accentColor)
                    }
                    isToday -> {
                        views.setInt(viewId, "setBackgroundResource", dayTodayBg)
                        views.setTextColor(viewId, primaryColor)
                    }
                    else -> {
                        views.setInt(viewId, "setBackgroundResource", 0)
                        views.setTextColor(viewId, secondaryColor)
                    }
                }

                val dayIntent = Intent(context, ScheduleWidgetProvider::class.java).apply {
                    action = ACTION_SELECT_DAY
                    putExtra(EXTRA_DAY_INDEX, i)
                }
                val dayPending = PendingIntent.getBroadcast(
                    context,
                    100 + i,
                    dayIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
                )
                views.setOnClickPendingIntent(viewId, dayPending)
            }

            // Release reason banner
            val releaseReason = cached?.releaseReason
            if (!releaseReason.isNullOrBlank()) {
                val bannerBg = when (themeMode) {
                    SchedulePrefs.THEME_DARK -> R.drawable.bg_widget_row_replaced_dark
                    SchedulePrefs.THEME_LIGHT -> R.drawable.bg_widget_row_replaced_light
                    else -> R.drawable.bg_widget_row_replaced
                }
                views.setViewVisibility(R.id.tvWidgetReleaseBanner, View.VISIBLE)
                views.setTextViewText(R.id.tvWidgetReleaseBanner, releaseReason)
                views.setTextColor(R.id.tvWidgetReleaseBanner, replacedColor)
                views.setInt(R.id.tvWidgetReleaseBanner, "setBackgroundResource", bannerBg)
            } else {
                views.setViewVisibility(R.id.tvWidgetReleaseBanner, View.GONE)
            }

            val openAppIntent = Intent(context, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
            }
            val openAppPending = PendingIntent.getActivity(
                context,
                0,
                openAppIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            views.setOnClickPendingIntent(R.id.widgetHeader, openAppPending)
            views.setOnClickPendingIntent(R.id.tvWidgetEmpty, openAppPending)
            views.setPendingIntentTemplate(R.id.lvWidgetLessons, openAppPending)

            val refreshIntent = Intent(context, ScheduleWidgetProvider::class.java).apply {
                action = ACTION_REFRESH
            }
            val refreshPending = PendingIntent.getBroadcast(
                context,
                1,
                refreshIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            views.setOnClickPendingIntent(R.id.btnWidgetRefresh, refreshPending)

            val serviceIntent = Intent(context, ScheduleWidgetService::class.java).apply {
                putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, appWidgetId)
                data = Uri.parse(toUri(Intent.URI_INTENT_SCHEME))
            }
            views.setRemoteAdapter(R.id.lvWidgetLessons, serviceIntent)
            views.setEmptyView(R.id.lvWidgetLessons, R.id.tvWidgetEmpty)

            val emptyText = when {
                selectedClass.isBlank() -> context.getString(R.string.widget_empty_hint)
                cached != null && cached.lessons.isEmpty() -> context.getString(R.string.empty_no_lessons)
                cached == null -> "Нажмите ↻ для загрузки"
                else -> context.getString(R.string.widget_empty_hint)
            }
            views.setTextViewText(R.id.tvWidgetEmpty, emptyText)
            views.setTextColor(R.id.tvWidgetEmpty, secondaryColor)
            views.setViewVisibility(
                R.id.lvWidgetLessons,
                if (cached == null || cached.lessons.isEmpty()) View.GONE else View.VISIBLE
            )

            appWidgetManager.updateAppWidget(appWidgetId, views)
        }
    }
}
