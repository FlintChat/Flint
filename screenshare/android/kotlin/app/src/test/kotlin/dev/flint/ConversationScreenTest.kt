package dev.flint

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.*
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w400dp-h800dp")
class ConversationScreenTest {
    @get:Rule val ui = composeScreenRule()
    private val model = mock(FlintModel::class.java)
    private val sam = Person("sam", "sam", "Sam", "", "")
    private val lee = Person("lee", "lee", "Lee", "", "")
    private val chat = FlintState(user = sam, active = Conversation("thread", lee), page = Page.Chats)
    private val message = ChatMessage("id", lee.id, "Can we talk?", "2027-01-01T10:00:00Z",
        false, "", "", emptyList(), emptyList(), false)

    private fun show(initial: FlintState) {
        `when`(model.state).thenReturn(MutableStateFlow(initial))
        ui.setContent {
            CompositionLocalProvider(LocalFlintModel provides model) {
                MaterialTheme { ChatScreen(initial, model) }
            }
        }
    }

    @Test fun noContactsOffersAnInvitationInsteadOfAnUnboundComposer() {
        show(FlintState())
        ui.onNodeWithText("No conversations yet").assertExists()
        ui.onNode(hasSetTextAction()).assertDoesNotExist()
        ui.onNodeWithText("Add a friend").performClick()
        verify(model).page(Page.AddFriend)
    }

    @Test fun loadFailureKeepsRetrySeparateFromAnEmptyConversation() {
        show(chat.copy(historyError = true))
        ui.onNodeWithText("Could not load messages.").assertExists()
        ui.onNodeWithText("Say hello to Lee").assertDoesNotExist()
        ui.onNodeWithText("Retry").performClick()
        verify(model).retryHistory()
        verify(model, never()).send()
    }

    @Test fun composerAcceptsTheLimitAndRejectsAnOversizedReplacement() {
        show(chat)
        ui.onNodeWithText("Say hello to Lee").assertExists()
        val field = ui.onNode(hasSetTextAction())
        field.performTextReplacement("x".repeat(4_000))
        field.performTextReplacement("y".repeat(4_001))
        verify(model).type("x".repeat(4_000))
        verify(model, never()).type("y".repeat(4_001))
    }

    @Test fun pendingSendInThisThreadBlocksKeyboardResubmissionAndAttachments() {
        show(chat.copy(draft = Draft(text = "draft"), sending = setOf("thread")))
        ui.onNodeWithContentDescription("Send message").assertDoesNotExist()
        ui.onNodeWithContentDescription("Record voice message").assertIsNotEnabled()
        ui.onNodeWithContentDescription("Attach files").assertIsNotEnabled()
        ui.onNode(hasSetTextAction()).performImeAction()
        verify(model, never()).send()
    }

    @Test fun editingPreservesOtherThreadSendsAndKeepsAttachmentsDisabled() {
        show(chat.copy(draft = Draft(text = "fixed", editing = "id"), sending = setOf("other")))
        ui.onNodeWithText("Editing message").assertExists()
        ui.onNodeWithContentDescription("Attach files").assertIsNotEnabled()
        ui.onNodeWithContentDescription("Save message").performClick()
        verify(model).send()
    }

    @Test fun searchJumpAcknowledgesTheRenderedMessageAndKeepsReplyContext() {
        val initial = chat.copy(messages = listOf(message), peerTyping = true,
            draft = Draft(text = "yes", quote = message))
        val current = mutableStateOf(initial)
        `when`(model.state).thenReturn(MutableStateFlow(initial))
        ui.setContent {
            CompositionLocalProvider(LocalFlintModel provides model) {
                MaterialTheme { ChatScreen(current.value, model) }
            }
        }
        // Open the conversation before issuing a search result jump.
        ui.onNodeWithTag("chat-message-list").assertExists()
        verify(model, never()).finishJump(anyString())
        ui.runOnIdle { current.value = initial.copy(searchTarget = message.id) }
        ui.onNodeWithText("Replying to Lee").assertExists()
        ui.onNodeWithText("Lee is typing\u2026").assertExists()
        ui.onNodeWithContentDescription("Send message").performClick()
        verify(model).finishJump(message.id)
        verify(model).send()
    }

    @Test fun openingAChatAtASearchHitPrioritizesThatMessageOverTheNewest() {
        val history = listOf(message) + (1..24).map {
            message.copy(id = "newer-$it", body = "Later message $it")
        }
        show(chat.copy(messages = history, searchTarget = message.id))
        ui.onNodeWithText(message.body).assertIsDisplayed()
        verify(model).finishJump(message.id)
    }

    @Test fun delayedSearchHitIsNotAcknowledgedBeforeOlderHistoryArrives() {
        val history = (1..24).map { message.copy(id = "newer-$it", body = "Later message $it") }
        val state = chat.copy(messages = history, searchTarget = message.id)
        val current = mutableStateOf(state)
        `when`(model.state).thenReturn(MutableStateFlow(state))
        ui.setContent {
            CompositionLocalProvider(LocalFlintModel provides model) {
                MaterialTheme { ChatScreen(current.value, model) }
            }
        }
        ui.onNodeWithText("Later message 24").assertIsDisplayed()
        verify(model, never()).finishJump(anyString())
        ui.runOnIdle { current.value = state.copy(messages = listOf(message) + history) }
        ui.onNodeWithText(message.body).assertIsDisplayed()
        verify(model).finishJump(message.id)
    }

    @Test fun attachmentChooserOffersBothTypesWithoutStartingAnUpload() {
        show(chat)
        ui.onNodeWithContentDescription("Attach files").performClick()
        ui.onNodeWithText("Photo or video").assertExists()
        ui.onNodeWithText("Other file").assertExists()
        verify(model, never()).stage(anyList())
        verify(model, never()).send()
    }
}
