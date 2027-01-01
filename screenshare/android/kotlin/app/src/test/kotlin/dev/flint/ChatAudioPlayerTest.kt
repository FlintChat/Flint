package dev.flint

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import java.io.File
import java.io.IOException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.*
import org.junit.Test
import org.mockito.ArgumentCaptor
import org.mockito.Mockito.*

@OptIn(ExperimentalCoroutinesApi::class)
class ChatAudioPlayerTest {
    private val first = Attachment("a", "sample.mp3", "audio/mpeg", 3, "sha")
    private val second = first.copy(id = "b")
    private val manager = mock(AudioManager::class.java)
    private val focus = mock(AudioFocusRequest::class.java)
    private val context = mock(Context::class.java)
    private val source = File("owned-audio-fixture")
    private lateinit var player: ChatAudioPlayer
    private lateinit var media: List<MediaPlayer>

    private fun exercise(
        load: suspend (Attachment) -> File = { source },
        check: suspend TestScope.() -> Unit
    ) = runTest {
        `when`(context.getSystemService(AudioManager::class.java)).thenReturn(manager)
        `when`(manager.requestAudioFocus(focus)).thenReturn(AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
        val builders = withSettings().defaultAnswer(RETURNS_SELF)
        mockConstruction(AudioAttributes.Builder::class.java, builders) { builder, _ ->
            `when`(builder.build()).thenReturn(mock(AudioAttributes::class.java))
        }.use {
            mockConstruction(AudioFocusRequest.Builder::class.java, builders) { builder, _ ->
                `when`(builder.build()).thenReturn(focus)
            }.use {
                mockConstruction(MediaPlayer::class.java).use { players ->
                    media = players.constructed()
                    player = ChatAudioPlayer(context, this, load)
                    try { check() } finally { player.close() }
                }
            }
        }
    }

    private fun prepare(audio: MediaPlayer, duration: Int = 1000) {
        `when`(audio.duration).thenReturn(duration)
        val listener = ArgumentCaptor.forClass(MediaPlayer.OnPreparedListener::class.java)
        verify(audio).setOnPreparedListener(listener.capture())
        listener.value.onPrepared(audio)
    }

    @Test fun repeatedTapCancelsPendingLoadWithoutStartingPlayback() {
        var cancelled = false
        exercise(load = { try { awaitCancellation() } finally { cancelled = true } }) {
            assertFalse(player.seek(0.5f))
            player.toggle(first)
            runCurrent()
            assertTrue(player.loading)
            assertFalse(player.seek(0.5f))
            player.toggle(first)
            runCurrent()
            assertTrue(cancelled)
            assertNull(player.selected)
            assertFalse(player.failed)
            assertTrue(media.isEmpty())
            verifyNoInteractions(manager)
        }
    }

    @Test fun retryAfterIoFailureLoadsSameAttachmentAndRejectsNegativeDuration() {
        var requests = 0
        exercise(load = { if (++requests == 1) throw IOException("offline") else source }) {
            player.toggle(first)
            runCurrent()
            assertTrue(player.failed)
            assertFalse(player.loading)
            assertFalse(player.seek(1f))
            player.toggle(first)
            runCurrent()
            val audio = media.single()
            verify(audio).setDataSource(source.path)
            verify(audio).prepareAsync()
            prepare(audio, -1)
            assertFalse(player.failed)
            assertEquals(2, requests)
            assertEquals(0, player.duration(first.id))
            assertFalse(player.seek(1f))
            verify(audio, never()).seekTo(anyInt())
        }
    }

    @Test fun switchingTracksIgnoresLateCallbacksAndReleasesOldPlayer() = exercise {
        player.toggle(first)
        runCurrent()
        val old = media.single()
        player.toggle(second)
        runCurrent()
        verify(old).release()
        prepare(old)
        val errors = ArgumentCaptor.forClass(MediaPlayer.OnErrorListener::class.java)
        verify(old).setOnErrorListener(errors.capture())
        assertTrue(errors.value.onError(old, 1, 0))
        verify(old, never()).start()
        assertTrue(player.loading)
        assertFalse(player.failed)
        assertEquals(second.id, player.selected)
        prepare(media.last())
        assertTrue(player.playing)
        assertEquals(0, player.duration(first.id))
        assertEquals(1000, player.duration(second.id))
    }

    @Test fun deniedFocusCanBeRetriedAndCompletionStopsTicker() = exercise {
        `when`(manager.requestAudioFocus(focus)).thenReturn(
            AudioManager.AUDIOFOCUS_REQUEST_FAILED, AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
        player.toggle(first)
        runCurrent()
        val audio = media.single()
        prepare(audio)
        verify(audio, never()).start()
        assertFalse(player.playing)
        assertFalse(player.loading)
        player.toggle(first)
        verify(audio).start()
        `when`(audio.currentPosition).thenReturn(420)
        runCurrent()
        assertEquals(420, player.position)
        val listener = ArgumentCaptor.forClass(MediaPlayer.OnCompletionListener::class.java)
        verify(audio).setOnCompletionListener(listener.capture())
        listener.value.onCompletion(audio)
        advanceTimeBy(100)
        assertEquals(0, player.position)
        assertFalse(player.playing)
        verify(manager).abandonAudioFocusRequest(focus)
    }

    @Test fun seekingClampsToDurationAndPauseReleasesFocusOnlyOnce() = exercise {
        player.toggle(first)
        runCurrent()
        val audio = media.single()
        prepare(audio, 2000)
        for ((fraction, expected) in listOf(-1f to 0, 0.25f to 500, 2f to 2000)) {
            assertTrue(player.seek(fraction))
            assertEquals(expected, player.position)
            verify(audio).seekTo(expected)
        }
        player.toggle(first)
        player.pause()
        assertFalse(player.playing)
        verify(audio).pause()
        verify(manager).abandonAudioFocusRequest(focus)
        player.close()
        assertEquals(0, player.position)
        verify(audio).release()
    }

    @Test fun decoderStartFailureReleasesPlayerAndFocus() = exercise {
        player.toggle(first)
        runCurrent()
        val audio = media.single()
        doThrow(IllegalStateException()).`when`(audio).start()
        prepare(audio)
        assertTrue(player.failed)
        assertFalse(player.playing)
        assertFalse(player.loading)
        verify(audio).release()
        verify(manager).abandonAudioFocusRequest(focus)
    }
}
