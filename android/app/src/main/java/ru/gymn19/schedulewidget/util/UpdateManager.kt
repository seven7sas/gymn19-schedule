package ru.gymn19.schedulewidget.util

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.widget.Toast
import androidx.core.content.FileProvider
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import ru.gymn19.schedulewidget.BuildConfig
import ru.gymn19.schedulewidget.data.SchedulePrefs
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

data class ReleaseInfo(
    val version: String,
    val changelog: String,
    val apkUrl: String,
    val fileName: String
)

object UpdateManager {
    private const val CHECK_INTERVAL_MS = 24 * 60 * 60 * 1000L

    fun compareSemVer(latest: String, current: String): Int {
        val a = parseSemVer(latest)
        val b = parseSemVer(current)
        for (i in 0..2) {
            if (a[i] != b[i]) return a[i].compareTo(b[i])
        }
        return 0
    }

    private fun parseSemVer(raw: String): IntArray {
        val clean = raw.trim().removePrefix("v").removePrefix("V").substringBefore("-")
        val parts = clean.split(".")
        return intArrayOf(
            parts.getOrNull(0)?.toIntOrNull() ?: 0,
            parts.getOrNull(1)?.toIntOrNull() ?: 0,
            parts.getOrNull(2)?.toIntOrNull() ?: 0
        )
    }

    fun checkIfNeeded(activity: Activity, scope: CoroutineScope, manual: Boolean = false) {
        val repo = BuildConfig.GITHUB_REPO
        if (repo.isBlank() || repo == "OWNER/REPO") {
            if (manual) {
                Toast.makeText(activity, "Репозиторий обновлений не настроен", Toast.LENGTH_SHORT).show()
            }
            return
        }

        val prefs = SchedulePrefs(activity)
        val now = System.currentTimeMillis()
        if (!manual && (now - prefs.lastUpdateCheckMillis) < CHECK_INTERVAL_MS) return

        scope.launch {
            val release = fetchLatestRelease(repo).getOrNull()
            prefs.lastUpdateCheckMillis = System.currentTimeMillis()

            if (release == null) {
                if (manual) {
                    Toast.makeText(activity, "Не удалось проверить обновления", Toast.LENGTH_SHORT).show()
                }
                return@launch
            }

            if (compareSemVer(release.version, BuildConfig.VERSION_NAME) > 0) {
                if (!activity.isFinishing && !activity.isDestroyed) {
                    showUpdateDialog(activity, scope, release)
                }
            } else if (manual) {
                Toast.makeText(
                    activity,
                    "Установлена актуальная версия (${BuildConfig.VERSION_NAME})",
                    Toast.LENGTH_SHORT
                ).show()
            }
        }
    }

    private suspend fun fetchLatestRelease(repo: String): Result<ReleaseInfo?> =
        withContext(Dispatchers.IO) {
            runCatching {
                val conn = (URL("https://api.github.com/repos/$repo/releases/latest")
                    .openConnection() as HttpURLConnection).apply {
                    requestMethod = "GET"
                    connectTimeout = 10_000
                    readTimeout = 10_000
                    setRequestProperty("Accept", "application/vnd.github+json")
                    setRequestProperty("User-Agent", "Gymn19Schedule/${BuildConfig.VERSION_NAME}")
                }
                try {
                    if (conn.responseCode !in 200..299) return@runCatching null
                    val body = conn.inputStream.bufferedReader(Charsets.UTF_8).use { it.readText() }
                    val json = JSONObject(body)
                    val tag = json.optString("tag_name", "").trim()
                    val changelog = json.optString("body", "").trim()
                    val assets = json.optJSONArray("assets") ?: return@runCatching null
                    for (i in 0 until assets.length()) {
                        val asset = assets.optJSONObject(i) ?: continue
                        val name = asset.optString("name", "")
                        val url = asset.optString("browser_download_url", "")
                        if (name.endsWith(".apk", ignoreCase = true) && url.isNotBlank()) {
                            return@runCatching ReleaseInfo(tag, changelog, url, name)
                        }
                    }
                    null
                } finally {
                    conn.disconnect()
                }
            }
        }

    private fun showUpdateDialog(
        activity: Activity,
        scope: CoroutineScope,
        release: ReleaseInfo
    ) {
        val message = buildString {
            append("Доступна новая версия: ${release.version}\n")
            if (release.changelog.isNotBlank()) {
                append("\n").append(release.changelog)
            }
        }
        MaterialAlertDialogBuilder(activity)
            .setTitle("Обновление приложения")
            .setMessage(message)
            .setPositiveButton("Обновить") { _, _ ->
                downloadAndInstall(activity, scope, release)
            }
            .setNegativeButton("Позже", null)
            .show()
    }

    private fun downloadAndInstall(
        activity: Activity,
        scope: CoroutineScope,
        release: ReleaseInfo
    ) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
            !activity.packageManager.canRequestPackageInstalls()
        ) {
            Toast.makeText(
                activity,
                "Разрешите установку из неизвестных источников",
                Toast.LENGTH_LONG
            ).show()
            runCatching {
                val intent = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES).apply {
                    data = Uri.fromParts("package", activity.packageName, null)
                }
                activity.startActivity(intent)
            }
            return
        }

        val progressDialog = MaterialAlertDialogBuilder(activity)
            .setTitle("Загрузка обновления…")
            .setMessage("0%")
            .setCancelable(false)
            .show()

        scope.launch {
            val fileResult = withContext(Dispatchers.IO) {
                runCatching {
                    val dir = File(activity.cacheDir, "updates").apply { mkdirs() }
                    val outFile = File(dir, release.fileName)
                    val conn = (URL(release.apkUrl).openConnection() as HttpURLConnection).apply {
                        connectTimeout = 15_000
                        readTimeout = 30_000
                        instanceFollowRedirects = true
                    }
                    try {
                        val total = conn.contentLength.toLong().coerceAtLeast(1L)
                        var downloaded = 0L
                        var lastPct = -1
                        conn.inputStream.use { input ->
                            outFile.outputStream().use { output ->
                                val buf = ByteArray(8192)
                                while (true) {
                                    val read = input.read(buf)
                                    if (read <= 0) break
                                    output.write(buf, 0, read)
                                    downloaded += read
                                    val pct = ((downloaded * 100) / total).toInt().coerceIn(0, 100)
                                    if (pct != lastPct && pct % 5 == 0) {
                                        lastPct = pct
                                        withContext(Dispatchers.Main) {
                                            progressDialog.setMessage("$pct%")
                                        }
                                    }
                                }
                            }
                        }
                        outFile
                    } finally {
                        conn.disconnect()
                    }
                }
            }

            if (!activity.isFinishing && !activity.isDestroyed) {
                progressDialog.dismiss()
            }

            fileResult.onSuccess { file ->
                installApk(activity, file)
            }.onFailure {
                Toast.makeText(activity, "Ошибка загрузки обновления", Toast.LENGTH_SHORT).show()
            }
        }
    }

    private fun installApk(context: Context, apkFile: File) {
        runCatching {
            val uri = FileProvider.getUriForFile(
                context,
                "${context.packageName}.fileprovider",
                apkFile
            )
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, "application/vnd.android.package-archive")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            context.startActivity(intent)
        }.onFailure {
            Toast.makeText(context, "Не удалось запустить установку", Toast.LENGTH_SHORT).show()
        }
    }
}
