package ru.gymn19.schedulewidget

import org.junit.Assert.assertEquals
import org.junit.Test
import ru.gymn19.schedulewidget.util.FcmTopicManager

class FcmTopicManagerTest {

    @Test
    fun encodesClassToFcmTopicMatchingRust() {
        assertEquals("cls_39d0b0", FcmTopicManager.classToTopic("9а"))
        assertEquals("cls_39d0b0", FcmTopicManager.classToTopic("  9А  "))
        assertEquals(
            FcmTopicManager.classToTopic("10 Матем"),
            FcmTopicManager.classToTopic("10 матем")
        )
        assertEquals(
            FcmTopicManager.classToTopic("  10   Матем  "),
            FcmTopicManager.classToTopic("10 матем")
        )
    }

    @Test
    fun computesTargetTopicsAndSubscribeUnsubscribeDelta() {
        val initial = FcmTopicManager.computeTargetTopics("9а", "9а")
        assertEquals(setOf("gymn19_all", "cls_39d0b0"), initial)

        val next = FcmTopicManager.computeTargetTopics("9а", "9б")
        val delta = FcmTopicManager.computeDelta(initial, next)
        assertEquals(setOf(FcmTopicManager.classToTopic("9б")), delta.toSubscribe)
        assertEquals(emptySet<String>(), delta.toUnsubscribe)

        val switched = FcmTopicManager.computeTargetTopics("10а", "10а")
        val delta2 = FcmTopicManager.computeDelta(next, switched)
        assertEquals(setOf(FcmTopicManager.classToTopic("10а")), delta2.toSubscribe)
        assertEquals(
            setOf(FcmTopicManager.classToTopic("9а"), FcmTopicManager.classToTopic("9б")),
            delta2.toUnsubscribe
        )
    }
}
