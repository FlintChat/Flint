package dev.flint

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.LinkAnnotation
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
        val annotated = links.map {
            val url = it.item as LinkAnnotation.Url
            Triple(url.url, it.start, it.end)
        }
        assertEquals(
            listOf(
                Triple("https://example.test/path?q=1", body.indexOf("https://"), body.indexOf("https://") + 29),
                Triple("http://flint.test/", body.indexOf("http://"), body.indexOf("http://") + 17),
            ),
            annotated,
        )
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

    @Test
    fun linkedMessageRejectsControlCharactersAndTrimsUnbalancedClosers() {
        val body = "https://example.test/a\u202Eevil https://example.test/path))"
        val result = linkedMessage(body, color) { error("unsafe link") }
        val links = result.getLinkAnnotations(0, result.length).orEmpty()
        assertEquals(1, links.size)
        assertEquals("https://example.test/path", (links.single().item as LinkAnnotation.Url).url)
    }

    @Test
    fun linkedMessageKeepsAdjacentLinksIndependent() {
        val body = "https://one.test, https://two.test"
        val result = linkedMessage(body, color) { error("callback is deferred") }
        val links = result.getLinkAnnotations(0, result.length).orEmpty()
        assertEquals(2, links.size)
        assertEquals("https://one.test/", (links[0].item as LinkAnnotation.Url).url)
        assertEquals("https://two.test/", (links[1].item as LinkAnnotation.Url).url)
    }

}
