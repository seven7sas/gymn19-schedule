package ru.gymn19.schedulewidget

import android.app.Application
import androidx.appcompat.app.AppCompatDelegate
import com.google.android.material.color.DynamicColors
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.util.FcmTopicManager

class Gymn19App : Application() {
    override fun onCreate() {
        super.onCreate()
        DynamicColors.applyToActivitiesIfAvailable(this)
        applySavedTheme(SchedulePrefs(this).themeMode)
        FcmTopicManager.syncTopics(this)
    }

    companion object {
        fun applySavedTheme(mode: String) {
            val nightMode = when (mode) {
                SchedulePrefs.THEME_LIGHT -> AppCompatDelegate.MODE_NIGHT_NO
                SchedulePrefs.THEME_DARK -> AppCompatDelegate.MODE_NIGHT_YES
                else -> AppCompatDelegate.MODE_NIGHT_FOLLOW_SYSTEM
            }
            AppCompatDelegate.setDefaultNightMode(nightMode)
        }
    }
}
