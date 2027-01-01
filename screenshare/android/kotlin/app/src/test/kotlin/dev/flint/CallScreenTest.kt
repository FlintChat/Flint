package dev.flint

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class CallScreenTest {
    @get:Rule val ui = composeScreenRule()
    private val model = mock(FlintModel::class.java)
    private val me = Person("me", "sam", "Sam", "online", "")
    private val lee = Conversation("thread", Person("peer", "lee", "Lee", "online", ""))
    private val invite = CallInvite("call", lee.id, lee.person.id, "ringing")
    private val dialing = FlintState(user = me, restoring = false, conversations = listOf(lee), call = invite)
    private val connected = dialing.copy(connected = true, callStatus = "Connected", call = invite.copy(state = "active"))
    private val state = MutableStateFlow(dialing)

    private fun show(initial: FlintState) {
        state.value = initial
        `when`(model.state).thenReturn(state)
        `when`(model.rememberedIdentifier).thenReturn(me.name)
        ui.setContent { FlintApp(model) {} }
    }

    private fun emit(next: FlintState) = ui.runOnIdle { state.value = next }

    private fun control(description: String) = ui.onNodeWithContentDescription(description)

    @Test fun answeredInvitationDisablesCaptureUntilConnectedAndAllowsHangingUp() {
        show(dialing.copy(call = null, incoming = invite))
        ui.onNodeWithText("Answer").performClick()
        verify(model).answer(true)
        emit(dialing)
        ui.onNodeWithText("Answer").assertDoesNotExist()
        ui.onNodeWithText("Lee").assertIsDisplayed()
        ui.onNodeWithText("Calling…").assertIsDisplayed()
        control("Fullscreen").assertDoesNotExist()
        control("Unmute microphone").assertIsNotEnabled()
        control("Turn camera on").assertIsNotEnabled()
        control("Share screen").assertIsNotEnabled()
        control("End call").assertIsEnabled().performClick()
        verify(model).endCall()
    }

    @Test fun reconnectingWithoutAConversationShowsGenericTitleAndRevokesControls() {
        show(connected)
        control("Unmute microphone").assertIsEnabled()
        control("Fullscreen").assertExists()
        emit(dialing.copy(conversations = emptyList(), callStatus = "Reconnecting"))
        ui.onNodeWithText("Lee").assertDoesNotExist()
        ui.onNodeWithText("Call").assertIsDisplayed()
        ui.onNodeWithText("Reconnecting").assertIsDisplayed()
        control("Fullscreen").assertDoesNotExist()
        control("Unmute microphone").assertIsNotEnabled()
        control("Turn camera on").assertIsNotEnabled()
        control("Share screen").assertIsNotEnabled()
        verify(model, never()).endCall()
    }

    @Test fun cameraRejectionPreservesMutedStateAndOffersRetryWithoutSwitchCamera() {
        show(connected)
        control("Turn camera on").performClick()
        verify(model).toggleVideo(true)
        val rejection = "Allow camera access, then tap Camera again."
        emit(connected.copy(notice = rejection))
        ui.onNodeWithText(rejection).assertExists()
        control("Switch camera").assertDoesNotExist()
        control("Unmute microphone").assertIsEnabled()
        // The snackbar covers the controls until its dismissal animation completes.
        ui.mainClock.advanceTimeBy(6_000)
        ui.onNodeWithText(rejection).assertDoesNotExist()
        verify(model).clearNotice()
        control("Turn camera on").assertIsEnabled().performClick()
        verify(model, times(2)).toggleVideo(true)
        verify(model, never()).toggleMute()
        verify(model, never()).toggleVideo(false)
    }

    @Test fun liveCameraAndShareHaveIndependentControlsAndRestoreCallerAfterBothStop() {
        show(connected.copy(camera = true, sharing = true))
        ui.onNodeWithText("Lee").assertDoesNotExist()
        control("Switch camera").performClick()
        verify(model).switchCamera()
        control("Turn camera off").performClick()
        verify(model).toggleVideo(true)
        emit(connected.copy(sharing = true))
        control("Switch camera").assertDoesNotExist()
        ui.onNodeWithText("Lee").assertDoesNotExist()
        control("Stop sharing screen").performClick()
        verify(model).toggleVideo(false)
        emit(connected)
        ui.onNodeWithText("Lee").assertIsDisplayed()
        control("Share screen").assertIsEnabled()
    }

    @Test fun fullscreenHidesNavigationUntilExitOrCallDisposal() {
        show(connected)
        control("Open navigation").assertIsDisplayed()
        control("Fullscreen").performClick()
        control("Open navigation").assertDoesNotExist()
        ui.onNodeWithText("Connected").assertDoesNotExist()
        control("End call").assertIsEnabled()
        control("Exit fullscreen").performClick()
        control("Open navigation").assertIsDisplayed()
        ui.onNodeWithText("Connected").assertIsDisplayed()
        control("Fullscreen").performClick()
        emit(connected.copy(call = null, connected = false))
        ui.onNodeWithText("Start").assertIsDisplayed()
        control("Open navigation").assertIsDisplayed()
        control("Exit fullscreen").assertDoesNotExist()
    }

    @Test fun microphoneLabelWaitsForStateConfirmationAndOutputSliderDoesNotAffectInput() {
        show(connected.copy(volume = 42f))
        control("Unmute microphone").performClick()
        control("Unmute microphone").assertExists()
        verify(model).toggleMute()
        emit(connected.copy(muted = false, volume = 42f))
        control("Mute microphone").performClick()
        verify(model, times(2)).toggleMute()
        control("Audio volume controls").performClick()
        ui.onNodeWithText("42%").assertExists()
        ui.onNode(SemanticsMatcher.keyIsDefined(SemanticsActions.SetProgress))
            .performSemanticsAction(SemanticsActions.SetProgress) { it(25f) }
        verify(model).setVolume(25f, false)
        verify(model, never()).setVolume(anyFloat(), eq(true))
        control("Audio volume controls").performClick()
        ui.onNodeWithText("Output volume").assertDoesNotExist()
    }
}
