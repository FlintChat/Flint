package dev.flint

import android.media.MediaPlayer
import android.view.SurfaceView
import android.view.ViewGroup
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.*
import androidx.core.view.descendants
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowMediaPlayer
import org.robolectric.shadows.ShadowMediaPlayer.State
import org.robolectric.shadows.util.DataSource.toDataSource

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class VideoPlaybackTest {
    @get:Rule val ui = composeScreenRule()
    private val model = mock(FlintModel::class.java)
    private val video = Attachment("id", "sample.mp4", "video/mp4", 4, "")
    private val audio = video.copy(name = "sample.ogg", type = "audio/ogg")
    private val local = File("local.media")
    private val owner = object : LifecycleOwner {
        override val lifecycle = LifecycleRegistry(this)
    }
    private val visible = mutableStateOf(true)
    private val players = mutableListOf<ShadowMediaPlayer>()
    private lateinit var root: ViewGroup

    private fun show(media: MediaFile, viewer: Boolean = false) {
        ShadowMediaPlayer.setCreateListener { _, shadow -> players.add(shadow) }
        owner.lifecycle.currentState = Lifecycle.State.RESUMED
        ui.setContent {
            root = LocalView.current as ViewGroup
            CompositionLocalProvider(LocalLifecycleOwner provides owner) {
                if (visible.value) {
                    if (viewer) MediaViewer(media, model)
                    else VideoPlayback(media, model, Modifier.fillMaxSize())
                }
            }
        }
        ui.waitForIdle()
    }

    // Robolectric supplies the SurfaceView but the sandbox has no real compositor.
    private fun surface() = shadowOf(root.descendants.filterIsInstance<SurfaceView>().single()).fakeSurfaceHolder

    private fun createSurface(expected: State = State.PREPARING) {
        val count = players.size
        ui.runOnIdle {
            val holder = surface()
            holder.callbacks.forEach { it.surfaceCreated(holder) }
            holder.emitSurfaceChanged(0, 320, 180)
        }
        // Surface creation triggers a recomposition, then setDataSource runs on Dispatchers.IO.
        ui.waitUntil(5_000) {
            ui.waitForIdle()
            players.size > count && players.last().state == expected
        }
        assertEquals(count + 1, players.size)
    }

    private fun awaitReleased(player: ShadowMediaPlayer) {
        // Compose may be idle while the media worker is still unwinding on IO.
        ui.waitUntil(5_000) {
            ui.waitForIdle()
            player.state == State.END
        }
        assertEquals(State.END, player.state)
    }

    private fun streamedVideo(): VideoRangeSource {
        val source = VideoRangeSource(4, 4) { _, _ -> byteArrayOf(1, 2, 3, 4) }
        `when`(model.videoSource(video)).thenReturn(source)
        // Negative delay lets the test deliver the prepared event after checking the loading state.
        ShadowMediaPlayer.addMediaInfo(toDataSource(source), ShadowMediaPlayer.MediaInfo(60_000, -1))
        show(MediaFile(video))
        createSurface()
        return source
    }

    @Test fun streamStartsOnPreparationTracksBufferingAndPausesInBackground() {
        streamedVideo()
        val player = players.single()
        ui.onNodeWithTag("video-surface").assertExists()
        ui.runOnIdle { player.invokePreparedListener() }
        assertEquals(State.STARTED, player.state)
        ui.runOnIdle { player.invokeInfoListener(MediaPlayer.MEDIA_INFO_VIDEO_RENDERING_START, 0) }
        ui.onNodeWithTag("video-ready").assertExists()
        ui.runOnIdle { player.invokeInfoListener(MediaPlayer.MEDIA_INFO_BUFFERING_START, 0) }
        ui.onNodeWithTag("video-surface").assertExists()
        ui.runOnIdle { player.invokeInfoListener(MediaPlayer.MEDIA_INFO_BUFFERING_END, 0) }
        ui.onNodeWithTag("video-ready").assertExists()
        ui.runOnIdle { owner.lifecycle.currentState = Lifecycle.State.STARTED }
        assertEquals(State.PAUSED, player.state)
    }

    @Test fun preparingWhilePausedDoesNotAutoplayOrLeaveSpinnerVisible() {
        streamedVideo()
        ui.runOnIdle {
            owner.lifecycle.currentState = Lifecycle.State.STARTED
            players.single().invokePreparedListener()
        }
        ui.onNodeWithTag("video-ready").assertExists()
        assertEquals(State.PREPARED, players.single().state)
    }

    @Test fun surfaceLossClosesRangeSourceAndReleasesPlayerEvenDuringPreparation() {
        val source = streamedVideo()
        assertEquals(1, source.readAt(0, ByteArray(1), 0, 1))
        ui.runOnIdle {
            val holder = surface()
            holder.callbacks.forEach { it.surfaceDestroyed(holder) }
        }
        awaitReleased(players.single())
        assertThrows(IOException::class.java) { source.readAt(0, ByteArray(1), 0, 1) }
        ui.onNodeWithText("Download and play").assertDoesNotExist()
    }

    @Test fun disposingReadyPlayerClosesStreamAndReleasesDecoder() {
        val source = streamedVideo()
        ui.runOnIdle { players.single().invokePreparedListener() }
        ui.runOnIdle { visible.value = false }
        awaitReleased(players.single())
        assertThrows(IOException::class.java) { source.readAt(0, ByteArray(1), 0, 1) }
    }

    @Test fun decoderErrorReleasesStreamAndOffersDownloadWithRetryAfterFailure() {
        val source = streamedVideo()
        runBlocking {
            `when`(model.videoFile(video)).thenAnswer { throw IOException("offline") }.thenReturn(local)
        }
        ui.runOnIdle { players.single().invokeErrorListener(MediaPlayer.MEDIA_ERROR_UNKNOWN, 0) }
        ui.onNodeWithText("This video couldn’t stream.").assertExists()
        awaitReleased(players.single())
        assertThrows(IOException::class.java) { source.readAt(0, ByteArray(1), 0, 1) }
        ui.onNodeWithText("Download and play").performClick()
        ui.onNodeWithText("Couldn’t download the video.").assertExists()
        ui.onNodeWithText("Download and play").performClick()
        ui.onNodeWithText("Couldn’t download the video.").assertDoesNotExist()
        runBlocking { verify(model, times(2)).videoFile(video) }
    }

    @Test fun cancelledDownloadIsNotPresentedAsNetworkFailure() {
        `when`(model.videoSource(video)).thenThrow(IllegalStateException("closed"))
        runBlocking { `when`(model.videoFile(video)).thenThrow(CancellationException("dismissed")) }
        show(MediaFile(video))
        createSurface(State.END)
        ui.onNodeWithText("Download and play").performClick()
        ui.onNodeWithText("Couldn’t download the video.").assertDoesNotExist()
        ui.onNodeWithText("This video couldn’t stream.").assertExists()
        runBlocking { verify(model).videoFile(video) }
    }

    @Test fun unreadableLocalVideoDoesNotTryToStreamOrOfferRedownload() {
        ShadowMediaPlayer.addException(toDataSource(local.path), IOException("missing"))
        show(MediaFile(video, local))
        createSurface(State.END)
        ui.onNodeWithText("This video couldn’t stream.").assertExists()
        ui.onNodeWithText("Download and play").assertDoesNotExist()
        verify(model, never()).videoSource(video)
    }

    @Test fun voiceMetadataOverridesVideoMimeAndAudioPlaybackCanBePausedAndReplayed() {
        ShadowMediaPlayer.addMediaInfo(toDataSource(local.path), ShadowMediaPlayer.MediaInfo(60_000, -1))
        show(MediaFile(video.copy(voiceDurationMs = 60_000), local), viewer = true)
        ui.onNodeWithText("Voice message").assertExists()
        ui.onNodeWithTag("video-surface").assertDoesNotExist()
        ui.onNodeWithText("Play").assertIsNotEnabled()
        val player = players.single()
        ui.runOnIdle { player.invokePreparedListener() }
        ui.onNodeWithText("Play").performClick()
        ui.onNodeWithText("Pause").performClick()
        assertEquals(State.PAUSED, player.state)
        ui.onNodeWithText("Play").performClick()
        assertEquals(State.STARTED, player.state)
        ui.runOnIdle { player.invokeCompletionListener() }
        ui.onNodeWithText("Play").assertIsEnabled()
        ui.runOnIdle { visible.value = false }
        ui.waitForIdle()
        assertEquals(State.END, player.state)
    }

    @Test fun unreadableAudioShowsErrorInsteadOfControlsAndCanBeClosed() {
        ShadowMediaPlayer.addException(toDataSource(local.path), IOException("missing"))
        show(MediaFile(audio, local), viewer = true)
        ui.onNodeWithText("This audio could not be played.").assertExists()
        ui.onNodeWithText("Play").assertDoesNotExist()
        ui.onNodeWithContentDescription("Close attachment").performClick()
        verify(model).closeMedia()
    }

    @Test fun unsupportedAttachmentOffersSaveAndNoPlayer() {
        val document = video.copy(name = "paper.pdf", type = "")
        show(MediaFile(document, local), viewer = true)
        ui.onNodeWithText(document.name).assertExists()
        ui.onNodeWithText("Save this file to open it in another app.").assertExists()
        ui.onNodeWithText("Save").assertIsEnabled()
        assertTrue(players.isEmpty())
    }

    @Test fun localPlaybackUsesCachedFileAndSurvivesSurfaceRecreation() {
        ShadowMediaPlayer.addMediaInfo(toDataSource(local.path), ShadowMediaPlayer.MediaInfo(60_000, -1))
        show(MediaFile(video, local))
        createSurface()
        val original = players.single()
        ui.runOnIdle { original.invokePreparedListener() }
        ui.runOnIdle {
            val holder = surface()
            holder.callbacks.forEach { it.surfaceDestroyed(holder) }
        }
        awaitReleased(original)
        createSurface()
        ui.runOnIdle { players.last().invokePreparedListener() }
        assertEquals(State.STARTED, players.last().state)
        assertEquals(toDataSource(local.path), players.last().dataSource)
        verify(model, never()).videoSource(video)
    }

    @Test fun asynchronousAudioFailureReplacesControlsAndStillReleasesPlayer() {
        ShadowMediaPlayer.addMediaInfo(toDataSource(local.path), ShadowMediaPlayer.MediaInfo(60_000, -1))
        show(MediaFile(audio, local), viewer = true)
        val player = players.single()
        ui.runOnIdle { player.invokePreparedListener() }
        ui.onNodeWithText("Play").performClick()
        ui.runOnIdle { player.invokeErrorListener(MediaPlayer.MEDIA_ERROR_UNKNOWN, 0) }
        ui.onNodeWithText("This audio could not be played.").assertExists()
        ui.onNodeWithText("Pause").assertDoesNotExist()
        ui.runOnIdle { visible.value = false }
        ui.waitForIdle()
        assertEquals(State.END, player.state)
    }
}
