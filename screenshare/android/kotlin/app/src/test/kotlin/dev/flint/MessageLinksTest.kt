package dev.flint

import androidx.compose.ui.graphics.Color
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class MessageLinksTest {
    private val color = Color(0xff0055ad)

    @Test
    fun linkedMessageRecognizesSafeHttpAndHttpsLinksAndTrimsPunctuation() {
        val opened = mutableListOf<String>()
        val body = "See https://example.test/path?q=1). Also http://flint.test!"
        val result = linkedMessage(body, color, opened::add)

        assertEquals(body, result.text)
        val links = result.getLinkAnnotations(0, result.length).orEmpty()
        assertEquals(2, links.size)
        assertTrue(links.all { it.item is androidx.compose.ui.text.LinkAnnotation.Url })
        assertTrue(opened.isEmpty())
    }

    @Test
    fun linkedMessageRejectsCredentialsControlsAndMalformedAuthorities() {
        val opened = mutableListOf<String>()
        val body = "https://user:pass@example.test https://bad\\host.test https://\u202Eevil.test https:///missing-host"
        val result = linkedMessage(body, color, opened::add)

        assertEquals(0, result.getLinkAnnotations(0, result.length).orEmpty().size)
        assertTrue(opened.isEmpty())
    }

    @Test
    fun linkedMessageLeavesPlainTextWithoutUrlUnannotated() {
        val result = linkedMessage("No links here", color) { error("not opened") }
        assertEquals("No links here", result.text)
        assertTrue(result.getLinkAnnotations(0, result.length).isNullOrEmpty())
    }

}

