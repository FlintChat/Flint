package dev.flint

import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.*
import java.io.File
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class, qualifiers = "w400dp-h800dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PhotoScreenInteractionTest {
    @get:Rule val ui = composeScreenRule()
    @get:Rule val folder = TemporaryFolder()
    private val model = mock(FlintModel::class.java)
    private val attachment = Attachment("item", "test-picture.png", "image/png", 100, "")

    private fun photo(): File = folder.newFile().also { file ->
        val bitmap = Bitmap.createBitmap(64, 32, Bitmap.Config.ARGB_8888)
        bitmap.eraseColor(Color.BLUE)
        file.outputStream().use { assertTrue(bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)) }
        bitmap.recycle()
    }

    private fun image(name: String): SemanticsNodeInteraction {
        ui.waitUntil(5000) { ui.onAllNodesWithContentDescription(name).fetchSemanticsNodes().isNotEmpty() }
        return ui.onNodeWithContentDescription(name).assertIsDisplayed()
    }

    // Measure rendered coordinates, not internal zoom state or clipped visible bounds.
    private fun renderedWidth(node: SemanticsNodeInteraction): Float {
        val coords = node.fetchSemanticsNode().layoutInfo.coordinates
        return coords.localToRoot(Offset(coords.size.width.toFloat(), 0f)).x -
            coords.localToRoot(Offset.Zero).x
    }

    @Test fun doubleTapZoomsAndResetsTheRenderedPhotoWithoutOpeningAnotherAttachment() {
        val media = MediaFile(attachment, photo())
        ui.setContent { MaterialTheme { MediaViewer(media, model) } }
        val picture = image(attachment.name)
        val initial = renderedWidth(picture)
        assertTrue(initial > 0)
        picture.performTouchInput { doubleClick() }
        ui.waitForIdle()
        assertEquals(initial * 2.5f, renderedWidth(picture), 1f)
        picture.performTouchInput { doubleClick() }
        ui.waitForIdle()
        assertEquals(initial, renderedWidth(picture), 1f)
        verifyNoInteractions(model)
        ui.onNodeWithContentDescription("Close attachment").performClick()
        verify(model).closeMedia()
    }

    @Test fun replacementWithCorruptDataRetiresPreviousPixelsButPreservesCloseAction() {
        val current = mutableStateOf(MediaFile(attachment, photo()))
        ui.setContent { MaterialTheme { MediaViewer(current.value, model) } }
        image(attachment.name)
        val invalid = folder.newFile().apply { writeBytes(byteArrayOf(1, 2, 3)) }
        val next = attachment.copy(id = "invalid", name = "damaged.png")
        ui.runOnIdle { current.value = MediaFile(next, invalid) }
        ui.onNodeWithText(next.name).assertExists()
        ui.waitUntil(5000) { ui.onAllNodesWithContentDescription(next.name).fetchSemanticsNodes().isEmpty() }
        ui.onNodeWithContentDescription(attachment.name).assertDoesNotExist()
        ui.onNodeWithContentDescription("Close attachment").performClick()
        verify(model).closeMedia()
        verify(model, never()).open(attachment)
    }

    @Test fun pinchChangesTheDisplayedScaleAndDoubleTapResetsIt() {
        val media = MediaFile(attachment, photo())
        ui.setContent { MaterialTheme { MediaViewer(media, model) } }
        val picture = image(attachment.name)
        val originalWidth = renderedWidth(picture)
        picture.performTouchInput {
            val delta = Offset(width * 0.1f, 0f)
            pinch(center - delta, center + delta, center - delta * 3f, center + delta * 3f)
        }
        ui.waitForIdle()
        assertTrue(renderedWidth(picture) > originalWidth * 1.5f)
        picture.performTouchInput { doubleClick() }
        ui.waitForIdle()
        assertEquals(originalWidth, renderedWidth(picture), 1f)
        verifyNoInteractions(model)
    }
}
