package ru.gymn19.schedulewidget

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import ru.gymn19.schedulewidget.data.LessonItem
import ru.gymn19.schedulewidget.data.ScheduleResponse
import ru.gymn19.schedulewidget.util.ScheduleDateHelper
import ru.gymn19.schedulewidget.util.UpdateManager
import java.time.LocalDate
import java.time.LocalTime

class ScheduleFeaturesTest {

    @Test
    fun autoSwitchIgnoresCancelledLastLessonAndRollsSatToMon() {
        // Saturday 2026-12-12: lesson 4 ends at 11:25, lesson 5 is cancelled
        val saturday = LocalDate.of(2026, 12, 12)
        val schedule = ScheduleResponse(
            className = "9а",
            date = saturday.toString(),
            dayName = "Суббота",
            lessons = listOf(
                LessonItem(4, "Литература", "к1", "10:40–11:25", replaced = false, cancelled = false),
                LessonItem(5, "Технология", "101", "11:40–12:25", replaced = true, cancelled = true)
            )
        )

        // At 11:30 (after lesson 4, before cancelled lesson 5), should already switch to Monday
        val target = ScheduleDateHelper.resolveWidgetTarget(
            manualDayIndexToday = null,
            autoTomorrowEnabled = true,
            todaySchedule = schedule,
            nowDate = saturday,
            nowTime = LocalTime.of(11, 30)
        )
        assertTrue(target.isAutoTomorrow)
        assertEquals(LocalDate.of(2026, 12, 14), target.date) // Monday
        assertEquals(0, target.dayIndex)

        // At 11:00 (during lesson 4), stays on Saturday
        val during = ScheduleDateHelper.resolveWidgetTarget(
            manualDayIndexToday = null,
            autoTomorrowEnabled = true,
            todaySchedule = schedule,
            nowDate = saturday,
            nowTime = LocalTime.of(11, 0)
        )
        assertFalse(during.isAutoTomorrow)
        assertEquals(saturday, during.date)
    }

    @Test
    fun autoSwitchIgnoresWindowAsLastLesson() {
        val wednesday = LocalDate.of(2026, 12, 9)
        val schedule = ScheduleResponse(
            className = "9а",
            date = wednesday.toString(),
            dayName = "Среда",
            lessons = listOf(
                LessonItem(4, "Физика", "320", "10:40–11:25", replaced = false, cancelled = false),
                LessonItem(5, "Окно", "", "11:40–12:25", replaced = true, cancelled = false)
            )
        )

        // At 11:30 (after lesson 4, while lesson 5 is a window), should switch to Thursday
        val target = ScheduleDateHelper.resolveWidgetTarget(
            manualDayIndexToday = null,
            autoTomorrowEnabled = true,
            todaySchedule = schedule,
            nowDate = wednesday,
            nowTime = LocalTime.of(11, 30)
        )
        assertTrue(target.isAutoTomorrow)
        assertEquals(LocalDate.of(2026, 12, 10), target.date)
        assertEquals(3, target.dayIndex)
    }

    @Test
    fun semVerComparisonHandlesTagsAndPatchVersions() {
        assertTrue(UpdateManager.compareSemVer("v1.1.0", "1.0.0") > 0)
        assertTrue(UpdateManager.compareSemVer("1.0.1", "1.0.0") > 0)
        assertEquals(0, UpdateManager.compareSemVer("v1.0.0", "1.0.0"))
        assertTrue(UpdateManager.compareSemVer("1.0.0", "1.1.0") < 0)
    }
}
