package dev.flint

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.*
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w400dp-h800dp")
class ChatPagesTest {
    @get:Rule val ui = composeScreenRule()
    private val model = mock(FlintModel::class.java)
    private val sam = Person("id1", "sam", "Sam", "", "")
    private val lee = Person("id2", "lee", "Lee", "", "")
    private val ray = Person("id3", "ray", "Ray", "", "")

    private fun show(content: @Composable () -> Unit) {
        ui.setContent {
            CompositionLocalProvider(LocalFlintModel provides model) {
                MaterialTheme { content() }
            }
        }
    }

    @Test fun incomingRequestsKeepDistinctAcceptAndDeclineTargets() {
        val first = FriendRequest("one", sam)
        val second = FriendRequest("two", lee)
        show { AddFriendScreen(FlintState(requests = listOf(first, second)), model) }
        ui.onNodeWithContentDescription("Accept request from Sam").performClick()
        ui.onNodeWithContentDescription("Decline request from Lee").performClick()
        verify(model).respondToFriend(first, true)
        verify(model).respondToFriend(second, false)
        verify(model).refreshFriends(false)
    }

    @Test fun onlyUnknownPeopleOfferAnInvitation() {
        val state = FlintState(contacts = listOf(sam), friends = listOf(sam, lee, ray), pendingFriends = setOf(lee.id))
        show { AddFriendScreen(state, model) }
        ui.onNodeWithText("Friends").assertExists()
        ui.onNodeWithText("Requested").assertExists()
        ui.onNodeWithText("Add").performClick()
        verify(model).addFriend(ray)
        verify(model, never()).addFriend(sam)
        verify(model, never()).addFriend(lee)
    }

    @Test fun friendQueryTrimsTheEmptyStateAndCapsTheLookupLength() {
        show { AddFriendScreen(FlintState(), model) }
        ui.onNodeWithText("Search for a friend by their Flint username.").assertExists()
        val field = ui.onNode(hasSetTextAction())
        field.performTextInput("s")
        ui.onNodeWithText("Enter at least two characters.").assertExists()
        field.performTextReplacement("  ghost  ")
        ui.onNodeWithText("No people found for \u201cghost\u201d.").assertExists()
        field.performTextReplacement("a".repeat(75))
        ui.waitForIdle()
        verify(model).findPeople("a".repeat(64))
    }

    @Test fun searchResultWithUnknownDateAndEmptyBodyJumpsToTheIntendedMessage() {
        val hits = listOf(SearchHit("one", "other", ""), SearchHit("two", "", "", listOf("plan.txt")))
        show { MessageSearchScreen(FlintState(search = hits, searchCursor = "next"), model) }
        ui.onNodeWithText("Date unavailable").assertExists()
        ui.onNodeWithText("Load more").performClick()
        verify(model).search("", media = false, more = true)
        ui.onNodeWithText("plan.txt").performClick()
        val order = inOrder(model)
        order.verify(model).page(Page.Chats)
        order.verify(model).jump("two")
    }

    @Test fun messageLookupHasItsOwnLengthLimitAndEmptyResultFeedback() {
        show { MessageSearchScreen(FlintState(), model) }
        ui.onNodeWithText("Enter at least two characters to find a message.").assertExists()
        ui.onNode(hasSetTextAction()).performTextInput("z".repeat(205))
        ui.onNodeWithText("No matching messages.").assertExists()
        verify(model).search("z".repeat(200), media = false, more = false)
        ui.onNodeWithText("Load more").assertDoesNotExist()
    }

    @Test fun missingAttachmentDetailsKeepTileAndJumpBackToTheOriginalMessage() {
        `when`(model.attachmentChanges).thenReturn(MutableStateFlow(0L))
        val hit = SearchHit("target", "", "", listOf("notes.pdf"), attachmentCount = 2)
        show { SharedMediaScreen(FlintState(search = listOf(hit)), model) }
        ui.onAllNodesWithTag("shared-media-tile").assertCountEquals(2)
        ui.onNodeWithText("notes.pdf").assertExists()
        ui.waitForIdle()
        runBlocking { verify(model, atLeastOnce()).sharedAttachments("target") }
        ui.onNodeWithText("Attachment").performClick()
        verify(model).search("", media = true, more = false)
        verify(model).page(Page.Chats)
        verify(model).jump("target")
    }

    @Test fun meetingLinkNoticeCanBeDismissedWithoutStartingACall() {
        var starts = 0
        show { HomeScreen(FlintState(), model, { starts++ }, false) { error("unexpected fullscreen") } }
        ui.onNodeWithText("Join with a link").performClick()
        ui.onNodeWithText("Joining meetings is not available yet.").assertExists()
        ui.onNodeWithText("Close").performClick()
        ui.onNodeWithText("Joining meetings is not available yet.").assertDoesNotExist()
        ui.runOnIdle { assertEquals(0, starts) }
        ui.onNodeWithText("Start").performClick()
        ui.runOnIdle { assertEquals(1, starts) }
    }

    @Test fun callSearchFiltersByNameAndPassesOnlyTheSelectedConversation() {
        val target = Conversation("target", lee)
        val state = FlintState(conversations = listOf(Conversation("other", sam), target))
        val calls = mutableListOf<Conversation>()
        show { CallPicker(state, { error("unexpected close") }) { calls.add(it) } }
        ui.onNodeWithText("Choose a friend").assertIsNotEnabled()
        val field = ui.onNode(hasSetTextAction())
        field.performTextInput("nobody")
        ui.onNodeWithText("No friends match your search.").assertExists()
        field.performTextReplacement("  LEe  ")
        ui.onNodeWithText("Sam").assertDoesNotExist()
        ui.onNodeWithText("Lee").performClick()
        ui.runOnIdle { assertTrue(calls.isEmpty()) }
        ui.onNodeWithText("Call Lee").performClick()
        ui.runOnIdle { assertEquals(listOf(target), calls) }
    }

    @Test fun removingSelectedConversationDisablesTheOutgoingCall() {
        val conversations = mutableStateOf(listOf(Conversation("id", sam)))
        var closed = false
        show {
            CallPicker(FlintState(conversations = conversations.value), { closed = true }) {
                error("unexpected call")
            }
        }
        ui.onNodeWithText("Sam").performClick()
        ui.onNodeWithText("Call Sam").assertIsEnabled()
        ui.runOnIdle { conversations.value = emptyList() }
        ui.onNodeWithText("Choose a friend").assertIsNotEnabled()
        ui.onNodeWithText("Add a friend in Chats to start a call.").assertExists()
        ui.onNodeWithContentDescription("Close call picker").performClick()
        ui.runOnIdle { assertTrue(closed) }
    }
}
