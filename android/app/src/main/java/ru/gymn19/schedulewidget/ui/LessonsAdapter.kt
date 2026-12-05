package ru.gymn19.schedulewidget.ui

import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import androidx.core.content.ContextCompat
import androidx.recyclerview.widget.RecyclerView
import ru.gymn19.schedulewidget.R
import ru.gymn19.schedulewidget.data.LessonItem
import ru.gymn19.schedulewidget.data.LessonTimingState
import ru.gymn19.schedulewidget.databinding.ItemLessonBinding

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
            binding.tvNum.text = item.num.toString()
            binding.tvSubject.text = item.subject.ifBlank { "Урок" }
            binding.tvTime.text = item.time

            if (item.room.isNotBlank()) {
                binding.tvRoom.visibility = View.VISIBLE
                binding.tvRoom.text = "каб. ${item.room}"
            } else {
                binding.tvRoom.visibility = View.GONE
            }

            if (!item.note.isNullOrBlank()) {
                binding.tvNote.visibility = View.VISIBLE
                binding.tvNote.text = item.note
            } else {
                binding.tvNote.visibility = View.GONE
            }

            when (timing) {
                is LessonTimingState.Active -> {
                    binding.tvTimingBadge.visibility = View.VISIBLE
                    binding.tvTimingBadge.text = "• Идёт сейчас (${timing.minutesLeft} мин)"
                    binding.tvTimingBadge.setTextColor(
                        ContextCompat.getColor(ctx, R.color.accent_primary)
                    )
                }
                is LessonTimingState.Upcoming -> {
                    binding.tvTimingBadge.visibility = View.VISIBLE
                    binding.tvTimingBadge.text = "• Скоро (через ${timing.minutesUntil} мин)"
                    binding.tvTimingBadge.setTextColor(
                        ContextCompat.getColor(ctx, R.color.accent_primary)
                    )
                }
                LessonTimingState.Normal -> {
                    binding.tvTimingBadge.visibility = View.GONE
                }
            }

            val isActiveOrUpcoming = timing !is LessonTimingState.Normal
            when {
                item.replaced -> {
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
    }
}
