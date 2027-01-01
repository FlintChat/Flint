package dev.flint

import android.app.Activity
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.core.app.ActivityOptionsCompat
import java.io.File
import java.io.IOException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.rules.TemporaryFolder
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowMediaPlayer
import org.robolectric.shadows.ShadowMediaPlayer.State
import org.robolectric.shadows.util.DataSource.toDataSource

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w400dp-h800dp")
class ConversationMediaTest {
    @get:Rule val ui = composeScreenRule()
    @get:Rule val temp = TemporaryFolder()
    private val model = mock(FlintModel::class.java)
    private val sam = Person("sam", "sam", "Sam", "online", "")
    private val lee = Person("lee", "lee", "Lee", "away", "")
    private val chat = FlintState(user = sam, active = Conversation("thread", lee), page = Page.Chats)
    private val state = MutableStateFlow(chat)
    private val revision = MutableStateFlow(0L)
    private val message = ChatMessage("id", lee.id, "", "2027-01-01T10:00:00Z",
        false, "", "", emptyList(), emptyList(), false)
    private val photo = Attachment("picture", "photo.png", "image/png", 100, "")
    private val video = Attachment("movie", "sample.mp4", "video/mp4", 100, "")
    private val audio = Attachment("track", "music.ogg", "audio/ogg", 100, "")
    private val voice = audio.copy(id = "voice", name = "clip.ogg", voiceDurationMs = 65_000)
    private val document = Attachment("doc", "notes.dat", "", 100, "")
    private val source = File("audio.media")
    private val players = mutableListOf<ShadowMediaPlayer>()
    private val launches = mutableListOf<Intent>()
    private var destination: Uri? = null
    private val registry = object : ActivityResultRegistryOwner {
        override val activityResultRegistry = object : ActivityResultRegistry() {
            override fun <I, O> onLaunch(
                requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?
            ) {
                launches += contract.createIntent(RuntimeEnvironment.getApplication(), input)
                val uri = destination
                if (uri == null) dispatchResult(requestCode, Activity.RESULT_CANCELED, null)
                else dispatchResult(requestCode, Activity.RESULT_OK, Intent().setData(uri))
            }
        }
    }

    private fun show(initial: FlintState) {
        state.value = initial
        `when`(model.state).thenReturn(state)
        `when`(model.attachmentChanges).thenReturn(revision)
        ShadowMediaPlayer.setCreateListener { _, shadow -> players.add(shadow) }
        ShadowMediaPlayer.addMediaInfo(toDataSource(source.path), ShadowMediaPlayer.MediaInfo(120_000, -1))
        ui.setContent {
            CompositionLocalProvider(LocalFlintModel provides model, LocalActivityResultRegistryOwner provides registry) {
                MaterialTheme(colorScheme = darkColorScheme()) { ChatScreen(state.collectAsState().value, model) }
            }
        }
    }

    private fun inline(vararg files: Attachment) {
        show(chat.copy(messages = listOf(message.copy(attachments = files.toList()))))
    }

    private fun button(label: String) = ui.onNodeWithContentDescription(label)

    @Test fun voiceDurationIsReplacedByPlayerDurationAndSeekingReportsActualPosition() {
        runBlocking { `when`(model.audioFile(voice)).thenReturn(source) }
        inline(voice)
        ui.onNodeWithText("1:05").assertExists()
        ui.onNodeWithText(voice.name).assertDoesNotExist()
        button("Playback position").assertDoesNotExist()
        button("Play Voice message").performClick()
        button("Cancel loading Voice message").assertExists()
        ui.runOnIdle { players.single().invokePreparedListener() }
        button("Pause Voice message").performClick()
        val progress = button("Playback position")
        progress.performSemanticsAction(SemanticsActions.SetProgress) { assertTrue(it(0.75f)) }
        ui.onNodeWithText("1:30").assertExists()
        assertEquals(0.75f, progress.fetchSemanticsNode().config[SemanticsProperties.ProgressBarRangeInfo].current, 0.001f)
        // Unlike SetProgress, the center of the touch target is only an approximate midpoint.
        progress.performTouchInput { click(center) }
        assertEquals(0.5f, progress.fetchSemanticsNode().config[SemanticsProperties.ProgressBarRangeInfo].current, 0.03f)
        ui.runOnIdle { players.single().invokeCompletionListener() }
        ui.onNodeWithText("2:00").assertExists()
        button("Play Voice message").assertExists()
    }

    @Test fun openingMediaWhileAudioLoadsReleasesItAndAllowsAnotherAttempt() {
        runBlocking { `when`(model.audioFile(audio)).thenReturn(source) }
        inline(audio)
        ui.onNodeWithText(audio.name).assertExists()
        ui.onNodeWithText("–:––").assertExists()
        button("Play music.ogg").performClick()
        button("Cancel loading music.ogg").assertExists()
        ui.runOnIdle { state.value = state.value.copy(media = MediaFile(photo)) }
        button("Play music.ogg").assertExists()
        assertEquals(State.END, players.single().state)
        ui.runOnIdle { state.value = state.value.copy(media = null) }
        button("Play music.ogg").performClick()
        button("Cancel loading music.ogg").performClick()
        ui.waitForIdle()
        assertEquals(2, players.size)
        assertTrue(players.all { it.state == State.END })
        button("Retry music.ogg").assertDoesNotExist()
    }

    @Test fun failedDownloadOffersRetryWithoutChangingOtherAudioRows() {
        runBlocking { `when`(model.audioFile(audio)).thenAnswer { throw IOException("offline") }.thenReturn(source) }
        inline(audio, voice)
        button("Play music.ogg").performClick()
        ui.onNodeWithText("Couldn’t play audio").assertExists()
        button("Play Voice message").assertExists()
        button("Retry music.ogg").performClick()
        ui.onNodeWithText("Couldn’t play audio").assertDoesNotExist()
        ui.runOnIdle { players.single().invokePreparedListener() }
        button("Pause music.ogg").assertExists()
        button("Play Voice message").assertExists()
        runBlocking { verify(model, times(2)).audioFile(audio) }
    }

    @Test fun selectingAnotherClipStopsPreviousPlaybackAndRemovesItsSeekBar() {
        runBlocking {
            `when`(model.audioFile(audio)).thenReturn(source)
            `when`(model.audioFile(voice)).thenReturn(source)
        }
        inline(audio, voice)
        button("Play music.ogg").performClick()
        ui.runOnIdle { players.single().invokePreparedListener() }
        button("Playback position").assertExists()
        button("Play Voice message").performClick()
        button("Playback position").assertDoesNotExist()
        assertEquals(State.END, players.first().state)
        button("Cancel loading Voice message").assertExists()
        button("Play music.ogg").assertExists()
    }

    @Test fun voiceDraftCanBePreviewedButCannotBeRemovedDuringSend() {
        val staged = StagedFile(source, voice.name, voice.type, "", recordedVoice = true)
        val ready = chat.copy(draft = Draft(files = listOf(staged)))
        show(ready)
        ui.onNodeWithText("Play").assertIsNotEnabled()
        ui.runOnIdle { players.single().invokePreparedListener() }
        ui.onNodeWithText("Play").performClick()
        ui.onNodeWithText("Pause").performClick()
        assertEquals(State.PAUSED, players.single().state)
        ui.runOnIdle { state.value = ready.copy(sending = setOf("thread")) }
        button("Remove voice message").assertIsNotEnabled()
        ui.runOnIdle { state.value = ready }
        button("Remove voice message").performClick()
        verify(model).remove(staged)
        ui.runOnIdle { state.value = chat }
        button("Remove voice message").assertDoesNotExist()
        assertEquals(State.END, players.single().state)
    }

    @Test fun downloadedDocumentUsesFallbackMimeAndOnlySavesAfterDestinationIsChosen() {
        inline(document)
        val download = button("Download notes.dat")
        download.performClick()
        ui.waitForIdle()
        val request = launches.single()
        assertEquals(Intent.ACTION_CREATE_DOCUMENT, request.action)
        assertEquals("application/octet-stream", request.type)
        assertEquals(document.name, request.getStringExtra(Intent.EXTRA_TITLE))
        verify(model, never()).saveAttachment(eq(document) ?: document, any(Uri::class.java) ?: Uri.EMPTY)
        val uri = Uri.parse("content://test/files/notes")
        destination = uri
        download.performClick()
        ui.waitForIdle()
        verify(model).saveAttachment(document, uri)
        verify(model, never()).open(document)
    }

    @Test fun unsupportedDocumentOpensWithoutTriggeringSaveAs() {
        inline(document)
        ui.onNodeWithText(document.name).performClick()
        verify(model).open(document)
        assertTrue(launches.isEmpty())
    }

    @Test fun videoWithoutThumbnailStillSupportsPlaybackAndMessageOptions() {
        inline(video)
        button("Play sample.mp4").performClick()
        verify(model).open(video)
        button("Play sample.mp4").performTouchInput { longClick() }
        ui.onNodeWithText("Reply").performClick()
        verify(model).reply(message.copy(attachments = listOf(video)))
        verify(model).open(video)
    }

    @Test fun missingPhotoPreviewIsStillAnOpenableAttachment() {
        inline(photo)
        button("Photo attachment").performClick()
        verify(model).open(photo)
    }

    @Test fun replyToDeletedOriginalDoesNotExposeMediaButKeepsJumpTarget() {
        val deleted = message.copy(deleted = true, attachments = listOf(photo))
        val reply = message.copy(id = "reply", body = "ok", replyId = deleted.id)
        show(chat.copy(messages = listOf(deleted, reply)))
        button("Photo reply preview").assertDoesNotExist()
        ui.onNodeWithText("Original message").performClick()
        verify(model).jump(deleted.id)
        runBlocking { verify(model, never()).sharedAttachments(deleted.id) }
    }

    @Test fun unloadedOriginalRechecksMediaAfterAttachmentRevision() {
        val reply = message.copy(replyId = "older", body = "ok")
        runBlocking { `when`(model.sharedAttachments("older")).thenReturn(listOf(document, photo), listOf(video)) }
        show(chat.copy(messages = listOf(reply)))
        button("Photo reply preview").assertExists()
        ui.runOnIdle { revision.value++ }
        button("Video reply preview").assertExists()
        button("Photo reply preview").assertDoesNotExist()
        ui.onNodeWithText("Video").performClick()
        verify(model).jump("older")
    }

    @Test fun composerReplyShowsSendersNameAndMediaWhenThereIsNoMessageBody() {
        val quote = message.copy(attachments = listOf(document, video))
        show(chat.copy(draft = Draft(quote = quote)))
        ui.onNodeWithText("Replying to Lee").assertExists()
        button("Video reply preview").assertExists()
        ui.onNodeWithText("Video").assertExists()
        button("Cancel reply or edit").performClick()
        verify(model).reply(null)
        verify(model, never()).cancelEdit()
    }

    @Test fun missingPhotoDraftKeepsPlaceholderAndLocksRemovalDuringSend() {
        val file = File(temp.root, "gone.png")
        assertFalse(file.exists())
        val staged = StagedFile(file, photo.name, photo.type, "")
        val ready = chat.copy(draft = Draft(files = listOf(staged)))
        show(ready.copy(sending = setOf("thread")))
        button("Photo attachment").assertIsDisplayed()
        button("Remove photo").assertIsNotEnabled()
        ui.runOnIdle { state.value = ready }
        button("Remove photo").performClick()
        verify(model).remove(staged)
    }

    @Test fun deniedMicrophoneRequestLeavesComposerAvailableWithoutRecordingOrSending() {
        show(chat)
        button("Record voice message").performClick()
        ui.waitForIdle()
        verify(model).microphonePermissionDenied()
        runBlocking {
            verify(model, never()).recordVoice(
                any<kotlinx.coroutines.Deferred<Boolean>>() ?: kotlinx.coroutines.CompletableDeferred(false),
                any<() -> Unit>() ?: {}
            )
        }
        button("Record voice message").assertIsEnabled()
        button("Stop recording").assertDoesNotExist()
        verify(model, never()).send()
        assertTrue(players.isEmpty())
    }

    @Test fun photoAndVideoWithThumbnailsOpenTheirOwnAttachment() {
        val image = Bitmap.createBitmap(320, 100, Bitmap.Config.ARGB_8888)
        runBlocking {
            `when`(model.attachmentPreview(eq(photo) ?: photo, anyInt())).thenReturn(image)
            `when`(model.attachmentPreview(eq(video) ?: video, anyInt())).thenReturn(image)
        }
        inline(photo, video)
        button(photo.name).performClick()
        verify(model).open(photo)
        button("Preview of sample.mp4").performClick()
        verify(model).open(video)
    }

    @Test fun originalMessageMediaWinsOverCachedAttachmentsAndExplicitQuoteWinsOverLabel() {
        val original = message.copy(attachments = listOf(video))
        val reply = message.copy(id = "reply", body = "ok", replyId = original.id, quote = "Watch this")
        val image = Bitmap.createBitmap(100, 100, Bitmap.Config.ARGB_8888)
        runBlocking { `when`(model.attachmentPreview(eq(video) ?: video, anyInt())).thenReturn(image) }
        show(chat.copy(messages = listOf(original, reply)))
        button("Video reply preview").assertExists()
        ui.onNodeWithText("Watch this").performClick()
        verify(model).jump(original.id)
        runBlocking { verify(model, never()).sharedAttachments(original.id) }
    }

    @Test fun multiAttachmentDraftKeepsTextAndRemovesOnlySelectedFile() {
        val staged = StagedFile(source, document.name, document.type, "")
        val other = staged.copy(file = File("other"), name = "other.txt")
        show(chat.copy(draft = Draft(text = "draft", files = listOf(staged, other))))
        ui.onNodeWithText(document.name).performClick()
        verify(model).remove(staged)
        verify(model, never()).remove(other)
        verify(model, never()).send()
        ui.onNodeWithText("draft").assertExists()
    }
}
