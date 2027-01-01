package dev.flint

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.*
import java.time.Instant
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class MessageInteractionsTest {
    @get:Rule val ui = composeScreenRule()
    private val model = mock(FlintModel::class.java)
    private val user = Person("me", "sam", "Sam", "", "")
    private val peer = Person("p", "lee", "Lee", "", "")
    private val message = ChatMessage("m", peer.id, "Meeting notes", "2027-01-01T10:00:00Z",
        false, "", "", emptyList(), emptyList(), false)

    private fun display(item: ChatMessage) = mutableStateOf(FlintState(
        user = user, page = Page.Chats, active = Conversation("one", peer), messages = listOf(item)
    )).also { current ->
        `when`(model.state).thenReturn(MutableStateFlow(current.value))
        `when`(model.attachmentChanges).thenReturn(MutableStateFlow(0L))
        ui.setContent {
            CompositionLocalProvider(LocalFlintModel provides model) {
                MaterialTheme { ChatScreen(current.value, model) }
            }
        }
    }

    private fun options() {
        ui.onNodeWithText(message.body, substring = true).performTouchInput { longClick() }
        ui.onNodeWithText("Reply").assertExists()
    }

    @Test fun receivedMessageRequiresExplicitConfirmationForEveryone() {
        display(message)
        options()
        ui.onNodeWithText("Edit").assertDoesNotExist()
        ui.onNodeWithText("Delete").performClick()
        ui.onNodeWithText("Delete for everyone?").assertExists()
        ui.onNodeWithText("Cancel").performClick()
        verify(model, never()).delete(message)
        options()
        ui.onNodeWithText("Delete").performClick()
        ui.onNode(hasText("Delete") and hasAnyAncestor(isDialog())).performClick()
        verify(model).delete(message)
    }

    @Test fun ownPinnedMessageCanBeEditedOrUnpinnedWithoutDeletingIt() {
        val own = message.copy(author = user.id, pinned = true)
        display(own)
        options()
        ui.onNodeWithText("Unpin").performClick()
        verify(model).pin(own)
        options()
        ui.onNodeWithText("Edit").performClick()
        verify(model).edit(own)
        verify(model, never()).delete(own)
    }

    @Test fun replyPreservesTheExactOriginalWithItsAttachments() {
        val file = Attachment("id", "notes.pdf", "application/pdf", 30, "digest")
        val item = message.copy(attachments = listOf(file))
        display(item)
        options()
        ui.onNodeWithText("Reply").performClick()
        verify(model).reply(item)
        verify(model, never()).open(file)
    }

    @Test fun receiptsReplaceTheSentIndicatorAsThePeerCatchesUp() {
        val own = message.copy(author = user.id)
        val current = display(own)
        val marker = MessagePosition(Instant.parse(own.time), own.id)
        ui.onNodeWithContentDescription("Message sent").assertExists()
        ui.runOnIdle { current.value = current.value.copy(delivered = marker) }
        ui.onNodeWithContentDescription("Message delivered").assertExists()
        ui.onNodeWithContentDescription("Message sent").assertDoesNotExist()
        ui.runOnIdle { current.value = current.value.copy(peerRead = PeerRead(marker, null)) }
        ui.onNodeWithContentDescription("Read by Lee").assertExists()
        ui.onNodeWithContentDescription("Message delivered").assertDoesNotExist()
    }

    @Test fun filePhotoAndVideoTargetsOpenOnlyTheSelectedAttachment() {
        val pdf = Attachment("a", "agenda.pdf", "application/pdf", 47, "one")
        val image = Attachment("b", "photo.png", "image/png", 26, "two")
        val video = Attachment("c", "demo.mp4", "video/mp4", 90, "three")
        val current = display(message.copy(attachments = listOf(pdf)))
        ui.onNodeWithContentDescription("Download agenda.pdf").assertExists()
        ui.onNodeWithText("agenda.pdf").performClick()
        verify(model).open(pdf)
        ui.runOnIdle { current.value = current.value.copy(messages =
            listOf(message.copy(body = "", attachments = listOf(image)))) }
        ui.onNodeWithContentDescription("Photo attachment").performClick()
        verify(model).open(image)
        ui.runOnIdle { current.value = current.value.copy(messages =
            listOf(message.copy(body = "", attachments = listOf(video)))) }
        ui.onNodeWithContentDescription("Play demo.mp4").performClick()
        verify(model).open(video)
        val opened = mockingDetails(model).invocations.filter { it.method.name == "open" }
            .map { it.arguments.single() }
        assertEquals(listOf(pdf, image, video), opened)
    }

    @Test fun quotedMessageJumpUsesTheReferencedIdNotTheReply() {
        display(message.copy(replyId = "older", quote = "Previous post"))
        ui.onNodeWithText("Previous post").performClick()
        verify(model).jump("older")
        verify(model, never()).jump(message.id)
    }

    @Test fun groupedReactionsPreserveViewerSelectionAndToggleTheChosenEmoji() {
        val heart = "\u2764\ufe0f"
        val thumb = "\ud83d\udc4d"
        val item = message.copy(reactions = listOf(MessageReaction(heart, peer.id),
            MessageReaction(thumb, peer.id), MessageReaction(heart, user.id)))
        display(item)
        ui.onNodeWithContentDescription("$thumb, 1 reaction").assertIsNotSelected()
        ui.onNodeWithContentDescription("$heart, 2 reactions").assertIsSelected().performClick()
        verify(model).react(item, heart)
        verify(model, never()).react(item, thumb)
    }
}
