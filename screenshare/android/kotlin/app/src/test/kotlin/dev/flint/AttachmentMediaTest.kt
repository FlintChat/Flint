package dev.flint

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AttachmentMediaTest {
    @Test fun opaqueMovIsVisibleAsVideo() {
        assertTrue(Attachment("id", "camera.MOV", "application/octet-stream", 12, "").video)
    }

    @Test fun opaqueMovWithParametersAndFilenameWhitespaceIsVisibleAsVideo() {
        assertTrue(Attachment("id", "camera.mov?download=1 ", "application/octet-stream; charset=binary", 12, "").video)
    }

    @Test fun opaqueUnknownExtensionRemainsDownloadOnly() {
        assertFalse(Attachment("id", "camera.bin", "application/octet-stream", 12, "").video)
    }
}
