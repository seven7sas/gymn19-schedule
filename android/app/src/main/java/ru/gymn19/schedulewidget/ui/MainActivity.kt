package ru.gymn19.schedulewidget.ui

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.ArrayAdapter
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.recyclerview.widget.LinearLayoutManager
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.button.MaterialButton
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import ru.gymn19.schedulewidget.Gymn19App
import ru.gymn19.schedulewidget.R
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.data.ScheduleTimeHelper
import ru.gymn19.schedulewidget.databinding.ActivityMainBinding
import ru.gymn19.schedulewidget.databinding.DialogSettingsBinding
import ru.gymn19.schedulewidget.network.ScheduleApiClient
import ru.gymn19.schedulewidget.util.BackgroundSettingsHelper
import ru.gymn19.schedulewidget.util.ScheduleDateHelper
import ru.gymn19.schedulewidget.util.SubgroupFilterManager
import ru.gymn19.schedulewidget.util.UpdateManager
import ru.gymn19.schedulewidget.widget.BellNotificationHelper
import ru.gymn19.schedulewidget.widget.ScheduleSyncManager
import ru.gymn19.schedulewidget.widget.ScheduleWidgetProvider
import java.time.LocalDate

class MainActivity : AppCompatActivity() {

    private lateinit var binding: ActivityMainBinding
    private lateinit var prefs: SchedulePrefs
    private val adapter = LessonsAdapter()
    private val uiScope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    private var selectedDayIndex: Int = 0
    private lateinit var dayButtons: List<MaterialButton>

    private val requestNotificationPermission = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        if (granted) {
            prefs.bellCountdownEnabled = true
            BellNotificationHelper.updateNotification(this)
        } else {
            prefs.bellCountdownEnabled = false
            Toast.makeText(this, "Разрешение на уведомления не выдано", Toast.LENGTH_SHORT).show()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        binding = ActivityMainBinding.inflate(layoutInflater)
        setContentView(binding.root)

        prefs = SchedulePrefs(this)
        selectedDayIndex = ScheduleDateHelper.defaultDayIndex()
        ScheduleSyncManager.ensurePeriodicSyncScheduled(this)

        setupRecyclerView()
        setupClassSelector()
        setupWeekTabs()
        setupButtons()

        renderFromCache()
        loadClassesList()
        UpdateManager.checkIfNeeded(this, uiScope, manual = false)

        if (prefs.selectedClass.isNotBlank()) {
            fetchSelectedDay(forceIgnoreCooldown = false)
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        uiScope.cancel()
    }

    private fun setupRecyclerView() {
        binding.rvLessons.layoutManager = LinearLayoutManager(this)
        binding.rvLessons.adapter = adapter
    }

    private fun setupClassSelector() {
        val current = prefs.selectedClass
        if (current.isNotBlank()) {
            binding.actvClass.setText(current, false)
        }

        val cachedClasses = prefs.getClassesList()
        if (cachedClasses.isNotEmpty()) {
            updateClassDropdown(cachedClasses)
        }

        binding.actvClass.setOnItemClickListener { parent, _, position, _ ->
            val picked = parent.getItemAtPosition(position)?.toString()?.trim().orEmpty()
            onClassChosen(picked)
        }

        binding.actvClass.setOnEditorActionListener { _, actionId, _ ->
            if (actionId == EditorInfo.IME_ACTION_DONE) {
                val typed = binding.actvClass.text?.toString()?.trim().orEmpty()
                onClassChosen(typed)
                true
            } else {
                false
            }
        }
    }

    private fun updateClassDropdown(classes: List<String>) {
        val dropdownAdapter = ArrayAdapter(
            this,
            android.R.layout.simple_dropdown_item_1line,
            classes
        )
        binding.actvClass.setAdapter(dropdownAdapter)
    }

    private fun onClassChosen(className: String) {
        hideKeyboard()
        binding.actvClass.clearFocus()
        if (className.isBlank()) return

        if (!className.equals(prefs.selectedClass, ignoreCase = true)) {
            prefs.selectedClass = className
            prefs.clearManualWidgetDay()
            ScheduleWidgetProvider.notifyAllWidgets(this)
            BellNotificationHelper.updateNotification(this)
        } else {
            prefs.selectedClass = className
        }

        renderFromCache()
        fetchSelectedDay(forceIgnoreCooldown = true)
    }

    private fun setupWeekTabs() {
        dayButtons = listOf(
            binding.btnDay0,
            binding.btnDay1,
            binding.btnDay2,
            binding.btnDay3,
            binding.btnDay4,
            binding.btnDay5
        )
        updateWeekTabLabels()

        binding.toggleWeekDays.check(dayButtons[selectedDayIndex].id)
        binding.toggleWeekDays.addOnButtonCheckedListener { _, checkedId, isChecked ->
            if (!isChecked) return@addOnButtonCheckedListener
            val idx = dayButtons.indexOfFirst { it.id == checkedId }
            if (idx >= 0) {
                selectedDayIndex = idx
                renderFromCache()
                val dateStr = ScheduleDateHelper.dateForIndex(idx).toString()
                val cls = prefs.selectedClass
                if (cls.isNotBlank() && !prefs.isScheduleFresh(cls, dateStr)) {
                    fetchSelectedDay(forceIgnoreCooldown = true)
                }
            }
        }

        binding.btnJumpToday.setOnClickListener {
            val todayIdx = ScheduleDateHelper.defaultDayIndex()
            selectedDayIndex = todayIdx
            binding.toggleWeekDays.check(dayButtons[todayIdx].id)
        }
    }

    private fun updateWeekTabLabels() {
        val todayIdx = ScheduleDateHelper.realTodayIndex()
        dayButtons.forEachIndexed { idx, btn ->
            val base = ScheduleDateHelper.SHORT_DAY_NAMES[idx]
            btn.text = if (todayIdx == idx) "•$base" else base
        }
    }

    private fun setupButtons() {
        binding.btnDirectory.setOnClickListener {
            startActivity(Intent(this, DirectoryActivity::class.java))
        }

        binding.btnRefresh.setOnClickListener {
            val selected = binding.actvClass.text?.toString()?.trim().orEmpty()
            if (selected.isBlank()) {
                Toast.makeText(this, R.string.empty_no_class, Toast.LENGTH_SHORT).show()
                return@setOnClickListener
            }
            if (!selected.equals(prefs.selectedClass, ignoreCase = true)) {
                onClassChosen(selected)
                return@setOnClickListener
            }
            if (!prefs.canManualFetch()) {
                renderFromCache()
                ScheduleWidgetProvider.notifyAllWidgets(this)
                Toast.makeText(this, "Данные обновлены недавно (кэш)", Toast.LENGTH_SHORT).show()
                return@setOnClickListener
            }
            fetchSelectedDay(forceIgnoreCooldown = true)
        }

        binding.btnSettings.setOnClickListener { showSettingsSheet() }
    }

    private fun showSettingsSheet() {
        val dialog = BottomSheetDialog(this)
        val sb = DialogSettingsBinding.inflate(layoutInflater)
        dialog.setContentView(sb.root)

        val checkedThemeId = when (prefs.themeMode) {
            SchedulePrefs.THEME_LIGHT -> R.id.btnThemeLight
            SchedulePrefs.THEME_DARK -> R.id.btnThemeDark
            else -> R.id.btnThemeSystem
        }
        sb.toggleTheme.check(checkedThemeId)
        sb.toggleTheme.addOnButtonCheckedListener { _, id, isChecked ->
            if (!isChecked) return@addOnButtonCheckedListener
            val newMode = when (id) {
                R.id.btnThemeLight -> SchedulePrefs.THEME_LIGHT
                R.id.btnThemeDark -> SchedulePrefs.THEME_DARK
                else -> SchedulePrefs.THEME_SYSTEM
            }
            if (newMode != prefs.themeMode) {
                prefs.themeMode = newMode
                Gymn19App.applySavedTheme(newMode)
                ScheduleWidgetProvider.notifyAllWidgets(this)
            }
        }

        sb.switchAutoTomorrow.isChecked = prefs.autoTomorrowEnabled
        sb.switchAutoTomorrow.setOnCheckedChangeListener { _, checked ->
            prefs.autoTomorrowEnabled = checked
            prefs.clearManualWidgetDay()
            ScheduleWidgetProvider.notifyAllWidgets(this)
        }

        sb.switchBellCountdown.isChecked = prefs.bellCountdownEnabled
        sb.switchBellCountdown.setOnCheckedChangeListener { _, checked ->
            if (checked && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED
            ) {
                sb.switchBellCountdown.isChecked = false
                requestNotificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
                return@setOnCheckedChangeListener
            }
            prefs.bellCountdownEnabled = checked
            BellNotificationHelper.updateNotification(this)
        }

        sb.btnSubgroups.setOnClickListener {
            dialog.dismiss()
            showSubgroupsDialog()
        }

        sb.btnBatterySettings.setOnClickListener {
            if (!BackgroundSettingsHelper.openBestBackgroundSettings(this)) {
                Toast.makeText(this, "Не удалось открыть настройки", Toast.LENGTH_SHORT).show()
            }
        }

        sb.btnCheckUpdates.setOnClickListener {
            dialog.dismiss()
            UpdateManager.checkIfNeeded(this, uiScope, manual = true)
        }

        dialog.show()
    }

    private fun showSubgroupsDialog() {
        val cls = prefs.selectedClass
        if (cls.isBlank()) {
            Toast.makeText(this, R.string.empty_no_class, Toast.LENGTH_SHORT).show()
            return
        }
        val schedules = prefs.getAllCachedSchedulesForClass(cls)
        val pairs = SubgroupFilterManager.extractSubgroupPairs(schedules)
        if (pairs.isEmpty()) {
            Toast.makeText(this, "Делений на подгруппы в кэше не найдено", Toast.LENGTH_SHORT).show()
            return
        }

        val currentChoices = prefs.getSubgroupChoices().toMutableMap()
        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(48, 24, 48, 12)
        }

        val groups = mutableListOf<Pair<String, RadioGroup>>()
        for (pairStr in pairs) {
            val parts = SubgroupFilterManager.splitTwoParts(pairStr) ?: continue
            val title = TextView(this).apply {
                text = pairStr
                textSize = 14f
                setPadding(0, 16, 0, 6)
            }
            val rg = RadioGroup(this).apply {
                orientation = RadioGroup.HORIZONTAL
            }
            val options = listOf("Обе" to 0, "1: ${parts.first}" to 1, "2: ${parts.second}" to 2)
            val selectedVal = currentChoices[pairStr] ?: 0
            for ((label, value) in options) {
                val rb = RadioButton(this).apply {
                    text = label
                    id = View.generateViewId()
                    tag = value
                    textSize = 12f
                }
                rg.addView(rb)
                if (value == selectedVal) rg.check(rb.id)
            }
            container.addView(title)
            container.addView(rg)
            groups.add(pairStr to rg)
        }

        val scroll = ScrollView(this).apply { addView(container) }
        MaterialAlertDialogBuilder(this)
            .setTitle("Мои подгруппы")
            .setView(scroll)
            .setPositiveButton("Сохранить") { _, _ ->
                val updated = mutableMapOf<String, Int>()
                for ((pairStr, rg) in groups) {
                    val checked = rg.findViewById<RadioButton>(rg.checkedRadioButtonId)
                    val valInt = (checked?.tag as? Int) ?: 0
                    if (valInt in 1..2) updated[pairStr] = valInt
                }
                prefs.saveSubgroupChoices(updated)
                renderFromCache()
                ScheduleWidgetProvider.notifyAllWidgets(this)
                BellNotificationHelper.updateNotification(this)
            }
            .setNeutralButton("Сбросить") { _, _ ->
                prefs.saveSubgroupChoices(emptyMap())
                renderFromCache()
                ScheduleWidgetProvider.notifyAllWidgets(this)
                BellNotificationHelper.updateNotification(this)
            }
            .setNegativeButton("Отмена", null)
            .show()
    }

    private fun loadClassesList() {
        uiScope.launch {
            ScheduleApiClient.fetchClasses().onSuccess { classes ->
                if (classes.isNotEmpty()) {
                    prefs.saveClassesList(classes)
                    updateClassDropdown(classes)
                }
            }
        }
    }

    private fun fetchSelectedDay(forceIgnoreCooldown: Boolean) {
        val selected = prefs.selectedClass
        if (selected.isBlank()) return
        val targetDate = ScheduleDateHelper.dateForIndex(selectedDayIndex)
        val dateStr = targetDate.toString()

        if (!forceIgnoreCooldown && !prefs.canManualFetch() && prefs.getSchedule(selected, dateStr) != null) {
            renderFromCache()
            return
        }

        binding.progressBar.visibility = View.VISIBLE
        uiScope.launch {
            val result = ScheduleSyncManager.syncClassDate(this@MainActivity, selected, dateStr)
            binding.progressBar.visibility = View.GONE
            result.onSuccess {
                renderFromCache()
            }.onFailure { err ->
                renderFromCache(offlineError = err.message)
            }
        }
    }

    private fun renderFromCache(offlineError: String? = null) {
        val today = LocalDate.now()
        val targetDate = ScheduleDateHelper.dateForIndex(selectedDayIndex, today)
        val dateStr = targetDate.toString()

        binding.tvDateLabel.text = ScheduleDateHelper.formatHeaderDate(targetDate, today)
        val realTodayIdx = ScheduleDateHelper.realTodayIndex(today)
        binding.btnJumpToday.visibility =
            if (realTodayIdx != null && realTodayIdx != selectedDayIndex) View.VISIBLE else View.GONE

        val selected = prefs.selectedClass
        val syncTime = prefs.formatLastUpdateTime()
        binding.tvSyncStatus.text = if (offlineError != null) {
            "Офлайн · обновлено: $syncTime"
        } else {
            "Обновлено: $syncTime"
        }

        if (selected.isBlank()) {
            binding.cardReleaseBanner.visibility = View.GONE
            showEmpty(
                getString(R.string.empty_no_class),
                "Выберите класс из списка или введите вручную"
            )
            return
        }

        val cached = prefs.getSchedule(selected, dateStr)
        if (cached == null) {
            binding.cardReleaseBanner.visibility = View.GONE
            showEmpty(
                if (offlineError != null) "Нет данных в кэше" else "Загрузка расписания…",
                offlineError ?: "Нажмите ↻ для обновления"
            )
            return
        }

        if (!cached.releaseReason.isNullOrBlank()) {
            binding.cardReleaseBanner.visibility = View.VISIBLE
            binding.tvReleaseBanner.text = cached.releaseReason
        } else {
            binding.cardReleaseBanner.visibility = View.GONE
        }

        if (cached.lessons.isEmpty()) {
            showEmpty(getString(R.string.empty_no_lessons), "${cached.dayName}, ${cached.date}")
            return
        }

        binding.layoutEmpty.visibility = View.GONE
        binding.rvLessons.visibility = View.VISIBLE

        val filtered = SubgroupFilterManager.applyFilter(cached.lessons, prefs)
        val timings = if (ScheduleDateHelper.isRealToday(targetDate, today)) {
            ScheduleTimeHelper.computeTimingStates(filtered, cached.date, today)
        } else {
            emptyMap()
        }
        adapter.submitList(filtered, timings)
    }

    private fun showEmpty(title: String, subtitle: String) {
        adapter.submitList(emptyList(), emptyMap())
        binding.rvLessons.visibility = View.GONE
        binding.layoutEmpty.visibility = View.VISIBLE
        binding.tvEmptyTitle.text = title
        binding.tvEmptySubtitle.text = subtitle
    }

    private fun hideKeyboard() {
        val imm = getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager
        imm?.hideSoftInputFromWindow(binding.actvClass.windowToken, 0)
    }
}
