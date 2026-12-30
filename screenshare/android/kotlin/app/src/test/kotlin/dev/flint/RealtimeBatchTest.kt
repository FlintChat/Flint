package dev.flint

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.asFlow
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test

class RealtimeBatchTest {
    @Test
    fun keepsBothOlderMessagesAndResyncWhenConsumerIsBusy() = runBlocking {
        val source = Channel<RealtimeEvent>(8)
        val started = CompletableDeferred<Unit>()
        val release = CompletableDeferred<Unit>()
        val seen = linkedSetOf<RealtimeEvent>()
        val consumer = launch {
            source.receiveAsFlow().synchronizationBatches(wait = {
                started.complete(Unit)
                release.await()
            }).collect { seen.addAll(it) }
        }
        val first = RealtimeEvent("message.updated", "older-a")
        val second = RealtimeEvent("message.deleted", "older-b")
        val resync = RealtimeEvent("resync")
        source.send(first)
        started.await()
        source.send(second)
        source.send(first)
        source.send(resync)
        source.close()
        release.complete(Unit)
        consumer.join()
        assertEquals(linkedSetOf(first, second, resync), seen)
    }

    @Test
    fun boundsEachSynchronizationBatchAndKeepsFollowingEvents() = runBlocking {
        val events = (0 until 70).map { RealtimeEvent("message.updated", messageId = "m$it") }
        val batches = events.asFlow().synchronizationBatches(wait = {}).toList()

        assertEquals(70, batches.sumOf { it.size })
        assert(batches.all { it.size in 1..64 })
        assertEquals(events.toSet(), batches.flatten().toSet())
    }
}








