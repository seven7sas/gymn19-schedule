package ru.gymn19.schedulewidget

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import ru.gymn19.schedulewidget.util.UsagePingManager
import ru.gymn19.schedulewidget.util.UsagePingStore

class UsagePingManagerTest {

    private class FakePingStore(
        private val id: String = "550e8400-e29b-41d4-a716-446655440000",
        private var lastDate: String? = null
    ) : UsagePingStore {
        override fun getOrCreateClientId(): String = id
        override fun getLastPingDate(): String? = lastDate
        override fun setLastPingDate(date: String) {
            lastDate = date
        }
    }

    @Test
    fun sendsOncePerDateAndSkipsSameDate() {
        val store = FakePingStore()
        var sendCount = 0
        val sender: (String) -> Boolean = {
            sendCount += 1
            true
        }

        // First ping for 2026-12-06 sends once
        assertTrue(UsagePingManager.pingIfNeeded(store, today = "2026-12-06", sender = sender))
        assertEquals(1, sendCount)
        assertEquals("2026-12-06", store.getLastPingDate())

        // Repeat on the same date does not send
        assertFalse(UsagePingManager.pingIfNeeded(store, today = "2026-12-06", sender = sender))
        assertEquals(1, sendCount)

        // Next date sends again exactly once
        assertTrue(UsagePingManager.pingIfNeeded(store, today = "2026-12-07", sender = sender))
        assertEquals(2, sendCount)
        assertEquals("2026-12-07", store.getLastPingDate())
    }

    @Test
    fun failedPingDoesNotUpdateLastPingDate() {
        val store = FakePingStore()
        var sendCount = 0

        assertFalse(
            UsagePingManager.pingIfNeeded(store, today = "2026-12-06") {
                sendCount += 1
                false
            }
        )
        assertEquals(1, sendCount)
        assertEquals(null, store.getLastPingDate())
    }
}
