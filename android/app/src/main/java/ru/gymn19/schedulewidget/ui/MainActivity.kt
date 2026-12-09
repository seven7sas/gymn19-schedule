package ru.gymn19.schedulewidget.ui

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.ArrayAdapter
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.widget.addTextChangedListener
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
import ru.gymn19.schedulewidget.util.FcmTopicManager
import ru.gymn19.schedulewidget.util.ScheduleChangeDetector
import ru.gymn19.schedulewidget.util.ScheduleDateHelper
import ru.gymn19.schedulewidget.util.SharedPreferencesSnapshotStore
import ru.gymn19.schedulewidget.util.UpdateManager
import ru.gymn19.schedulewidget.util.UsagePingManager
import ru.gymn19.schedulewidget.widget.BellNotificationHelper
import ru.gymn19.schedulewidget.widget.ScheduleChangeNotifier
import ru.gymn19.schedulewidget.widget.ScheduleSyncManager
import ru.gymn19.schedulewidget.widget.ScheduleWidgetProvider
import java.time.LocalDate

class MainActivity : AppCompatActivity() {

    private lateinit var binding: ActivityMainBinding
    private lateinit var prefs: SchedulePrefs
    private val adapter = LessonsAdapter()
    private val uiScope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    private enum class PendingPermissionTarget { BELL, CHANGES }

    private var selectedDayIndex: Int = 0
    private lateinit var dayButtons: List<MaterialButton>
    private var isFetching = false
    private var activeToast: Toast? = null
    private var pendingPermissionTarget: PendingPermissionTarget? = null
    private var pendingSwitchToRevert: com.google.android.material.materialswitch.MaterialSwitch? = null
    private var pendingNotifyClassLayout: View? = null

    private val requestNotificationPermission = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        val target = pendingPermissionTarget
        val sw = pendingSwitchToRevert
        pendingPermissionTarget = null
        pendingSwitchToRevert = null

        if (granted) {
            when (target) {
                PendingPermissionTarget.BELL -> {
                    prefs.bellCountdownEnabled = true
                    sw?.isChecked = true
                    BellNotificationHelper.updateNotification(this)
                }
                PendingPermissionTarget.CHANGES -> {
                    prefs.changeNotificationsEnabled = true
                    sw?.isChecked = true
                    pendingNotifyClassLayout?.visibility = View.VISIBLE
                    FcmTopicManager.syncTopics(this)
                }
                null -> {}
            }
        } else {
            when (target) {
                PendingPermissionTarget.BELL -> prefs.bellCountdownEnabled = false
                PendingPermissionTarget.CHANGES -> prefs.changeNotificationsEnabled = false
                null -> {}
            }
            sw?.isChecked = false
            showSingleToast("Разрешение на уведомления не выдано")
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        binding = ActivityMainBinding.inflate(layoutInflater)
        setContentView(binding.root)

        prefs = SchedulePrefs(this)
        applyClassFromIntent(intent)
        selectedDayIndex = resolveInitialDayIndex(intent)
        ScheduleSyncManager.ensurePeriodicSyncScheduled(this)
        FcmTopicManager.syncTopics(this)

        setupRecyclerView()
        setupClassSelector()
        setupWeekTabs()
        setupButtons()

        renderFromCache()
        loadClassesList()
        UpdateManager.checkIfNeeded(this, uiScope, manual = false)
        uiScope.launch { UsagePingManager.pingIfNeeded(this@MainActivity) }

        if (prefs.selectedClass.isNotBlank()) {
            fetchSelectedDay(forceIgnoreCooldown = false)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        val classChanged = applyClassFromIntent(intent)
        val idx = resolveDayIndexFromIntent(intent)
        if (idx != null) {
            selectDay(idx)
        } else if (classChanged) {
            renderFromCache()
            fetchSelectedDay(forceIgnoreCooldown = true)
        }
    }

    private fun applyClassFromIntent(intent: Intent?): Boolean {
        val targetClass = intent?.getStringExtra(ScheduleChangeNotifier.EXTRA_TARGET_CLASS)
            ?.trim()
            ?.takeIf { it.isNotEmpty() }
            ?: return false
        if (!targetClass.equals(prefs.selectedClass, ignoreCase = true)) {
            prefs.selectedClass = targetClass
            prefs.clearManualWidgetDay()
            if (::binding.isInitialized) {
                binding.actvClass.setText(targetClass, false)
            }
            ScheduleWidgetProvider.notifyAllWidgets(this)
            BellNotificationHelper.updateNotification(this)
            return true
        }
        return false
    }

    private fun resolveInitialDayIndex(intent: Intent?): Int {
        return resolveDayIndexFromIntent(intent) ?: ScheduleDateHelper.defaultDayIndex()
    }

    private fun resolveDayIndexFromIntent(intent: Intent?): Int? {
        val dateStr = intent?.getStringExtra(ScheduleChangeNotifier.EXTRA_TARGET_DATE) ?: return null
        val targetDate = runCatching { LocalDate.parse(dateStr) }.getOrNull() ?: return null
        val week = ScheduleDateHelper.schoolWeekDates()
        val idx = week.indexOf(targetDate)
        return if (idx in 0..5) idx else null
    }

    override fun onResume() {
        super.onResume()
        ScheduleWidgetProvider.notifyAllWidgets(this)
        BellNotificationHelper.updateNotification(this)
        ensureAutoTomorrowCached()
    }

    private fun ensureAutoTomorrowCached() {
        val cls = prefs.selectedClass
        if (cls.isBlank() || !prefs.autoTomorrowEnabled) return
        val today = ScheduleDateHelper.todayMsk()
        val todaySchedule = prefs.getSchedule(cls, today.toString())
        val target = ScheduleDateHelper.resolveWidgetTarget(
            manualDayIndexToday = prefs.getManualWidgetDayIndexToday(today),
            autoTomorrowEnabled = true,
            todaySchedule = todaySchedule,
            nowDate = today
        )
        val targetDateStr = target.date.toString()
        if (target.isAutoTomorrow && prefs.getSchedule(cls, targetDateStr) == null) {
            uiScope.launch {
                ScheduleSyncManager.syncClassDate(this@MainActivity, cls, targetDateStr)
            }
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
            if (prefs.notifyClassName == null) {
                SharedPreferencesSnapshotStore(this).clearClassSnapshots(className)
            }
            prefs.clearManualWidgetDay()
            ScheduleWidgetProvider.notifyAllWidgets(this)
            BellNotificationHelper.updateNotification(this)
        } else {
            prefs.selectedClass = className
        }

        renderFromCache()
        FcmTopicManager.syncTopics(this)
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
        updateWeekTabStyles()

        dayButtons.forEachIndexed { idx, btn ->
            btn.setOnClickListener { selectDay(idx) }
        }
    }

    private fun selectDay(idx: Int) {
        selectedDayIndex = idx.coerceIn(0, 5)
        updateWeekTabStyles()
        renderFromCache()
        val dateStr = ScheduleDateHelper.dateForIndex(selectedDayIndex).toString()
        val cls = prefs.selectedClass
        if (cls.isNotBlank() && !prefs.isScheduleFresh(cls, dateStr)) {
            fetchSelectedDay(forceIgnoreCooldown = true)
        }
    }

    private fun updateWeekTabStyles() {
        val todayIdx = ScheduleDateHelper.realTodayIndex()
        val activeBg = ContextCompat.getColor(this, R.color.bg_card_active)
        val accentColor = ContextCompat.getColor(this, R.color.accent_primary)
        val primaryColor = ContextCompat.getColor(this, R.color.text_primary)
        val secondaryColor = ContextCompat.getColor(this, R.color.text_secondary)

        dayButtons.forEachIndexed { idx, btn ->
            val base = ScheduleDateHelper.SHORT_DAY_NAMES[idx]
            val isToday = todayIdx == idx
            val isSelected = idx == selectedDayIndex

            btn.text = if (isToday) "•$base" else base
            when {
                isSelected -> {
                    btn.backgroundTintList = ColorStateList.valueOf(activeBg)
                    btn.setTextColor(accentColor)
                }
                isToday -> {
                    btn.backgroundTintList = ColorStateList.valueOf(Color.TRANSPARENT)
                    btn.setTextColor(primaryColor)
                }
                else -> {
                    btn.backgroundTintList = ColorStateList.valueOf(Color.TRANSPARENT)
                    btn.setTextColor(secondaryColor)
                }
            }
        }
    }

    private fun setupButtons() {
        binding.btnDirectory.setOnClickListener {
            startActivity(Intent(this, DirectoryActivity::class.java))
        }

        binding.btnRefresh.setOnClickListener {
            if (isFetching) return@setOnClickListener
            val selected = binding.actvClass.text?.toString()?.trim().orEmpty()
            if (selected.isBlank()) {
                showSingleToast(getString(R.string.empty_no_class))
                return@setOnClickListener
            }
            if (!selected.equals(prefs.selectedClass, ignoreCase = true)) {
                onClassChosen(selected)
                return@setOnClickListener
            }
            val waitSec = prefs.remainingCooldownSeconds()
            if (waitSec > 0L) {
                renderFromCache()
                ScheduleWidgetProvider.notifyAllWidgets(this)
                showSingleToast("Подождите $waitSec сек перед следующим обновлением")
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
            if (checked) {
                ensureAutoTomorrowCached()
            }
        }

        sb.switchBellCountdown.isChecked = prefs.bellCountdownEnabled
        sb.switchBellCountdown.setOnCheckedChangeListener { _, checked ->
            if (checked && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED
            ) {
                sb.switchBellCountdown.isChecked = false
                pendingPermissionTarget = PendingPermissionTarget.BELL
                pendingSwitchToRevert = sb.switchBellCountdown
                requestNotificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
                return@setOnCheckedChangeListener
            }
            prefs.bellCountdownEnabled = checked
            BellNotificationHelper.updateNotification(this)
        }

        fun refreshNotifyClassLabel() {
            val custom = prefs.notifyClassName
            val mainCls = prefs.selectedClass.ifBlank { "не выбран" }
            sb.tvNotifyClassValue.text = if (custom != null) {
                custom
            } else {
                "Как в приложении ($mainCls)"
            }
            sb.layoutNotifyClass.visibility =
                if (prefs.changeNotificationsEnabled) View.VISIBLE else View.GONE
        }

        sb.switchChangeNotifications.isChecked = prefs.changeNotificationsEnabled
        refreshNotifyClassLabel()
        sb.switchChangeNotifications.setOnCheckedChangeListener { _, checked ->
            if (checked && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED
            ) {
                sb.switchChangeNotifications.isChecked = false
                pendingPermissionTarget = PendingPermissionTarget.CHANGES
                pendingSwitchToRevert = sb.switchChangeNotifications
                pendingNotifyClassLayout = sb.layoutNotifyClass
                requestNotificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
                return@setOnCheckedChangeListener
            }
            prefs.changeNotificationsEnabled = checked
            FcmTopicManager.syncTopics(this)
            refreshNotifyClassLabel()
        }

        sb.layoutNotifyClass.setOnClickListener {
            showNotifyClassPickerDialog { refreshNotifyClassLabel() }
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

    private fun showNotifyClassPickerDialog(onUpdated: () -> Unit) {
        val defaultOption = "Как в приложении"
        val classes = prefs.getClassesList().ifEmpty {
            listOfNotNull(prefs.selectedClass.takeIf { it.isNotBlank() })
        }
        val allItems = listOf(defaultOption) + classes
        val currentNotify = prefs.notifyClassName

        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(40, 20, 40, 8)
        }
        val searchBox = EditText(this).apply {
            hint = "Поиск класса"
            isSingleLine = true
        }
        val listView = ListView(this).apply {
            choiceMode = ListView.CHOICE_MODE_SINGLE
        }

        var visibleItems = allItems
        val listAdapter = ArrayAdapter(this, android.R.layout.simple_list_item_single_choice, mutableListOf<String>())
        fun updateFilter(query: String) {
            val q = query.trim().lowercase()
            visibleItems = if (q.isEmpty()) {
                allItems
            } else {
                listOf(defaultOption) + classes.filter { it.lowercase().contains(q) }
            }
            listAdapter.clear()
            listAdapter.addAll(visibleItems)
            listAdapter.notifyDataSetChanged()

            val checkedPos = if (currentNotify == null) {
                0
            } else {
                visibleItems.indexOfFirst { it.equals(currentNotify, ignoreCase = true) }
            }
            if (checkedPos >= 0) listView.setItemChecked(checkedPos, true)
        }

        listView.adapter = listAdapter
        updateFilter("")
        searchBox.addTextChangedListener { editable ->
            updateFilter(editable?.toString().orEmpty())
        }

        container.addView(searchBox)
        container.addView(listView, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            (resources.displayMetrics.density * 320).toInt()
        ))

        val picker = MaterialAlertDialogBuilder(this)
            .setTitle("Класс для уведомлений")
            .setView(container)
            .setNegativeButton("Отмена", null)
            .create()

        listView.setOnItemClickListener { _, _, position, _ ->
            val picked = visibleItems.getOrNull(position) ?: return@setOnItemClickListener
            val newNotify: String? = if (picked == defaultOption) null else picked
            if (newNotify != prefs.notifyClassName) {
                prefs.notifyClassName = newNotify
                val effectiveClass = prefs.resolveNotifyClass()
                if (effectiveClass.isNotBlank()) {
                    SharedPreferencesSnapshotStore(this).clearClassSnapshots(effectiveClass)
                }
                FcmTopicManager.syncTopics(this)
            }
            onUpdated()
            picker.dismiss()
        }

        picker.show()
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
        if (isFetching) return
        val selected = prefs.selectedClass
        if (selected.isBlank()) return
        val targetDate = ScheduleDateHelper.dateForIndex(selectedDayIndex)
        val dateStr = targetDate.toString()

        if (!forceIgnoreCooldown && !prefs.canManualFetch() && prefs.getSchedule(selected, dateStr) != null) {
            renderFromCache()
            return
        }

        isFetching = true
        prefs.recordManualAttempt()
        binding.btnRefresh.isEnabled = false
        binding.btnRefresh.alpha = 0.45f
        binding.progressBar.visibility = View.VISIBLE
        uiScope.launch {
            try {
                val result = ScheduleSyncManager.syncClassDate(this@MainActivity, selected, dateStr)
                result.onSuccess {
                    renderFromCache()
                }.onFailure { err ->
                    renderFromCache(offlineError = err.message)
                }
            } finally {
                isFetching = false
                binding.btnRefresh.isEnabled = true
                binding.btnRefresh.alpha = 1.0f
                binding.progressBar.visibility = View.GONE
            }
        }
    }

    private fun showSingleToast(message: String) {
        activeToast?.cancel()
        activeToast = Toast.makeText(this, message, Toast.LENGTH_SHORT).also { it.show() }
    }

    private fun renderFromCache(offlineError: String? = null) {
        val today = ScheduleDateHelper.todayMsk()
        val targetDate = ScheduleDateHelper.dateForIndex(selectedDayIndex, today)
        val dateStr = targetDate.toString()

        binding.tvDateLabel.text = ScheduleDateHelper.formatHeaderDate(targetDate, today)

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

        val timings = if (ScheduleDateHelper.isRealToday(targetDate, today)) {
            ScheduleTimeHelper.computeTimingStates(cached.lessons, cached.date, today)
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
