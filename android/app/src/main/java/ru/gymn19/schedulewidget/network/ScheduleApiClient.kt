package ru.gymn19.schedulewidget.network

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import ru.gymn19.schedulewidget.data.ScheduleResponse
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

object ScheduleApiClient {
    private const val BASE_URL = "https://gymn19-schedule-parser.gymn19.workers.dev"
    private const val TIMEOUT_MS = 10_000

    suspend fun fetchClasses(): Result<List<String>> = withContext(Dispatchers.IO) {
        runCatching {
            val body = getString("$BASE_URL/api/classes")
            val arr = JSONArray(body)
            buildList(arr.length()) {
                for (i in 0 until arr.length()) {
                    val name = arr.optString(i).trim()
                    if (name.isNotEmpty()) add(name)
                }
            }
        }
    }

    suspend fun fetchSchedule(className: String, date: String? = null): Result<ScheduleResponse> =
        withContext(Dispatchers.IO) {
            runCatching {
                val encodedClass = URLEncoder.encode(className.trim(), "UTF-8")
                val url = buildString {
                    append("$BASE_URL/api/schedule?class=$encodedClass")
                    if (!date.isNullOrBlank()) {
                        append("&date=").append(URLEncoder.encode(date.trim(), "UTF-8"))
                    }
                }
                val body = getString(url)
                ScheduleResponse.fromJsonString(body)
                    ?: throw IOException("Некорректный формат ответа сервера")
            }
        }

    private fun getString(urlStr: String): String {
        val conn = (URL(urlStr).openConnection() as HttpURLConnection).apply {
            requestMethod = "GET"
            connectTimeout = TIMEOUT_MS
            readTimeout = TIMEOUT_MS
            setRequestProperty("Accept", "application/json")
        }
        try {
            val code = conn.responseCode
            val stream = if (code in 200..299) conn.inputStream else conn.errorStream
            val text = stream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() } ?: ""
            if (code !in 200..299) {
                throw IOException("HTTP $code: $text")
            }
            return text
        } finally {
            conn.disconnect()
        }
    }
}
