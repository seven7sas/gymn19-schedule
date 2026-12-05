package ru.gymn19.schedulewidget.ui

import android.os.Bundle
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.ArrayAdapter
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import androidx.recyclerview.widget.LinearLayoutManager
import com.google.android.material.button.MaterialButton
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
import ru.gymn19.schedulewidget.network.ScheduleApiClient
import ru.gymn19.schedulewidget.util.BackgroundSettingsHelper
import ru.gymn19.schedulewidget.util.ScheduleDateHelper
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
        setupThemeSwitcher()
        setupButtons()

        renderFromCache()
        loadClassesList()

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
            ScheduleWidgetProvider.notifyAllWidgets(this)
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

    private fun setupThemeSwitcher() {
        val checkedId = when (prefs.themeMode) {
            SchedulePrefs.THEME_LIGHT -> R.id.btnThemeLight
            SchedulePrefs.THEME_DARK -> R.id.btnThemeDark
            else -> R.id.btnThemeSystem
        }
        binding.toggleTheme.check(checkedId)
        binding.toggleTheme.addOnButtonCheckedListener { _, id, isChecked ->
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
    }

    private fun setupButtons() {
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

        binding.btnBatterySettings.setOnClickListener {
            if (!BackgroundSettingsHelper.openBestBackgroundSettings(this)) {
                Toast.makeText(this, "Не удалось открыть настройки", Toast.LENGTH_SHORT).show()
            }
        }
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
            showEmpty(
                getString(R.string.empty_no_class),
                "Выберите класс из списка или введите вручную"
            )
            return
        }

        val cached = prefs.getSchedule(selected, dateStr)
        if (cached == null) {
            showEmpty(
                if (offlineError != null) "Нет данных в кэше" else "Загрузка расписания…",
                offlineError ?: "Нажмите ↻ для обновления"
            )
            return
        }

        if (cached.lessons.isEmpty()) {
            showEmpty(getString(R.string.empty_no_lessons), "${cached.dayName}, ${cached.date}")
            return
        }

        binding.layoutEmpty.visibility = View.GONE
        binding.rvLessons.visibility = View.VISIBLE

        // Highlight active/upcoming lesson ONLY if viewing real today
        val timings = if (ScheduleDateHelper.isRealToday(targetDate, today)) {
            ScheduleTimeHelper.computeTimingStates(cached.lessons, cached.date)
        } else {
            emptyMap()
        }
        adapter.submitList(cached.lessons, timings)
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
