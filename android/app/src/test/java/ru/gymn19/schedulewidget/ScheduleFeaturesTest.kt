package ru.gymn19.schedulewidget

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import ru.gymn19.schedulewidget.data.LessonItem
import ru.gymn19.schedulewidget.data.ScheduleResponse
import ru.gymn19.schedulewidget.util.ScheduleDateHelper
import ru.gymn19.schedulewidget.util.SubgroupFilterManager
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
    fun subgroupFilterSelectsSubjectAndRoom() {
        val lessons = listOf(
            LessonItem(1, "Информатика / Англ.язык", "211а / 218", "08:00–08:45", false),
            LessonItem(2, "Технология", "Техн.мальчики / Техн.девочки", "08:50–09:35", false)
        )
        val choices = mapOf(
            "Информатика / Англ.язык" to 2,
            "211а / 218" to 2,
            "Техн.мальчики / Техн.девочки" to 1
        )
        val filtered = SubgroupFilterManager.applyFilter(lessons, choices)
        assertEquals("Англ.язык", filtered[0].subject)
        assertEquals("218", filtered[0].room)
        assertEquals("Технология", filtered[1].subject)
        assertEquals("Техн.мальчики", filtered[1].room)
    }

    @Test
    fun semVerComparisonHandlesTagsAndPatchVersions() {
        assertTrue(UpdateManager.compareSemVer("v1.1.0", "1.0.0") > 0)
        assertTrue(UpdateManager.compareSemVer("1.0.1", "1.0.0") > 0)
        assertEquals(0, UpdateManager.compareSemVer("v1.0.0", "1.0.0"))
        assertTrue(UpdateManager.compareSemVer("1.0.0", "1.1.0") < 0)
    }
}
