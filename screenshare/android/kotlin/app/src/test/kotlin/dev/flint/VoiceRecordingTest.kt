package dev.flint

import android.content.Context
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlinx.coroutines.*
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.mockito.Mockito.*

@OptIn(ExperimentalCoroutinesApi::class)
class VoiceRecordingTest {
    @get:Rule val cache = TemporaryFolder()
    private val context = mock(Context::class.java)
    private val finish = CompletableDeferred<Boolean>()

    @Before fun setup() {
        `when`(context.cacheDir).thenReturn(cache.root)
        Dispatchers.setMain(Dispatchers.Unconfined)
    }

    @After fun reset() = Dispatchers.resetMain()

    private fun assertClean() = assertTrue(cache.root.listFiles()!!.isEmpty())

    @Test fun writesPlayableMonoPcmWithExactSamplesAndDigest() = runBlocking {
        var started = false
        var reads = 0
        var accepted: StagedFile? = null
        captureVoice(context, null, finish, { started = true }, input = { consume ->
            consume {
                assertTrue(started)
                when (++reads) {
                    1 -> shortArrayOf(Short.MIN_VALUE, -1)
                    else -> {
                        finish.complete(true)
                        shortArrayOf(0, 0x1234, Short.MAX_VALUE)
                    }
                }
            }
        }) { accepted = it; true }
        val staged = requireNotNull(accepted)
        assertTrue(staged.recordedVoice)
        assertEquals("Voice message.wav", staged.name)
        assertEquals("audio/wav", staged.type)
        assertEquals(54L, staged.file.length())
        // Independent reference from Python wave, mono 16 kHz, five signed 16-bit samples.
        val expected = "524946462e00000057415645666d74201000000001000100803e0000007d000002001000646174610a0000000080ffff00003412ff7f"
        assertEquals(expected, staged.file.readBytes().joinToString("") { "%02x".format(it) })
        assertEquals("6d263ad1da68eacded0f9d814618d6765628a809f587e7e43c84ded1f406de38", staged.sha)
    }

    @Test fun limitsDurationEvenWhenFinalBlockCrossesTwoMinutes() = runBlocking {
        var reads = 0
        var accepted: StagedFile? = null
        val samples = ShortArray(15_999) { 7 }
        captureVoice(context, null, finish, {}, input = { consume ->
            consume {
                check(++reads <= 121) { "recording exceeded two minutes" }
                samples
            }
        }) { accepted = it; true }
        assertEquals(121, reads)
        val file = requireNotNull(accepted).file
        assertEquals(3_840_044L, file.length())
        val bytes = ByteArray(44)
        java.io.DataInputStream(file.inputStream()).use { it.readFully(bytes) }
        val header = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        assertEquals(3_840_036, header.getInt(4))
        assertEquals(3_840_000, header.getInt(40))
    }

    @Test fun stopBeforeStartDoesNotOpenInputOrStageFile() = runBlocking {
        finish.complete(true)
        captureVoice(context, null, finish, { fail() }, input = { fail() }) { error("unexpected file") }
        assertClean()
    }

    @Test fun emptyRecordingIsReportedAndRemoved() = runBlocking {
        val failure = runCatching {
            captureVoice(context, null, finish, { finish.complete(true) }, input = { consume ->
                consume { error("unexpected read") }
            }) { error("unexpected file") }
        }.exceptionOrNull()
        assertTrue(failure is IOException)
        assertEquals("The recording was too short. Try again.", failure?.message)
        assertClean()
    }

    @Test fun cancelledOrRejectedRecordingNeverRemainsInCache() = runBlocking {
        for (send in listOf(false, true)) {
            val stop = CompletableDeferred<Boolean>()
            var offered = false
            captureVoice(context, null, stop, {}, input = { consume ->
                consume { stop.complete(send); shortArrayOf(1) }
            }) {
                assertTrue(it.file.isFile)
                offered = true
                false
            }
            assertEquals(send, offered)
            assertClean()
        }
    }

    @Test fun failureAfterPartialWriteIsPropagatedAndFileRemoved() = runBlocking {
        var reads = 0
        val disconnected = IOException("disconnected")
        val failure = runCatching {
            captureVoice(context, null, finish, {}, input = { consume ->
                consume { if (++reads == 1) shortArrayOf(2) else throw disconnected }
            }) { error("unexpected file") }
        }.exceptionOrNull()
        assertTrue(failure is IOException)
        assertEquals(disconnected.message, failure?.message)
        assertEquals(2, reads)
        assertClean()
    }

    @Test fun cancellationDuringReadDeletesPartialRecording() = runBlocking {
        val waiting = CompletableDeferred<Unit>()
        val job = launch {
            captureVoice(context, null, finish, {}, input = { consume ->
                var firstBlock = true
                consume {
                    if (firstBlock) {
                        firstBlock = false
                        shortArrayOf(123)
                    } else {
                        waiting.complete(Unit)
                        awaitCancellation()
                    }
                }
            }) { error("unexpected file") }
        }
        try {
            withTimeout(5_000) { waiting.await() }
            assertEquals(46L, cache.root.listFiles()!!.single().length())
        } finally {
            job.cancelAndJoin()
        }
        assertTrue(job.isCancelled)
        assertClean()
    }
}
