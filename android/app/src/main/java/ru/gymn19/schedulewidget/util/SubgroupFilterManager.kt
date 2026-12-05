package ru.gymn19.schedulewidget.util

import ru.gymn19.schedulewidget.data.LessonItem
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.data.ScheduleResponse

object SubgroupFilterManager {

    /**
     * Collects all unique `"A / B"` subgroup splits from [schedules] (`subject` and `room`).
     */
    fun extractSubgroupPairs(schedules: List<ScheduleResponse>): List<String> {
        val pairs = linkedSetOf<String>()
        for (schedule in schedules) {
            for (lesson in schedule.lessons) {
                if (hasTwoParts(lesson.subject)) pairs.add(lesson.subject.trim())
                if (hasTwoParts(lesson.room)) pairs.add(lesson.room.trim())
            }
        }
        return pairs.toList()
    }

    fun applyFilter(lessons: List<LessonItem>, prefs: SchedulePrefs): List<LessonItem> {
        return applyFilter(lessons, prefs.getSubgroupChoices())
    }

    fun applyFilter(lessons: List<LessonItem>, choices: Map<String, Int>): List<LessonItem> {
        if (choices.isEmpty()) return lessons
        return lessons.map { lesson ->
            val newSubject = pickPart(lesson.subject, choices[lesson.subject.trim()] ?: 0)
            val newRoom = pickPart(lesson.room, choices[lesson.room.trim()] ?: 0)
            if (newSubject == lesson.subject && newRoom == lesson.room) {
                lesson
            } else {
                lesson.copy(subject = newSubject, room = newRoom)
            }
        }
    }

    fun splitTwoParts(value: String): Pair<String, String>? {
        val parts = value.split(" / ").map { it.trim() }.filter { it.isNotEmpty() }
        return if (parts.size == 2) parts[0] to parts[1] else null
    }

    private fun hasTwoParts(value: String): Boolean = splitTwoParts(value) != null

    private fun pickPart(value: String, choice: Int): String {
        if (choice !in 1..2) return value
        val parts = splitTwoParts(value) ?: return value
        return if (choice == 1) parts.first else parts.second
    }
}
