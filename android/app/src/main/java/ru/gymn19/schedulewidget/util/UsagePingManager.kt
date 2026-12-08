package ru.gymn19.schedulewidget.util

import android.content.Context
import android.content.SharedPreferences
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.nio.charset.StandardCharsets
import java.time.Instant
import java.time.ZoneOffset
import java.util.UUID

interface UsagePingStore {
    fun getOrCreateClientId(): String
    fun getLastPingDate(): String?
    fun setLastPingDate(date: String)
}

class SharedPreferencesUsagePingStore(context: Context) : UsagePingStore {
    private val prefs: SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    override fun getOrCreateClientId(): String {
        val existing = prefs.getString(KEY_CLIENT_ID, null)?.trim()
        if (!existing.isNullOrEmpty()) return existing
        val generated = UUID.randomUUID().toString().lowercase()
        prefs.edit().putString(KEY_CLIENT_ID, generated).apply()
        return generated
    }

    override fun getLastPingDate(): String? = prefs.getString(KEY_LAST_PING_DATE, null)

    override fun setLastPingDate(date: String) {
        prefs.edit().putString(KEY_LAST_PING_DATE, date).apply()
    }

    private companion object {
        const val PREFS_NAME = "gymn19_usage_ping"
        const val KEY_CLIENT_ID = "client_id"
        const val KEY_LAST_PING_DATE = "last_ping_date"
    }
}

object UsagePingManager {
    private const val PING_URL = "https://gymn19-schedule-parser.gymn19.workers.dev/api/ping"
    private const val TIMEOUT_MS = 15_000
    private val UTC_PLUS_3 = ZoneOffset.ofHours(3)

    fun todayUtcPlus3(nowMillis: Long = System.currentTimeMillis()): String {
        return Instant.ofEpochMilli(nowMillis)
            .atZone(UTC_PLUS_3)
            .toLocalDate()
            .toString()
    }

    suspend fun pingIfNeeded(context: Context) {
        withContext(Dispatchers.IO) {
            runCatching {
                pingIfNeeded(SharedPreferencesUsagePingStore(context))
            }
        }
    }

    fun pingIfNeeded(
        store: UsagePingStore,
        today: String = todayUtcPlus3(),
        sender: (String) -> Boolean = ::sendPingHttp
    ): Boolean {
        if (store.getLastPingDate() == today) {
            return false
        }

        val clientId = store.getOrCreateClientId()
        val ok = runCatching { sender(clientId) }.getOrDefault(false)
        if (ok) {
            store.setLastPingDate(today)
        }
        return ok
    }

    private fun sendPingHttp(clientId: String): Boolean {
        val conn = (URL(PING_URL).openConnection() as HttpURLConnection).apply {
            requestMethod = "POST"
            connectTimeout = TIMEOUT_MS
            readTimeout = TIMEOUT_MS
            doOutput = true
            setRequestProperty("Content-Type", "application/json; charset=utf-8")
        }
        return try {
            val payload = JSONObject()
                .put("id", clientId)
                .put("platform", "android")
                .toString()
                .toByteArray(StandardCharsets.UTF_8)
            conn.outputStream.use { it.write(payload) }
            conn.responseCode in 200..299
        } finally {
            conn.disconnect()
        }
    }
}
