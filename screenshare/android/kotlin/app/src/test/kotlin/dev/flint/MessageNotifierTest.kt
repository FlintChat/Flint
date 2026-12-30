package dev.flint

import java.time.Instant
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MessageNotifierTest {
    private val now = Instant.parse("2026-12-30T00:00:00Z")

    private fun message(body: String = "", attachments: List<Attachment> = emptyList()) = ChatMessage(
        id = "m1", author = "u1", body = body, time = now.toString(), edited = false,
        replyId = "", quote = "", attachments = attachments, reactions = emptyList(), deleted = false,
    )

    private fun file(name: String, type: String) = Attachment("a", name, type, 1, "sha")

    @Test
    fun notificationPreviewNormalizesWhitespaceAndTruncatesByCodePoint() {
        assertEquals("hello world", message(""" hello
	world """).notificationPreview())
        val long = "a".repeat(241)
        assertEquals("a".repeat(240) + "…", message(long).notificationPreview())
        assertEquals("😀".repeat(240) + "…", message("😀".repeat(241)).notificationPreview())
    }

    @Test
    fun notificationPreviewUsesAttachmentKindsWhenBodyIsBlank() {
        assertEquals("New message", message().notificationPreview())
        assertEquals("2 attachments", message(attachments = listOf(file("a", ""), file("b", ""))).notificationPreview())
        assertEquals("Photo", message(attachments = listOf(file("a", "image/png"))).notificationPreview())
        assertEquals("Video", message(attachments = listOf(file("a", "video/mp4"))).notificationPreview())
        assertEquals("Voice message", message(attachments = listOf(Attachment("a", "voice.ogg", "audio/ogg", 1, "sha", voiceDurationMs = 100))).notificationPreview())
        assertEquals("Audio", message(attachments = listOf(file("a", "audio/mpeg"))).notificationPreview())
        assertEquals("Attachment", message(attachments = listOf(file("a", "application/octet-stream"))).notificationPreview())
    }

    @Test
    fun shouldNotifyOnlyForRecentMessagesFromAnotherConversationParticipant() {
        fun event(type: String = "message.created", conversation: String = "chat", actor: String = "other",
                  message: String = "m", occurred: String = "2026-12-29T23:59:00Z") =
            RealtimeEvent(type, messageId = message, conversationId = conversation, actorId = actor, occurredAt = occurred)

        assertTrue(event().shouldNotify("me", null, now))
        assertFalse(event(type = "message.updated").shouldNotify("me", null, now))
        assertFalse(event(actor = "me").shouldNotify("me", null, now))
        assertFalse(event(conversation = "open").shouldNotify("me", "open", now))
        assertFalse(event(conversation = "").shouldNotify("me", null, now))
        assertFalse(event(actor = "").shouldNotify("me", null, now))
        assertFalse(event(message = "").shouldNotify("me", null, now))
        assertFalse(event(occurred = "not-a-time").shouldNotify("me", null, now))
        assertFalse(event(occurred = "2026-12-29T23:54:59Z").shouldNotify("me", null, now))
    }
}


