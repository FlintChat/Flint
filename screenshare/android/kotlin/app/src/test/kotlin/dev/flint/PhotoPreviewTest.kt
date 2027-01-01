package dev.flint

import android.graphics.Color
import java.io.IOException
import java.util.Base64
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PhotoPreviewTest {
    @get:Rule val folder = TemporaryFolder()

    // Independently encoded 64 x 32 RGB PNG. Blue/red/green bands are 16/32/16 pixels wide.
    private fun image() = folder.newFile("photo.part").apply {
        writeBytes(Base64.getDecoder().decode(
            "iVBORw0KGgoAAAANSUhEUgAAAEAAAAAgCAIAAAAt/+nTAAAAOElEQVR4nO3PsQ0AAAzCMP5/ur0hu6WMMHjbpdq61w8AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPHwOGn4aiVbu10AAAAASUVORK5CYII="
        ))
    }

    @Test fun extensionlessPhotoKeepsAspectAndCanBeCroppedFromTheCenter() {
        val file = image()
        val preview = decodePhoto(file, 32)
        assertEquals(32, preview.width)
        assertEquals(16, preview.height)
        assertEquals(Color.BLUE, preview.getPixel(2, 8))
        assertEquals(Color.GREEN, preview.getPixel(29, 8))
        val crop = decodePhoto(file, 16, square = true)
        assertEquals(16, crop.width)
        assertEquals(16, crop.height)
        assertEquals(Color.RED, crop.getPixel(2, 8))
        assertEquals(Color.RED, crop.getPixel(13, 8))
    }

    @Test fun genericWebpPathRejectsPngAndCorruptionDoesNotEscapeTheDraftLoader() {
        val file = image()
        assertThrows(IOException::class.java) { decodePhoto(file, 96, requireWebp = true) }
        file.writeBytes(byteArrayOf(1, 2, 3))
        assertNull(loadLocalPhoto(file, 96))
    }
}
