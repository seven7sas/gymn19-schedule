package ru.gymn19.schedulewidget.ui

import android.graphics.Paint
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import androidx.core.content.ContextCompat
import androidx.recyclerview.widget.RecyclerView
import ru.gymn19.schedulewidget.R
import ru.gymn19.schedulewidget.data.LessonGroupItem
import ru.gymn19.schedulewidget.data.LessonItem
import ru.gymn19.schedulewidget.data.LessonTimingState
import ru.gymn19.schedulewidget.databinding.ItemLessonBinding
import ru.gymn19.schedulewidget.databinding.ItemLessonGroupBinding

class LessonsAdapter : RecyclerView.Adapter<LessonsAdapter.LessonViewHolder>() {
    private var items: List<LessonItem> = emptyList()
    private var timingStates: Map<Int, LessonTimingState> = emptyMap()

    fun submitList(lessons: List<LessonItem>, timings: Map<Int, LessonTimingState>) {
        items = lessons
        timingStates = timings
        notifyDataSetChanged()
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): LessonViewHolder {
        val binding = ItemLessonBinding.inflate(LayoutInflater.from(parent.context), parent, false)
        return LessonViewHolder(binding)
    }

    override fun onBindViewHolder(holder: LessonViewHolder, position: Int) {
        val item = items[position]
        val timing = timingStates[item.num] ?: LessonTimingState.Normal
        holder.bind(item, timing)
    }

    override fun getItemCount(): Int = items.size

    class LessonViewHolder(private val binding: ItemLessonBinding) :
        RecyclerView.ViewHolder(binding.root) {

        fun bind(item: LessonItem, timing: LessonTimingState) {
            val ctx = binding.root.context
            val hasMultiGroups = item.groups.size > 1

            val headerSubject = if (hasMultiGroups) {
                val distinctAll = item.groups
                    .map { it.subject.trim() }
                    .filter { it.isNotEmpty() }
                    .distinct()
                if (distinctAll.size == 1) distinctAll[0]
                else if (distinctAll.isNotEmpty()) distinctAll.joinToString(" / ")
                else item.subject.ifBlank { "Урок" }
            } else {
                item.subject.ifBlank { "Урок" }
            }

            binding.tvNum.text = item.num.toString()
            binding.tvSubject.text = headerSubject
            binding.tvTime.text = item.time

            if (!hasMultiGroups && !item.teacher.isNullOrBlank()) {
                binding.tvTeacher.visibility = View.VISIBLE
                binding.tvTeacher.text = item.teacher
            } else {
                binding.tvTeacher.visibility = View.GONE
            }

            if (item.cancelled) {
                binding.tvSubject.paintFlags =
                    binding.tvSubject.paintFlags or Paint.STRIKE_THRU_TEXT_FLAG
                binding.root.alpha = 0.65f
                if (hasMultiGroups) {
                    binding.tvRoom.visibility = View.GONE
                } else {
                    binding.tvRoom.visibility = View.VISIBLE
                    binding.tvRoom.text = "Отмена"
                    binding.tvRoom.setTextColor(ContextCompat.getColor(ctx, R.color.accent_replaced))
                }
            } else {
                binding.tvSubject.paintFlags =
                    binding.tvSubject.paintFlags and Paint.STRIKE_THRU_TEXT_FLAG.inv()
                binding.root.alpha = 1.0f
                binding.tvRoom.setTextColor(ContextCompat.getColor(ctx, R.color.text_primary))
                if (hasMultiGroups || item.room.isBlank()) {
                    binding.tvRoom.visibility = View.GONE
                } else {
                    binding.tvRoom.visibility = View.VISIBLE
                    binding.tvRoom.text = item.room
                }
            }

            val groupCarriesStatus = hasMultiGroups && item.groups.any { !it.status.isNullOrBlank() }
            if (!item.note.isNullOrBlank() && !groupCarriesStatus) {
                binding.tvNote.visibility = View.VISIBLE
                binding.tvNote.text = item.note
            } else {
                binding.tvNote.visibility = View.GONE
            }

            if (hasMultiGroups) {
                bindSubgroups(item.groups)
                binding.layoutGroups.visibility = View.VISIBLE
            } else {
                binding.layoutGroups.removeAllViews()
                binding.layoutGroups.visibility = View.GONE
            }

            when (val effectiveTiming = if (item.cancelled) LessonTimingState.Normal else timing) {
                is LessonTimingState.Active -> {
                    binding.tvTimingBadge.visibility = View.VISIBLE
                    binding.tvTimingBadge.text = "• Идёт сейчас (${effectiveTiming.minutesLeft} мин)"
                    binding.tvTimingBadge.setTextColor(
                        ContextCompat.getColor(ctx, R.color.accent_primary)
                    )
                }
                is LessonTimingState.Upcoming -> {
                    binding.tvTimingBadge.visibility = View.VISIBLE
                    binding.tvTimingBadge.text = "• Скоро (через ${effectiveTiming.minutesUntil} мин)"
                    binding.tvTimingBadge.setTextColor(
                        ContextCompat.getColor(ctx, R.color.accent_primary)
                    )
                }
                LessonTimingState.Normal -> {
                    binding.tvTimingBadge.visibility = View.GONE
                }
            }

            val isActiveOrUpcoming = !item.cancelled && timing !is LessonTimingState.Normal
            when {
                item.replaced || item.cancelled -> {
                    binding.cardLesson.setCardBackgroundColor(
                        ContextCompat.getColor(ctx, R.color.bg_card_replaced)
                    )
                    binding.cardLesson.strokeColor =
                        ContextCompat.getColor(ctx, R.color.accent_replaced)
                    binding.viewAccentBar.visibility = View.VISIBLE
                    binding.viewAccentBar.setBackgroundColor(
                        ContextCompat.getColor(ctx, R.color.accent_replaced)
                    )
                }
                isActiveOrUpcoming -> {
                    binding.cardLesson.setCardBackgroundColor(
                        ContextCompat.getColor(ctx, R.color.bg_card_active)
                    )
                    binding.cardLesson.strokeColor =
                        ContextCompat.getColor(ctx, R.color.accent_primary)
                    binding.viewAccentBar.visibility = View.VISIBLE
                    binding.viewAccentBar.setBackgroundColor(
                        ContextCompat.getColor(ctx, R.color.accent_primary)
                    )
                }
                else -> {
                    binding.cardLesson.setCardBackgroundColor(
                        ContextCompat.getColor(ctx, R.color.bg_card)
                    )
                    binding.cardLesson.strokeColor =
                        ContextCompat.getColor(ctx, R.color.card_stroke)
                    binding.viewAccentBar.visibility = View.GONE
                }
            }
        }

        private fun bindSubgroups(groups: List<LessonGroupItem>) {
            val container = binding.layoutGroups
            val ctx = container.context
            val inflater = LayoutInflater.from(ctx)
            container.removeAllViews()

            val distinctSubjects = groups
                .map { it.subject.trim() }
                .filter { it.isNotEmpty() }
                .distinct()
            val showSubjectPerRow = distinctSubjects.size > 1
            val gapPx = (5 * ctx.resources.displayMetrics.density).toInt()

            for ((index, g) in groups.withIndex()) {
                val rowBinding = ItemLessonGroupBinding.inflate(inflater, container, false)
                if (index > 0) {
                    val lp = (rowBinding.root.layoutParams as? LinearLayout.LayoutParams)
                        ?: LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT
                        )
                    lp.topMargin = gapPx
                    rowBinding.root.layoutParams = lp
                }

                val subj = g.subject.trim()
                val teacher = g.teacher.trim()
                if (showSubjectPerRow && subj.isNotEmpty() && teacher.isNotEmpty()) {
                    rowBinding.tvGroupPrimary.text = subj
                    rowBinding.tvGroupSecondary.visibility = View.VISIBLE
                    rowBinding.tvGroupSecondary.text = teacher
                } else {
                    rowBinding.tvGroupPrimary.text =
                        teacher.ifEmpty { subj.ifEmpty { "Подгруппа ${index + 1}" } }
                    rowBinding.tvGroupSecondary.visibility = View.GONE
                }

                if (g.cancelled) {
                    rowBinding.tvGroupPrimary.paintFlags =
                        rowBinding.tvGroupPrimary.paintFlags or Paint.STRIKE_THRU_TEXT_FLAG
                    rowBinding.tvGroupSecondary.paintFlags =
                        rowBinding.tvGroupSecondary.paintFlags or Paint.STRIKE_THRU_TEXT_FLAG
                    rowBinding.tvGroupPrimary.setTextColor(
                        ContextCompat.getColor(ctx, R.color.text_secondary)
                    )
                } else {
                    rowBinding.tvGroupPrimary.paintFlags =
                        rowBinding.tvGroupPrimary.paintFlags and Paint.STRIKE_THRU_TEXT_FLAG.inv()
                    rowBinding.tvGroupSecondary.paintFlags =
                        rowBinding.tvGroupSecondary.paintFlags and Paint.STRIKE_THRU_TEXT_FLAG.inv()
                    rowBinding.tvGroupPrimary.setTextColor(
                        ContextCompat.getColor(ctx, R.color.text_primary)
                    )
                }

                val statusText = g.status?.trim().orEmpty()
                if (statusText.isNotEmpty()) {
                    rowBinding.tvGroupStatus.visibility = View.VISIBLE
                    rowBinding.tvGroupStatus.text = statusText
                } else if (g.cancelled) {
                    rowBinding.tvGroupStatus.visibility = View.VISIBLE
                    rowBinding.tvGroupStatus.text = "Отмена"
                } else {
                    rowBinding.tvGroupStatus.visibility = View.GONE
                }

                val roomText = g.room.trim()
                if (!g.cancelled && roomText.isNotEmpty()) {
                    rowBinding.tvGroupRoom.visibility = View.VISIBLE
                    rowBinding.tvGroupRoom.text = roomText
                    val roomColor = if (g.replaced) R.color.accent_replaced else R.color.text_primary
                    rowBinding.tvGroupRoom.setTextColor(ContextCompat.getColor(ctx, roomColor))
                } else {
                    rowBinding.tvGroupRoom.visibility = View.GONE
                }

                container.addView(rowBinding.root)
            }
        }
    }
}
