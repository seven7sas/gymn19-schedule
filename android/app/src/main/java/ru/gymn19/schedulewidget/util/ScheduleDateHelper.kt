package ru.gymn19.schedulewidget.util

import ru.gymn19.schedulewidget.data.ScheduleResponse
import ru.gymn19.schedulewidget.data.ScheduleTimeHelper
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import java.util.Locale

data class WidgetTargetDay(
    val date: LocalDate,
    val dayIndex: Int,
    val isAutoTomorrow: Boolean
)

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

    fun defaultDayIndex(today: LocalDate = LocalDate.now()): Int {
        return if (today.dayOfWeek == DayOfWeek.SUNDAY) {
            0
        } else {
            (today.dayOfWeek.value - DayOfWeek.MONDAY.value).coerceIn(0, 5)
        }
    }

    fun realTodayIndex(today: LocalDate = LocalDate.now()): Int? {
        return if (today.dayOfWeek == DayOfWeek.SUNDAY) null else defaultDayIndex(today)
    }

    fun dateForIndex(dayIndex: Int, today: LocalDate = LocalDate.now()): LocalDate {
        val clamped = dayIndex.coerceIn(0, 5)
        return schoolWeekDates(today)[clamped]
    }

    fun isRealToday(date: LocalDate, today: LocalDate = LocalDate.now()): Boolean = date == today

    fun nextSchoolDate(today: LocalDate = LocalDate.now()): LocalDate {
        return when (today.dayOfWeek) {
            DayOfWeek.SATURDAY -> today.plusDays(2) // Monday next week
            else -> today.plusDays(1)
        }
    }

    fun shouldAutoSwitchToTomorrow(
        todaySchedule: ScheduleResponse?,
        nowDate: LocalDate = LocalDate.now(),
        nowTime: LocalTime = LocalTime.now()
    ): Boolean {
        if (nowDate.dayOfWeek == DayOfWeek.SUNDAY) return false
        val lastEnd = todaySchedule?.let { ScheduleTimeHelper.lastLessonEndTime(it.lessons) }
        return if (lastEnd != null) {
            nowTime.isAfter(lastEnd)
        } else {
            nowTime.isAfter(LocalTime.of(16, 0))
        }
    }

    fun resolveWidgetTarget(
        manualDayIndexToday: Int?,
        autoTomorrowEnabled: Boolean,
        todaySchedule: ScheduleResponse?,
        nowDate: LocalDate = LocalDate.now(),
        nowTime: LocalTime = LocalTime.now()
    ): WidgetTargetDay {
        if (manualDayIndexToday != null) {
            val clamped = manualDayIndexToday.coerceIn(0, 5)
            return WidgetTargetDay(
                date = dateForIndex(clamped, nowDate),
                dayIndex = clamped,
                isAutoTomorrow = false
            )
        }
        if (autoTomorrowEnabled && shouldAutoSwitchToTomorrow(todaySchedule, nowDate, nowTime)) {
            val nextDate = nextSchoolDate(nowDate)
            val nextIdx = (nextDate.dayOfWeek.value - DayOfWeek.MONDAY.value).coerceIn(0, 5)
            return WidgetTargetDay(
                date = nextDate,
                dayIndex = nextIdx,
                isAutoTomorrow = true
            )
        }
        val defIdx = defaultDayIndex(nowDate)
        return WidgetTargetDay(
            date = dateForIndex(defIdx, nowDate),
            dayIndex = defIdx,
            isAutoTomorrow = false
        )
    }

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
