package ru.gymn19.schedulewidget

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import ru.gymn19.schedulewidget.data.LessonItem
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.data.ScheduleResponse
import ru.gymn19.schedulewidget.util.DaySnapshot
import ru.gymn19.schedulewidget.util.ScheduleChangeDetector
import ru.gymn19.schedulewidget.util.SnapshotStore
import ru.gymn19.schedulewidget.widget.BellNotificationHelper
import ru.gymn19.schedulewidget.widget.BellNotificationSignature
import ru.gymn19.schedulewidget.widget.ScheduleChangeNotifier
import java.time.LocalDate
import java.time.LocalTime

class ScheduleChangeDetectorTest {

    private class InMemorySnapshotStore : SnapshotStore {
        private val initialized = mutableSetOf<String>()
        private val map = mutableMapOf<String, DaySnapshot>()

        private fun norm(className: String) =
            className.trim().lowercase().replace(Regex("\\s+"), "_")

        override fun isClassInitialized(className: String): Boolean =
            initialized.contains(norm(className))

        override fun markClassInitialized(className: String) {
            initialized.add(norm(className))
        }

        override fun getSnapshot(className: String, dateStr: String): DaySnapshot? =
            map["${norm(className)}_$dateStr"]

        override fun saveSnapshot(className: String, dateStr: String, snapshot: DaySnapshot) {
            map["${norm(className)}_$dateStr"] = snapshot
        }

        override fun clearClassSnapshots(className: String) {
            val n = norm(className)
            initialized.remove(n)
            val prefix = "${n}_"
            map.keys.removeIf { it.startsWith(prefix) }
        }

        override fun pruneOlderThan(cutoffDate: LocalDate) {
            val cutoffStr = cutoffDate.toString()
            map.keys.removeIf { it.substringAfterLast("_") < cutoffStr }
        }
    }

    private val daytime = LocalTime.of(12, 0)

    @Test
    fun notifiableSchoolDatesCoversTodayAndNextSchoolDay() {
        // Tuesday -> [Tue, Wed]
        assertEquals(
            listOf(LocalDate.of(2026, 12, 8), LocalDate.of(2026, 12, 9)),
            ScheduleChangeDetector.notifiableSchoolDates(LocalDate.of(2026, 12, 8))
        )
        // Friday -> [Fri, Sat]
        assertEquals(
            listOf(LocalDate.of(2026, 12, 11), LocalDate.of(2026, 12, 12)),
            ScheduleChangeDetector.notifiableSchoolDates(LocalDate.of(2026, 12, 11))
        )
        // Saturday -> [Sat, Mon]
        assertEquals(
            listOf(LocalDate.of(2026, 12, 12), LocalDate.of(2026, 12, 14)),
            ScheduleChangeDetector.notifiableSchoolDates(LocalDate.of(2026, 12, 12))
        )
        // Sunday -> [Mon]
        assertEquals(
            listOf(LocalDate.of(2026, 12, 14)),
            ScheduleChangeDetector.notifiableSchoolDates(LocalDate.of(2026, 12, 13))
        )
    }

    @Test
    fun firstRunAndClassSwitchAreSilentEvenDuringQuietHours() {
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

        // First launch at 02:00 MSK silently saves baseline and marks initialized
        val res9a = ScheduleChangeDetector.processWindow(store, "9а", listOf(sched9a), today, LocalTime.of(2, 0))
        assertTrue(res9a.lines.isEmpty())
        assertTrue(store.isClassInitialized("9а"))

        // At 07:30 MSK with same schedule -> still no spam
        val morning9a = ScheduleChangeDetector.processWindow(store, "9а", listOf(sched9a), today, LocalTime.of(7, 30))
        assertTrue(morning9a.lines.isEmpty())

        // Different class also initializes silently
        val res9b = ScheduleChangeDetector.processWindow(store, "9б", listOf(sched9b), today, daytime)
        assertTrue(res9b.lines.isEmpty())
    }

    @Test
    fun prePostedSubstitutionNotifiesWhenDateEntersWindowOnEve() {
        val store = InMemorySnapshotStore()
        val tuesday = LocalDate.of(2026, 12, 8)

        // Initialized on Tuesday with [Tue, Wed]
        val tueSched = ScheduleResponse("9а", "2026-12-08", "Вторник", lessons = emptyList())
        val wedSched = ScheduleResponse("9а", "2026-12-09", "Среда", lessons = emptyList())
        assertTrue(
            ScheduleChangeDetector.processWindow(store, "9а", listOf(tueSched, wedSched), tuesday, daytime)
                .lines.isEmpty()
        )

        // Thursday arrives: Friday 2026-12-11 enters window for the first time with pre-posted substitution
        val thursday = LocalDate.of(2026, 12, 10)
        val thuSched = ScheduleResponse("9а", "2026-12-10", "Четверг", lessons = emptyList())
        val friSched = ScheduleResponse(
            className = "9а",
            date = "2026-12-11",
            dayName = "Пятница",
            lessons = listOf(
                LessonItem(2, "Окно", "", "08:50–09:35", replaced = true, cancelled = false, note = "Пробный ЕГЭ")
            )
        )

        val batch = ScheduleChangeDetector.processWindow(
            store, "9а", listOf(thuSched, friSched), thursday, LocalTime.of(8, 0)
        )
        assertEquals("2026-12-11", batch.firstChangedDate)
        assertEquals(1, batch.lines.size)
        assertTrue(batch.lines[0].contains("Пробный ЕГЭ"))

        // Subsequent check on Thursday does not duplicate
        val repeat = ScheduleChangeDetector.processWindow(
            store, "9а", listOf(thuSched, friSched), thursday, LocalTime.of(9, 0)
        )
        assertTrue(repeat.lines.isEmpty())
    }

    @Test
    fun quietHoursDeferNotificationWithoutOverwritingSnapshot() {
        val store = InMemorySnapshotStore()
        val wednesday = LocalDate.of(2026, 12, 9)
        val wedSched = ScheduleResponse("9а", "2026-12-09", "Среда", lessons = emptyList())
        ScheduleChangeDetector.processWindow(store, "9а", listOf(wedSched), wednesday, daytime)

        // At 00:05 MSK on Thursday, Friday enters window with substitution -> deferred (no push, snapshot not written)
        val thursday = LocalDate.of(2026, 12, 10)
        val friSched = ScheduleResponse(
            className = "9а",
            date = "2026-12-11",
            dayName = "Пятница",
            lessons = listOf(
                LessonItem(5, "Окно", "", "11:40–12:25", replaced = true, cancelled = false, note = "Пробный ЕГЭ")
            )
        )
        val nightBatch = ScheduleChangeDetector.processWindow(
            store, "9а", listOf(friSched), thursday, LocalTime.of(0, 5)
        )
        assertTrue(nightBatch.lines.isEmpty())
        assertEquals(null, store.getSnapshot("9а", "2026-12-11"))

        // At 07:05 MSK notification fires!
        val morningBatch = ScheduleChangeDetector.processWindow(
            store, "9а", listOf(friSched), thursday, LocalTime.of(7, 5)
        )
        assertEquals(1, morningBatch.lines.size)
        assertEquals("2026-12-11", morningBatch.firstChangedDate)
    }

    @Test
    fun newSubstitutionCancellationReleaseAndShortDayAreDetected() {
        val store = InMemorySnapshotStore()
        val today = LocalDate.of(2026, 12, 9)

        val base = ScheduleResponse(
            className = "9а",
            date = "2026-12-09",
            dayName = "Среда",
            lessons = listOf(
                LessonItem(1, "Алгебра", "304", "08:00–08:45", replaced = false, cancelled = false),
                LessonItem(2, "Физика", "212", "08:50–09:35", replaced = false, cancelled = false)
            )
        )
        assertTrue(ScheduleChangeDetector.processWindow(store, "9а", listOf(base), today, daytime).lines.isEmpty())

        val updated = base.copy(
            releaseReason = "Олимпиада",
            lessons = listOf(
                LessonItem(1, "Геометрия", "305", "08:00–08:30", replaced = true, cancelled = false),
                LessonItem(2, "Физика", "212", "08:35–09:05", replaced = true, cancelled = true)
            )
        )
        val diff = ScheduleChangeDetector.processWindow(store, "9а", listOf(updated), today, daytime)
        assertEquals(4, diff.lines.size)
        assertTrue(diff.lines.any { it.contains("Освобождение класса: Олимпиада") })
        assertTrue(diff.lines.any { it.contains("Короткие звонки") })
        assertTrue(diff.lines.any { it.contains("Замена: Геометрия (305)") })
        assertTrue(diff.lines.any { it.contains("Отмена: Физика") })
    }

    @Test
    fun resolveNotifyClassFallsBackToSelectedClass() {
        assertEquals("9а", SchedulePrefs.resolveNotifyClass(null, "9а"))
        assertEquals("9а", SchedulePrefs.resolveNotifyClass("   ", " 9а "))
        assertEquals("9б", SchedulePrefs.resolveNotifyClass(" 9б ", "9а"))
    }

    @Test
    fun clearingSnapshotsResetsInitializationSoNextRunIsSilent() {
        val store = InMemorySnapshotStore()
        val today = LocalDate.of(2026, 12, 7)

        val old9b = ScheduleResponse("9б", "2026-12-07", "Понедельник", lessons = emptyList())
        ScheduleChangeDetector.processWindow(store, "9б", listOf(old9b), today, daytime)
        assertTrue(store.isClassInitialized("9б"))

        store.clearClassSnapshots("9б")
        assertFalse(store.isClassInitialized("9б"))

        val new9b = old9b.copy(
            lessons = listOf(
                LessonItem(1, "Физика", "212", "08:00–08:45", replaced = true, cancelled = false)
            )
        )
        assertTrue(ScheduleChangeDetector.processWindow(store, "9б", listOf(new9b), today, daytime).lines.isEmpty())
    }

    @Test
    fun bellNotificationDedupSkipsOnlyWhenActiveAndUnchanged() {
        val sig1 = BellNotificationSignature("1 урок • Алгебра", "Далее: Физика", 1_000_000L)
        val sig2 = BellNotificationSignature("2 урок • Физика", "Последний урок", 2_000_000L)

        // Same signature + still active -> skip
        assertTrue(BellNotificationHelper.shouldSkipUpdate(sig1, sig1, isNotificationActive = true))
        // Same signature + NOT active (e.g. after reboot or dismissed) -> do not skip
        assertFalse(BellNotificationHelper.shouldSkipUpdate(sig1, sig1, isNotificationActive = false))
        // Changed signature + active -> do not skip
        assertFalse(BellNotificationHelper.shouldSkipUpdate(sig1, sig2, isNotificationActive = true))
        // No prior signature -> do not skip
        assertFalse(BellNotificationHelper.shouldSkipUpdate(null, sig1, isNotificationActive = true))
    }

    @Test
    fun changeNotificationIdsArePerDateAndAvoidBellTimerCollision() {
        val id1 = ScheduleChangeNotifier.notificationIdForDate("2026-12-10")
        val id2 = ScheduleChangeNotifier.notificationIdForDate("2026-12-11")
        assertNotEquals(id1, id2)
        assertTrue(id1 >= 2000)
        assertTrue(id2 >= 2000)
    }
}
