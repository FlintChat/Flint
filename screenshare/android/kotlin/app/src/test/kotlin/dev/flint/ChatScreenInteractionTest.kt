package dev.flint

import android.Manifest.permission.RECORD_AUDIO
import android.app.Activity
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.*
import androidx.core.app.ActivityOptionsCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlin.coroutines.Continuation
import kotlin.coroutines.intrinsics.COROUTINE_SUSPENDED
import kotlin.coroutines.resume
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w400dp-h800dp")
class ChatScreenInteractionTest {
    @get:Rule val ui = composeScreenRule()
    private val model = mock(FlintModel::class.java)
    private val me = Person("me", "sam", "Sam", "online", "")
    private val peer = Person("peer", "lee", "Lee", "away", "")
    private val chat = FlintState(user = me, active = Conversation("thread", peer), page = Page.Chats)
    private val state = MutableStateFlow(chat)

    private val message = ChatMessage("id", peer.id, "Can we talk?", "2027-01-01T10:00:00Z",
        false, "", "", emptyList(), emptyList(), false)
    private val owner = object : LifecycleOwner {
        override val lifecycle = LifecycleRegistry(this)
    }
    private val launches = mutableListOf<Intent>()
    private var selectedFile: Uri? = null
    private val registry = object : ActivityResultRegistryOwner {
        override val activityResultRegistry = object : ActivityResultRegistry() {
            override fun <I, O> onLaunch(
                requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?
            ) {
                launches += contract.createIntent(RuntimeEnvironment.getApplication(), input)
                val file = selectedFile
                if (file == null) dispatchResult(requestCode, Activity.RESULT_CANCELED, null)
                else dispatchResult(requestCode, Activity.RESULT_OK, Intent().setData(file))
            }
        }
    }

    private fun show(initial: FlintState = chat) {
        state.value = initial
        `when`(model.state).thenReturn(state)
        ui.runOnIdle { owner.lifecycle.currentState = Lifecycle.State.RESUMED }
        ui.setContent {
            CompositionLocalProvider(LocalFlintModel provides model,
                LocalActivityResultRegistryOwner provides registry, LocalLifecycleOwner provides owner) {
                MaterialTheme { ChatScreen(state.collectAsState().value, model) }
            }
        }
    }

    private fun button(label: String) = ui.onNodeWithContentDescription(label)

    // Keep the real recording bar and Deferred contract, without opening audio devices.
    private class Recording {
        lateinit var finish: CompletableDeferred<Boolean>
        lateinit var started: () -> Unit
    }

    private fun startRecording(): Recording {
        val recording = Recording()
        shadowOf(RuntimeEnvironment.getApplication()).grantPermissions(RECORD_AUDIO)
        runBlocking {
            doAnswer {
                recording.finish = it.getArgument(0)
                recording.started = it.getArgument(1)
                @Suppress("UNCHECKED_CAST")
                val continuation = it.rawArguments.last() as Continuation<Unit>
                recording.finish.invokeOnCompletion { continuation.resume(Unit) }
                COROUTINE_SUSPENDED
            }.`when`(model).recordVoice(any() ?: CompletableDeferred(), any() ?: {})
        }
        show()
        button("Record voice message").performClick()
        ui.onNodeWithText("Starting microphone…").assertIsDisplayed()
        button("Stop recording").assertIsNotEnabled()
        return recording
    }

    @Test fun stoppingRequiresStartedCallbackAndReturnsToTheComposerWithoutSending() {
        val recording = startRecording()
        assertFalse(recording.finish.isCompleted)
        ui.runOnIdle { recording.started() }
        ui.onNodeWithText("Recording ", substring = true).assertIsDisplayed()
        button("Stop recording").assertIsEnabled().performClick()
        button("Record voice message").assertIsDisplayed()
        assertTrue(recording.finish.isCompleted)
        assertTrue(runBlocking { recording.finish.await() })
        verify(model, never()).send()
    }

    @Test fun discardingBeforeStartupRejectsTheRecordingAndPreservesAnEmptyComposer() {
        val recording = startRecording()
        button("Discard recording").performClick()
        button("Record voice message").assertIsEnabled()
        assertTrue(recording.finish.isCompleted)
        assertFalse(runBlocking { recording.finish.await() })
        verify(model, never()).send()
    }

    @Test fun pausingTheActivityCancelsAnInProgressRecording() {
        val recording = startRecording()
        ui.runOnIdle { recording.started() }
        button("Stop recording").assertIsEnabled()
        ui.runOnIdle { owner.lifecycle.currentState = Lifecycle.State.STARTED }
        ui.waitForIdle()
        assertTrue(recording.finish.isCompleted)
        assertFalse(runBlocking { recording.finish.await() })
        ui.runOnIdle { owner.lifecycle.currentState = Lifecycle.State.RESUMED }
        button("Record voice message").assertIsEnabled()
        verify(model, never()).send()
    }

    @Test fun changingCallStateRetiresAHeldVoiceRecording() {
        val recording = startRecording()
        ui.runOnIdle { recording.started() }
        button("Stop recording").assertIsEnabled()
        ui.runOnIdle { state.value = chat.copy(muted = !chat.muted) }
        ui.waitForIdle()
        assertTrue(recording.finish.isCompleted)
        assertFalse(runBlocking { recording.finish.await() })
        button("Stop recording").assertDoesNotExist()
        verify(model, never()).send()
    }

    @Test fun photoPickerRequestsOnlyMediaAndStagesTheChosenUriWithoutSending() {
        val file = Uri.parse("content://owned-picker/item/41")
        selectedFile = file
        show()
        button("Attach files").performClick()
        ui.onNodeWithText("Photo or video").performClick()
        ui.waitForIdle()
        val picker = launches.single()
        assertEquals(Intent.ACTION_OPEN_DOCUMENT, picker.action)
        assertTrue(picker.getBooleanExtra(Intent.EXTRA_ALLOW_MULTIPLE, false))
        assertEquals(listOf("image/*", "video/*"), picker.getStringArrayExtra(Intent.EXTRA_MIME_TYPES)?.toList())
        verify(model).stage(listOf(file))
        verify(model, never()).send()
        ui.onNodeWithText("Other file").assertDoesNotExist()
    }

    @Test fun cancellingTheDocumentPickerReturnsAnEmptySelectionWithoutSending() {
        show()
        button("Attach files").performClick()
        ui.onNodeWithText("Other file").performClick()
        ui.waitForIdle()
        val picker = launches.single()
        assertEquals(Intent.ACTION_OPEN_DOCUMENT, picker.action)
        assertEquals(listOf("*/*"), picker.getStringArrayExtra(Intent.EXTRA_MIME_TYPES)?.toList())
        verify(model).stage(emptyList())
        verify(model, never()).send()
        button("Attach files").assertIsEnabled()
    }

    @Test fun earlierHistoryButtonIsDisabledDuringTheRequestAndRetiredAtEndOfHistory() {
        val initial = chat.copy(messages = listOf(message), older = "cursor")
        show(initial)
        ui.onNodeWithText("Load earlier messages").assertIsEnabled().performClick()
        verify(model).older()
        ui.runOnIdle { state.value = initial.copy(loadingHistory = true) }
        ui.onNodeWithText("Loading…").assertIsNotEnabled()
        ui.runOnIdle { state.value = initial.copy(older = "") }
        ui.onNodeWithText("Loading…").assertDoesNotExist()
        ui.onNodeWithText("Load earlier messages").assertDoesNotExist()
        ui.onNodeWithText(message.body).assertIsDisplayed()
        verify(model, times(1)).older()
    }

    @Test fun horizontalDragRepliesToTheOriginalOnlyAfterCrossingTheThresholdInEitherDirection() {
        show(chat.copy(messages = listOf(message)))
        fun drag(distance: Float) {
            ui.onNodeWithText(message.body).performTouchInput {
                swipe(center, center + Offset(distance * density, 0f), durationMillis = 300)
            }
            ui.waitForIdle()
        }
        drag(22f)
        verify(model, never()).reply(message)
        drag(-66f)
        verify(model).reply(message)
        drag(66f)
        verify(model, times(2)).reply(message)
        verify(model, never()).send()
    }
}
