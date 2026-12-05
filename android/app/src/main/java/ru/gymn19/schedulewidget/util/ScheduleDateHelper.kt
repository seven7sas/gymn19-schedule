package ru.gymn19.schedulewidget.util

import java.time.DayOfWeek
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.util.Locale

object ScheduleDateHelper {
    val SHORT_DAY_NAMES = listOf("Пн", "Вт", "Ср", "Чт", "Пт", "Сб")
    private val ruLocale = Locale("ru", "RU")
    private val headerDateFormatter = DateTimeFormatter.ofPattern("EEEE, d MMM", ruLocale)

    /**
     * Returns the 6 dates (Mon..Sat) of the active school week.
     * If [today] is Sunday, returns the upcoming week (next Mon..Sat).
     */
    fun schoolWeekDates(today: LocalDate = LocalDate.now()): List<LocalDate> {
        val monday = if (today.dayOfWeek == DayOfWeek.SUNDAY) {
            today.plusDays(1)
        } else {
            today.minusDays((today.dayOfWeek.value - DayOfWeek.MONDAY.value).toLong())
        }
        return (0L..5L).map { monday.plusDays(it) }
    }

    /**
     * Default selected day index (0..5) for [today].
     * Monday=0 .. Saturday=5; Sunday -> 0 (next Monday).
     */
    fun defaultDayIndex(today: LocalDate = LocalDate.now()): Int {
        return if (today.dayOfWeek == DayOfWeek.SUNDAY) {
            0
        } else {
            (today.dayOfWeek.value - DayOfWeek.MONDAY.value).coerceIn(0, 5)
        }
    }

    /**
     * Returns index 0..5 if [today] is Mon..Sat, or null if [today] is Sunday.
     */
    fun realTodayIndex(today: LocalDate = LocalDate.now()): Int? {
        return if (today.dayOfWeek == DayOfWeek.SUNDAY) null else defaultDayIndex(today)
    }

    fun dateForIndex(dayIndex: Int, today: LocalDate = LocalDate.now()): LocalDate {
        val clamped = dayIndex.coerceIn(0, 5)
        return schoolWeekDates(today)[clamped]
    }

    fun isRealToday(date: LocalDate, today: LocalDate = LocalDate.now()): Boolean = date == today

    fun formatHeaderDate(date: LocalDate, today: LocalDate = LocalDate.now()): String {
        val formatted = date.format(headerDateFormatter)
            .replaceFirstChar { if (it.isLowerCase()) it.titlecase(ruLocale) else it.toString() }
        return if (today.dayOfWeek == DayOfWeek.SUNDAY && date == schoolWeekDates(today)[0]) {
            "$formatted • след. учебный день"
        } else {
            formatted
        }
    }
}
