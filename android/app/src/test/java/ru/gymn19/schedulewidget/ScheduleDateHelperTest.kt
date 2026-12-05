package ru.gymn19.schedulewidget

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import ru.gymn19.schedulewidget.util.ScheduleDateHelper
import java.time.LocalDate

class ScheduleDateHelperTest {

    @Test
    fun weekdayReturnsCurrentWeekMonToSat() {
        // 2026-12-09 is Wednesday
        val wednesday = LocalDate.of(2026, 12, 9)
        val week = ScheduleDateHelper.schoolWeekDates(wednesday)

        assertEquals(6, week.size)
        assertEquals(LocalDate.of(2026, 12, 7), week[0]) // Mon
        assertEquals(LocalDate.of(2026, 12, 12), week[5]) // Sat
        assertEquals(2, ScheduleDateHelper.defaultDayIndex(wednesday))
        assertEquals(2, ScheduleDateHelper.realTodayIndex(wednesday))
        assertTrue(ScheduleDateHelper.isRealToday(wednesday, wednesday))
        assertFalse(ScheduleDateHelper.isRealToday(week[0], wednesday))
    }

    @Test
    fun sundayRollsOverToUpcomingMonday() {
        // 2026-12-06 is Sunday
        val sunday = LocalDate.of(2026, 12, 6)
        val week = ScheduleDateHelper.schoolWeekDates(sunday)

        assertEquals(6, week.size)
        assertEquals(LocalDate.of(2026, 12, 7), week[0]) // Next Mon
        assertEquals(LocalDate.of(2026, 12, 12), week[5]) // Next Sat
        assertEquals(0, ScheduleDateHelper.defaultDayIndex(sunday))
        assertNull(ScheduleDateHelper.realTodayIndex(sunday))
        assertFalse(ScheduleDateHelper.isRealToday(week[0], sunday))
    }
}
