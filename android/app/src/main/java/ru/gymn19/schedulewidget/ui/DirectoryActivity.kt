package ru.gymn19.schedulewidget.ui

import android.os.Bundle
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.widget.ArrayAdapter
import android.widget.Filter
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.google.android.material.chip.Chip
import com.google.android.material.tabs.TabLayoutMediator
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import ru.gymn19.schedulewidget.R
import ru.gymn19.schedulewidget.data.FreeRoomsResponse
import ru.gymn19.schedulewidget.data.LessonItem
import ru.gymn19.schedulewidget.data.LessonTimingState
import ru.gymn19.schedulewidget.data.SchedulePrefs
import ru.gymn19.schedulewidget.data.ScheduleTimeHelper
import ru.gymn19.schedulewidget.data.TeacherScheduleResponse
import ru.gymn19.schedulewidget.databinding.ActivityDirectoryBinding
import ru.gymn19.schedulewidget.databinding.PageDirectoryRoomsBinding
import ru.gymn19.schedulewidget.databinding.PageDirectoryTeachersBinding
import ru.gymn19.schedulewidget.network.ScheduleApiClient
import ru.gymn19.schedulewidget.util.ScheduleDateHelper
import java.time.LocalDate
import java.time.LocalTime

class DirectoryActivity : AppCompatActivity() {

    private lateinit var binding: ActivityDirectoryBinding
    private lateinit var prefs: SchedulePrefs
    private val uiScope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    private var teachersBinding: PageDirectoryTeachersBinding? = null
    private var roomsBinding: PageDirectoryRoomsBinding? = null

    private val teacherLessonsAdapter = LessonsAdapter()
    private var selectedTeacherDayIdx = ScheduleDateHelper.defaultDayIndex()
    private var selectedTeacherName = ""

    private var selectedRoomDayIdx = ScheduleDateHelper.defaultDayIndex()
    private var selectedLessonNum = 1
    private var currentFreeRooms: FreeRoomsResponse? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        binding = ActivityDirectoryBinding.inflate(layoutInflater)
        setContentView(binding.root)

        prefs = SchedulePrefs(this)
        binding.toolbarDirectory.setNavigationIcon(androidx.appcompat.R.drawable.abc_ic_ab_back_material)
        binding.toolbarDirectory.setNavigationOnClickListener { finish() }

        binding.viewPager.adapter = DirectoryPagerAdapter()
        TabLayoutMediator(binding.tabLayout, binding.viewPager) { tab, pos ->
            tab.text = if (pos == 0) "Учителя" else "Свободные кабинеты"
        }.attach()
    }

    override fun onDestroy() {
        super.onDestroy()
        uiScope.cancel()
    }

    private inner class DirectoryPagerAdapter : RecyclerView.Adapter<RecyclerView.ViewHolder>() {
        override fun getItemCount(): Int = 2
        override fun getItemViewType(position: Int): Int = position

        override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
            val inflater = LayoutInflater.from(parent.context)
            return if (viewType == 0) {
                val b = PageDirectoryTeachersBinding.inflate(inflater, parent, false)
                teachersBinding = b
                setupTeachersPage(b)
                object : RecyclerView.ViewHolder(b.root) {}
            } else {
                val b = PageDirectoryRoomsBinding.inflate(inflater, parent, false)
                roomsBinding = b
                setupRoomsPage(b)
                object : RecyclerView.ViewHolder(b.root) {}
            }
        }

        override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) = Unit
    }

    private fun setupTeachersPage(b: PageDirectoryTeachersBinding) {
        b.rvTeacherLessons.layoutManager = LinearLayoutManager(this)
        b.rvTeacherLessons.adapter = teacherLessonsAdapter

        val cachedTeachers = prefs.getTeachersList()
        if (cachedTeachers.isNotEmpty()) {
            setTeachersAdapter(b, cachedTeachers)
        }
        if (!prefs.isTeachersListFresh()) {
            uiScope.launch {
                ScheduleApiClient.fetchTeachers().onSuccess { list ->
                    if (list.isNotEmpty()) {
                        prefs.saveTeachersList(list)
                        setTeachersAdapter(b, list)
                    }
                }
            }
        }

        b.actvTeacher.setOnItemClickListener { parent, _, pos, _ ->
            selectedTeacherName = parent.getItemAtPosition(pos)?.toString()?.trim().orEmpty()
            loadTeacherSchedule(b)
        }
        b.actvTeacher.setOnEditorActionListener { _, actionId, _ ->
            if (actionId == EditorInfo.IME_ACTION_SEARCH || actionId == EditorInfo.IME_ACTION_DONE) {
                selectedTeacherName = b.actvTeacher.text?.toString()?.trim().orEmpty()
                loadTeacherSchedule(b)
                true
            } else false
        }

        val dayBtns = listOf(b.tDay0, b.tDay1, b.tDay2, b.tDay3, b.tDay4, b.tDay5)
        b.toggleTeacherDays.check(dayBtns[selectedTeacherDayIdx].id)
        b.toggleTeacherDays.addOnButtonCheckedListener { _, id, checked ->
            if (!checked) return@addOnButtonCheckedListener
            val idx = dayBtns.indexOfFirst { it.id == id }
            if (idx >= 0) {
                selectedTeacherDayIdx = idx
                if (selectedTeacherName.isNotBlank()) loadTeacherSchedule(b)
            }
        }
    }

    private fun setTeachersAdapter(b: PageDirectoryTeachersBinding, teachers: List<String>) {
        val adapter = object : ArrayAdapter<String>(
            this,
            android.R.layout.simple_dropdown_item_1line,
            teachers.toMutableList()
        ) {
            private val allItems = teachers.toList()
            private val substringFilter = object : Filter() {
                override fun performFiltering(constraint: CharSequence?): FilterResults {
                    val query = constraint?.toString()?.trim().orEmpty()
                    val filtered = if (query.isEmpty() || query.equals(selectedTeacherName, ignoreCase = true)) {
                        allItems
                    } else {
                        allItems.filter { it.contains(query, ignoreCase = true) }
                    }
                    return FilterResults().apply {
                        values = filtered
                        count = filtered.size
                    }
                }

                @Suppress("UNCHECKED_CAST")
                override fun publishResults(constraint: CharSequence?, results: FilterResults?) {
                    clear()
                    val items = results?.values as? List<String> ?: allItems
                    addAll(items)
                    notifyDataSetChanged()
                }
            }

            override fun getFilter(): Filter = substringFilter
        }
        b.actvTeacher.setAdapter(adapter)
    }

    private fun loadTeacherSchedule(b: PageDirectoryTeachersBinding) {
        if (selectedTeacherName.isBlank()) return
        val dateStr = ScheduleDateHelper.dateForIndex(selectedTeacherDayIdx).toString()

        val cached = prefs.getTeacherScheduleIfFresh(selectedTeacherName, dateStr)
        if (cached != null) {
            renderTeacherSchedule(b, cached)
            return
        }

        b.progressTeacher.visibility = View.VISIBLE
        uiScope.launch {
            val res = ScheduleApiClient.fetchTeacherSchedule(selectedTeacherName, dateStr)
            b.progressTeacher.visibility = View.GONE
            res.onSuccess { resp ->
                prefs.saveTeacherSchedule(selectedTeacherName, resp)
                renderTeacherSchedule(b, resp)
            }.onFailure { err ->
                Toast.makeText(this@DirectoryActivity, err.message ?: "Ошибка загрузки", Toast.LENGTH_SHORT).show()
            }
        }
    }

    private fun renderTeacherSchedule(b: PageDirectoryTeachersBinding, resp: TeacherScheduleResponse) {
        val mapped = resp.lessons.map { t ->
            LessonItem(
                num = t.num,
                subject = if (t.subject.isNotBlank()) "${t.className} • ${t.subject}" else t.className,
                room = t.room,
                time = t.time,
                replaced = t.replaced,
                cancelled = t.cancelled,
                note = t.note
            )
        }
        val today = LocalDate.now()
        val isToday = resp.date == today.toString()
        val timings = if (isToday) ScheduleTimeHelper.computeTimingStates(mapped, resp.date, today) else emptyMap()
        teacherLessonsAdapter.submitList(mapped, timings)

        if (isToday) {
            val bell = ScheduleTimeHelper.computeBellStatus(mapped, resp.date, today, LocalTime.now())
            b.cardWhereNow.visibility = View.VISIBLE
            b.tvWhereNowText.text = when {
                bell?.currentLesson != null -> {
                    val cur = bell.currentLesson
                    val roomStr = if (cur.room.isNotBlank()) "каб. ${cur.room}" else "кабинет не указан"
                    "Сейчас ${cur.num} урок: ${cur.subject} ($roomStr)"
                }
                bell?.nextLesson != null -> {
                    val nxt = bell.nextLesson
                    val roomStr = if (nxt.room.isNotBlank()) "каб. ${nxt.room}" else "кабинет не указан"
                    "Перемена. Далее ${nxt.num} урок: ${nxt.subject} ($roomStr)"
                }
                else -> "Уроки на сегодня закончились"
            }
        } else {
            b.cardWhereNow.visibility = View.GONE
        }
    }

    private fun setupRoomsPage(b: PageDirectoryRoomsBinding) {
        val dayBtns = listOf(b.rDay0, b.rDay1, b.rDay2, b.rDay3, b.rDay4, b.rDay5)
        b.toggleRoomDays.check(dayBtns[selectedRoomDayIdx].id)
        b.toggleRoomDays.addOnButtonCheckedListener { _, id, checked ->
            if (!checked) return@addOnButtonCheckedListener
            val idx = dayBtns.indexOfFirst { it.id == id }
            if (idx >= 0) {
                selectedRoomDayIdx = idx
                loadFreeRooms(b)
            }
        }

        val numBtns = listOf(b.lNum1, b.lNum2, b.lNum3, b.lNum4, b.lNum5, b.lNum6, b.lNum7, b.lNum8)
        b.toggleLessonNums.check(numBtns[(selectedLessonNum - 1).coerceIn(0, 7)].id)
        b.toggleLessonNums.addOnButtonCheckedListener { _, id, checked ->
            if (!checked) return@addOnButtonCheckedListener
            val idx = numBtns.indexOfFirst { it.id == id }
            if (idx >= 0) {
                selectedLessonNum = idx + 1
                currentFreeRooms?.let { renderFreeRoomsForLesson(b, it) }
            }
        }

        loadFreeRooms(b)
    }

    private fun loadFreeRooms(b: PageDirectoryRoomsBinding) {
        val dateStr = ScheduleDateHelper.dateForIndex(selectedRoomDayIdx).toString()
        val cached = prefs.getFreeRoomsIfFresh(dateStr)
        if (cached != null) {
            currentFreeRooms = cached
            renderFreeRoomsForLesson(b, cached)
            return
        }

        b.progressRooms.visibility = View.VISIBLE
        uiScope.launch {
            val res = ScheduleApiClient.fetchFreeRooms(dateStr)
            b.progressRooms.visibility = View.GONE
            res.onSuccess { resp ->
                prefs.saveFreeRooms(resp)
                currentFreeRooms = resp
                renderFreeRoomsForLesson(b, resp)
            }.onFailure { err ->
                Toast.makeText(this@DirectoryActivity, err.message ?: "Ошибка загрузки", Toast.LENGTH_SHORT).show()
            }
        }
    }

    private fun renderFreeRoomsForLesson(b: PageDirectoryRoomsBinding, resp: FreeRoomsResponse) {
        val slot = resp.byLesson.find { it.num == selectedLessonNum }
        b.chipGroupFreeRooms.removeAllViews()
        if (slot == null) {
            b.tvFreeRoomsSummary.text = "Нет данных на $selectedLessonNum урок"
            return
        }
        b.tvFreeRoomsSummary.text =
            "Свободно: ${slot.freeRooms.size} из ${resp.totalRooms} (${slot.time})"

        for (room in slot.freeRooms) {
            val chip = Chip(this).apply {
                text = room
                isClickable = false
                isCheckable = false
            }
            b.chipGroupFreeRooms.addView(chip)
        }
    }
}
