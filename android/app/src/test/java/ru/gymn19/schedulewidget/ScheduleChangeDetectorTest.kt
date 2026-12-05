package ru.gymn19.schedulewidget

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import ru.gymn19.schedulewidget.data.LessonItem
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.data.ScheduleResponse
import ru.gymn19.schedulewidget.util.DaySnapshot
import ru.gymn19.schedulewidget.util.ScheduleChangeDetector
import ru.gymn19.schedulewidget.util.SnapshotStore
import java.time.LocalDate

class ScheduleChangeDetectorTest {

    private class InMemorySnapshotStore : SnapshotStore {
        private val map = mutableMapOf<String, DaySnapshot>()
        override fun getSnapshot(className: String, dateStr: String): DaySnapshot? =
            map["${className.lowercase()}_$dateStr"]

        override fun saveSnapshot(className: String, dateStr: String, snapshot: DaySnapshot) {
            map["${className.lowercase()}_$dateStr"] = snapshot
        }

        override fun clearClassSnapshots(className: String) {
            val prefix = "${className.trim().lowercase()}_"
            map.keys.removeIf { it.startsWith(prefix) }
        }

        override fun pruneOlderThan(cutoffDate: LocalDate) {
            val cutoffStr = cutoffDate.toString()
            map.keys.removeIf { it.substringAfterLast("_") < cutoffStr }
        }
    }

    @Test
    fun firstRunAndClassSwitchAreSilent() {
        val store = InMemorySnapshotStore()
        val today = LocalDate.of(2026, 12, 7)
        val sched9a = ScheduleResponse(
            className = "9а",
            date = "2026-12-07",
            dayName = "Понедельник",
            lessons = listOf(
                LessonItem(1, "Алгебра", "304", "08:00–08:45", replaced = true, cancelled = false, note = "Замена: Петров")
            )
        )
        val sched9b = sched9a.copy(className = "9б")

        assertTrue(ScheduleChangeDetector.detectAndUpdate(store, "9а", sched9a, today).isEmpty())
        assertTrue(ScheduleChangeDetector.detectAndUpdate(store, "9б", sched9b, today).isEmpty())
    }

    @Test
    fun newSubstitutionAndCancellationNotifyOnceAndNotDuplicate() {
        val store = InMemorySnapshotStore()
        val today = LocalDate.of(2026, 12, 7)

        val base = ScheduleResponse(
            className = "9а",
            date = "2026-12-07",
            dayName = "Понедельник",
            lessons = listOf(
                LessonItem(1, "Алгебра", "304", "08:00–08:45", replaced = false, cancelled = false),
                LessonItem(2, "Физика", "212", "08:50–09:35", replaced = false, cancelled = false)
            )
        )
        assertTrue(ScheduleChangeDetector.detectAndUpdate(store, "9а", base, today).isEmpty())

        val updated = base.copy(
            lessons = listOf(
                LessonItem(1, "Геометрия", "305", "08:00–08:45", replaced = true, cancelled = false),
                LessonItem(2, "Физика", "212", "08:50–09:35", replaced = true, cancelled = true)
            )
        )
        val firstDiff = ScheduleChangeDetector.detectAndUpdate(store, "9а", updated, today)
        assertEquals(2, firstDiff.size)
        assertTrue(firstDiff[0].contains("Замена: Геометрия (305)"))
        assertTrue(firstDiff[1].contains("Отмена: Физика"))

        // Second run with identical data produces no notifications
        val secondDiff = ScheduleChangeDetector.detectAndUpdate(store, "9а", updated, today)
        assertTrue(secondDiff.isEmpty())
    }

    @Test
    fun roomOrNoteChangeTriggersNewNotification() {
        val store = InMemorySnapshotStore()
        val today = LocalDate.of(2026, 12, 7)

        val initial = ScheduleResponse(
            className = "9а",
            date = "2026-12-07",
            dayName = "Понедельник",
            lessons = listOf(
                LessonItem(3, "История", "205", "09:45–10:30", replaced = true, cancelled = false, note = "Замена: Иванов")
            )
        )
        assertTrue(ScheduleChangeDetector.detectAndUpdate(store, "9а", initial, today).isEmpty())

        val roomChanged = initial.copy(
            lessons = listOf(
                LessonItem(3, "История", "310", "09:45–10:30", replaced = true, cancelled = false, note = "Замена: Иванов")
            )
        )
        val diffRoom = ScheduleChangeDetector.detectAndUpdate(store, "9а", roomChanged, today)
        assertEquals(1, diffRoom.size)
        assertTrue(diffRoom[0].contains("(310)"))

        val noteChanged = roomChanged.copy(
            lessons = listOf(
                LessonItem(3, "История", "310", "09:45–10:30", replaced = true, cancelled = false, note = "Замена: Сидоров")
            )
        )
        val diffNote = ScheduleChangeDetector.detectAndUpdate(store, "9а", noteChanged, today)
        assertEquals(1, diffNote.size)
        assertTrue(diffNote[0].contains("Замена: Сидоров"))
    }

    @Test
    fun releaseReasonAndShortDayAreDetected() {
        val store = InMemorySnapshotStore()
        val today = LocalDate.of(2026, 12, 9)

        val normal = ScheduleResponse(
            className = "9а",
            date = "2026-12-09",
            dayName = "Среда",
            releaseReason = null,
            lessons = listOf(
                LessonItem(1, "Алгебра", "304", "08:00–08:45", replaced = false, cancelled = false)
            )
        )
        assertTrue(ScheduleChangeDetector.detectAndUpdate(store, "9а", normal, today).isEmpty())

        val shortAndReleased = normal.copy(
            releaseReason = "Олимпиада",
            lessons = listOf(
                LessonItem(1, "Алгебра", "304", "08:00–08:30", replaced = false, cancelled = false)
            )
        )
        val diff = ScheduleChangeDetector.detectAndUpdate(store, "9а", shortAndReleased, today)
        assertEquals(2, diff.size)
        assertTrue(diff.any { it.contains("Освобождение класса: Олимпиада") })
        assertTrue(diff.any { it.contains("Короткие звонки") })
    }

    @Test
    fun resolveNotifyClassFallsBackToSelectedClass() {
        assertEquals("9а", SchedulePrefs.resolveNotifyClass(null, "9а"))
        assertEquals("9а", SchedulePrefs.resolveNotifyClass("   ", " 9а "))
        assertEquals("9б", SchedulePrefs.resolveNotifyClass(" 9б ", "9а"))
    }

    @Test
    fun clearingSnapshotsMakesNextDetectionSilent() {
        val store = InMemorySnapshotStore()
        val today = LocalDate.of(2026, 12, 7)

        val old9b = ScheduleResponse(
            className = "9б",
            date = "2026-12-07",
            dayName = "Понедельник",
            lessons = listOf(
                LessonItem(1, "Алгебра", "304", "08:00–08:45", replaced = false, cancelled = false)
            )
        )
        assertTrue(ScheduleChangeDetector.detectAndUpdate(store, "9б", old9b, today).isEmpty())

        // User switches notifyClassName to 9б -> stale snapshots cleared
        store.clearClassSnapshots("9б")

        // Next run sees a substitution in 9б, but because baseline was cleared, it saves silently
        val new9b = old9b.copy(
            lessons = listOf(
                LessonItem(1, "Физика", "212", "08:00–08:45", replaced = true, cancelled = false)
            )
        )
        assertTrue(ScheduleChangeDetector.detectAndUpdate(store, "9б", new9b, today).isEmpty())
    }
}
