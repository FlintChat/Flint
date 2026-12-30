package dev.flint

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AttachmentPropertiesTest {
    private fun attachment(name: String, type: String, duration: Int? = null) =
        Attachment("id", name, type, 1, "sha", duration)

    @Test
    fun genericWebpIsRecognizedOnlyForOpaqueOrMissingMime() {
        assertTrue(attachment("photo.WEBP", "application/octet-stream").genericWebp)
        assertTrue(attachment("photo.webp", "").genericWebp)
        assertTrue(attachment("photo.webp", "application/octet-stream; charset=binary").genericWebp)
        assertFalse(attachment("photo.webp", "image/png").genericWebp)
        assertFalse(attachment("photo.png", "application/octet-stream").genericWebp)
    }

    @Test
    fun legacyVideoExtensionsRemainPlayableWhenMimeIsOpaque() {
        assertTrue(attachment("clip.MKV", "application/octet-stream").genericVideo)
        assertTrue(attachment("clip.mov?download=1", "").genericVideo)
        assertTrue(attachment("clip.mkv", "application/octet-stream").video)
        assertTrue(attachment("clip.mkv", "application/octet-stream").playable)
        assertFalse(attachment("clip.txt", "application/octet-stream").genericVideo)
        assertFalse(attachment("clip.mp4", "application/octet-stream").genericVideo)
    }

    @Test
    fun mimePropertiesDistinguishImagesVideosAudioAndVoiceMessages() {
        assertTrue(attachment("photo.png", "image/png").image)
        assertTrue(attachment("movie.mp4", "video/mp4").video)
        assertTrue(attachment("song.mp3", "audio/mpeg").audio)
        assertTrue(attachment("Voice message.wav", "audio/wav").voiceMessage)
        assertTrue(attachment("Voice message.m4a", "video/mp4").legacyVoice)
        assertTrue(attachment("Voice message.m4a", "video/mp4").audio)
        assertFalse(attachment("Voice message.m4a", "video/mp4").video)
        assertTrue(attachment("recording.bin", "application/octet-stream", duration = 1).voiceMessage)
        assertFalse(attachment("recording.bin", "application/octet-stream", duration = 1).video)
    }

    @Test
    fun caseAndQueryHandlingIsLimitedToDocumentedLegacyRules() {
        assertTrue(attachment("Voice message.M4A", "audio/aac").legacyVoice)
        assertTrue(attachment("voice message.m4a", "audio/aac").legacyVoice)
        assertTrue(attachment("clip.mkv#fragment", "application/octet-stream").genericVideo)
        assertTrue(attachment("clip.mkv#fragment", "video/x-matroska").video)
    }
}

