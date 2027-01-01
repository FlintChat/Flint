package dev.flint

import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.ui.test.*
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class FlintNavigationTest {
    @get:Rule val ui = composeScreenRule()
    private val model = mock(FlintModel::class.java)
    private val sam = Person("id1", "sam", "Sam", "online", "")
    private val lee = Person("id2", "lee", "Lee", "", "")
    private val peer = Conversation("thread", lee)
    private val signed = FlintState(user = sam, restoring = false, conversations = listOf(peer))
    private val state = MutableStateFlow(signed)
    private val share = IncomingShare("owned note", emptyList(), "text/plain")
    private val invite = CallInvite("call", peer.id, lee.id, "ringing")
    private var edge = false
    private lateinit var back: OnBackPressedDispatcher

    private fun show(initial: FlintState = signed) {
        state.value = initial
        `when`(model.state).thenReturn(state)
        `when`(model.rememberedIdentifier).thenReturn("sam")
        ui.setContent {
            back = checkNotNull(LocalOnBackPressedDispatcherOwner.current).onBackPressedDispatcher
            FlintApp(model) { edge = it }
        }
    }

    private fun emit(next: FlintState) = ui.runOnIdle { state.value = next }

    private fun openDrawer() {
        ui.onNodeWithContentDescription("Open navigation").performClick()
        ui.onNodeWithTag("navigation-drawer").assertIsDisplayed()
        ui.runOnIdle { assertFalse(edge) }
    }

    @Test fun restoringDefersCredentialsAndSignedOutBackCancelsPendingShare() {
        val pending = FlintState(share = share)
        show(pending)
        ui.onNodeWithText("Log in").assertDoesNotExist()
        ui.onNodeWithText("Share to Flint").assertDoesNotExist()
        emit(pending.copy(restoring = false))
        ui.onNodeWithText("Sign in to choose who to share with.").assertIsDisplayed()
        ui.runOnIdle { back.onBackPressed() }
        verify(model).cancelShare()
        emit(signed)
        ui.onNodeWithText("Start").assertIsDisplayed()
        ui.runOnIdle { assertTrue(edge) }
        emit(FlintState(restoring = false))
        ui.onNodeWithText("Log in").assertExists()
        ui.runOnIdle { assertFalse(edge) }
    }

    @Test fun drawerHighlightsHomeAndClosesWhenSwitchingToChats() {
        show()
        openDrawer()
        ui.onNodeWithText("Home").assertIsSelected()
        ui.onNodeWithText("Chats").assertIsNotSelected().performClick()
        verify(model).page(Page.Chats)
        ui.onNodeWithTag("navigation-drawer").assertDoesNotExist()
        ui.runOnIdle { assertTrue(edge) }
    }

    @Test fun drawerPrefersCurrentContactToStaleConversationForSamePerson() {
        val renamed = lee.copy(name = "Renamed")
        show(signed.copy(contacts = listOf(renamed)))
        openDrawer()
        ui.onNodeWithText("Lee").assertDoesNotExist()
        ui.onNodeWithText("Renamed").performClick()
        verify(model).openConversation(renamed)
        ui.onNodeWithTag("navigation-drawer").assertDoesNotExist()
    }

    @Test fun backClosesDrawerBeforeLeavingProfile() {
        show(signed.copy(page = Page.Profile))
        openDrawer()
        ui.runOnIdle { back.onBackPressed() }
        ui.onNodeWithTag("navigation-drawer").assertDoesNotExist()
        verify(model, never()).page(Page.Home)
        ui.runOnIdle { back.onBackPressed() }
        verify(model).page(Page.Home)
    }

    @Test fun chatDetailRoutesBothToolbarAndSystemBackToChats() {
        show(signed.copy(page = Page.AddFriend))
        ui.onNodeWithContentDescription("Back to chats").performClick()
        verify(model).page(Page.Chats)
        ui.runOnIdle { back.onBackPressed() }
        verify(model, times(2)).page(Page.Chats)
        verify(model, never()).page(Page.Home)
    }

    @Test fun incomingKnownCallerCanBeAnsweredWithoutAnExpiry() {
        show(signed.copy(incoming = invite))
        ui.onNodeWithText("Lee").assertIsDisplayed()
        ui.onNodeWithText("Answer").performClick()
        verify(model).answer(true)
        verify(model, never()).expireInvitation(invite.id)
    }

    @Test fun missingConversationUsesAnonymousTitleAndSupportsDecline() {
        show(signed.copy(incoming = invite.copy(conversation = "unknown")))
        ui.onNodeWithText("Incoming call").assertIsDisplayed()
        ui.onNodeWithText("Decline").performClick()
        verify(model).answer(false)
    }

    @Test fun expiredReplacementExpiresOnlyItsOwnInvitation() {
        show(signed.copy(incoming = invite.copy(expiresAt = "invalid")))
        ui.onNodeWithText("Voice or video call").assertExists()
        emit(signed.copy(incoming = invite.copy(id = "new", expiresAt = "2000-01-01T00:00:00Z")))
        ui.waitForIdle()
        verify(model).expireInvitation("new")
        verify(model, never()).expireInvitation(invite.id)
    }

    @Test fun callPickerFiltersFriendsAndStartsOnlySelectedConversation() {
        show()
        ui.onNodeWithText("Start").performClick()
        ui.onNodeWithText("Choose a friend").assertIsNotEnabled()
        ui.onNode(hasSetTextAction()).performTextInput("nobody")
        ui.onNodeWithText("No friends match your search.").assertExists()
        ui.onNode(hasSetTextAction()).performTextReplacement(" LEe ")
        ui.onNodeWithText("Lee").performClick()
        ui.onNodeWithText("Call Lee").assertIsEnabled().performClick()
        verify(model).startCall(peer)
        ui.onNodeWithText("Start a call").assertDoesNotExist()
    }

    @Test fun removedConversationCannotBeCalledFromStaleSelection() {
        show()
        ui.onNodeWithText("Start").performClick()
        ui.onNodeWithText("Lee").performClick()
        ui.onNodeWithText("Call Lee").assertIsEnabled()
        emit(signed.copy(conversations = emptyList()))
        ui.onNodeWithText("Add a friend in Chats to start a call.").assertExists()
        ui.onNodeWithText("Choose a friend").assertIsNotEnabled()
        ui.onNodeWithContentDescription("Close call picker").performClick()
        ui.onNodeWithText("Start a call").assertDoesNotExist()
        verify(model, never()).startCall(peer)
    }

    @Test fun incomingShareReplacesCallPickerAndBlocksDuplicateSubmission() {
        show()
        ui.onNodeWithText("Start").performClick()
        ui.onNodeWithText("Start a call").assertExists()
        emit(signed.copy(share = share))
        ui.onNodeWithText("Start a call").assertDoesNotExist()
        ui.onNodeWithText("owned note").assertExists()
        ui.runOnIdle { assertFalse(edge) }
        ui.onNodeWithText("Lee").performClick()
        verify(model).shareWith(lee)
        emit(signed.copy(share = share, shareRecipient = lee.id))
        ui.onNodeWithText("Lee").assertIsNotEnabled()
        ui.onNodeWithContentDescription("Cancel share").performClick()
        verify(model).cancelShare()
        emit(signed)
        ui.onNodeWithText("Start a call").assertDoesNotExist()
        ui.runOnIdle { assertTrue(edge) }
    }

    @Test fun verticalGestureLeavesDrawerClosedAndHorizontalSwipesOpenAndCloseIt() {
        show()
        ui.onRoot().performTouchInput { swipeUp() }
        ui.onNodeWithTag("navigation-drawer").assertDoesNotExist()
        ui.onRoot().performTouchInput { swipeRight() }
        ui.onNodeWithTag("navigation-drawer").assertIsDisplayed()
        ui.runOnIdle { assertFalse(edge) }
        ui.onRoot().performTouchInput { swipeLeft() }
        ui.onNodeWithTag("navigation-drawer").assertDoesNotExist()
        ui.runOnIdle { assertTrue(edge) }
    }

    @Test fun chatActionsDisappearBehindDrawerAndReturnWhenScrimIsDismissed() {
        show(signed.copy(page = Page.Chats, active = peer))
        ui.onNodeWithContentDescription("Search messages").performClick()
        verify(model).page(Page.SearchMessages)
        openDrawer()
        ui.onNodeWithContentDescription("Search messages").assertDoesNotExist()
        ui.onNodeWithContentDescription("Shared media").assertDoesNotExist()
        ui.onNodeWithContentDescription("Dismiss navigation").performClick()
        ui.onNodeWithContentDescription("Shared media").performClick()
        verify(model).page(Page.SharedMedia)
    }

    @Test fun activeCallShortcutIsUnavailableWhileNavigatingAndReturnsToHome() {
        show(signed.copy(page = Page.Profile, call = invite.copy(state = "active")))
        ui.onNodeWithContentDescription("Return to call").assertExists()
        openDrawer()
        ui.onNodeWithContentDescription("Return to call").assertDoesNotExist()
        ui.onNodeWithContentDescription("Close navigation").performClick()
        ui.onNodeWithContentDescription("Return to call").performClick()
        verify(model).page(Page.Home)
    }

    @Test fun shareClosesDrawerAndDistinguishesOfflineFromEmptyAndFilteredContacts() {
        show()
        openDrawer()
        val sharing = signed.copy(share = share, conversations = emptyList())
        emit(sharing)
        ui.onNodeWithTag("navigation-drawer").assertDoesNotExist()
        ui.onNodeWithText("Waiting for your conversations…").assertExists()
        emit(sharing.copy(online = true))
        ui.onNodeWithText("Add a friend in Flint to share with them.").assertExists()
        emit(sharing.copy(online = true, contacts = listOf(lee)))
        ui.onNode(hasSetTextAction()).performTextInput("nobody")
        ui.onNodeWithText("No matching friends").assertExists()
        ui.onNode(hasSetTextAction()).performTextReplacement(" @LEe ")
        ui.onNodeWithText("Lee").performClick()
        verify(model).shareWith(lee)
    }
}
