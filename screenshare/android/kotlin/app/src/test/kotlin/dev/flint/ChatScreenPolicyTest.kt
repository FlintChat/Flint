package dev.flint

import java.io.File
import org.junit.Assert.*
import org.junit.Test

class ChatScreenPolicyTest {
    private val friend = Person("other", "peer", "Alex", "", "")
    private val chat = Conversation("active", friend)
    private val state = FlintState(active = chat, draft = Draft(text = "draft"))
    private val message = ChatMessage("m", "other", "hi", "2026-12-31T23:59:00Z", false, "", "",
        emptyList(), emptyList(), false)

    @Test fun activeTransfersBlockComposerButTransfersElsewhereDoNot() {
        for (blocked in listOf(state.copy(sending = setOf("active")), state.copy(importing = setOf("active")))) {
            assertFalse(blocked.canSendDraft)
            assertFalse(blocked.canRecordVoice)
            assertFalse(blocked.canAttachFiles)
        }
        val elsewhere = state.copy(sending = setOf("other"), importing = setOf("third"))
        assertTrue(elsewhere.canSendDraft)
        assertTrue(elsewhere.canAttachFiles)
    }

    @Test fun attachmentOnlyDraftIsSendableButRecordedVoiceExcludesMoreFiles() {
        val audio = StagedFile(File("voice.ogg"), "voice.ogg", "audio/ogg", "hash")
        val attached = state.copy(draft = Draft(files = listOf(audio)))
        assertTrue(attached.canSendDraft)
        assertTrue(attached.canAttachFiles)
        val recorded = state.copy(draft = Draft(files = listOf(audio.copy(recordedVoice = true))))
        assertTrue(recorded.canSendDraft)
        assertFalse(recorded.canAttachFiles)
    }

    @Test fun editCanSaveTextButCannotAddMediaOrRecord() {
        val edit = state.copy(draft = Draft(text = "corrected", editing = "m"))
        assertTrue(edit.canSendDraft)
        assertFalse(edit.canAttachFiles)
        assertFalse(edit.canRecordVoice)
        assertFalse(state.copy(draft = Draft(text = " \n ", editing = "m")).canSendDraft)
    }

    @Test fun emptyDraftCanStartRecordingAndAttachButCannotSend() {
        val empty = state.copy(draft = Draft())
        assertFalse(empty.canSendDraft)
        assertTrue(empty.canRecordVoice)
        assertTrue(empty.canAttachFiles)
    }

    @Test fun onlyAdjacentMessagesBySameSenderInSameMinuteGroupTogether() {
        for (second in 0..59) {
            val timestamp = "2026-12-31T23:59:" + second.toString().padStart(2, '0') + "Z"
            assertTrue(sameMessageGroup(message, message.copy(id = "next", time = timestamp)))
        }
        assertFalse(sameMessageGroup(message, null))
        assertFalse(sameMessageGroup(message, message.copy(author = "me")))
        assertFalse(sameMessageGroup(message, message.copy(time = "2027-01-01T00:00:00Z")))
        assertFalse(sameMessageGroup(message, message.copy(time = "2026-12-30T23:59:00Z")))
    }

    @Test fun replyPrefersFirstVisualAttachmentAndSkipsVoiceDisguisedAsVideo() {
        val document = Attachment("d", "notes.txt", "text/plain", 10, "")
        val voice = Attachment("a", "record.mp4", "video/mp4", 10, "", voiceDurationMs = 50)
        val photo = Attachment("p", "avatar.WEBP", "application/octet-stream", 20, "")
        val video = Attachment("v", "clip.mov", "application/octet-stream", 20, "")
        assertNull(listOf(document, voice).replyMedia())
        assertSame(photo, listOf(document, voice, photo, video).replyMedia())
        assertSame(video, listOf(video, photo).replyMedia())
        assertEquals("Photo", replyMediaLabel(photo))
        assertEquals("Video", replyMediaLabel(video))
    }

    @Test fun readingHistoryDoesNotJumpForInboundMessagesOrInitialRestore() {
        assertFalse(shouldFollowMessage(2, "previous", message, "me"))
        assertFalse(shouldFollowMessage(2, null, message, "other"))
        assertFalse(shouldFollowMessage(2, "previous", message, null))
        assertTrue(shouldFollowMessage(2, "previous", message, "other"))
        assertTrue(shouldFollowMessage(1, null, message, "me"))
        assertTrue(shouldFollowMessage(0, "previous", message, "me"))
    }

    @Test fun timestampUsesLocalTwentyFourHourClockAndRejectsMissingOffset() {
        val local = java.time.ZonedDateTime.of(2026, 12, 12, 19, 5, 0, 0, java.time.ZoneId.systemDefault())
        assertEquals("19:05", timeLabel(local.toInstant().toString()))
        assertEquals("19:05", timeLabel(local.toOffsetDateTime().toString()))
        assertEquals("", timeLabel("2026-12-12T19:05"))
        assertEquals("", timeLabel("invalid"))
    }
}
