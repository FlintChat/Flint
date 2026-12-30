package dev.flint

import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.nio.file.Files
import java.util.UUID
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LegacyPreferencesEdgeTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun migrationClampsFiniteVolumesAndSkipsInvalidFields() {
        val directory = Files.createTempDirectory(context.cacheDir.toPath(), "legacy-edge").toFile()
        val name = "legacy-edge-${UUID.randomUUID()}"
        val prefs = context.getSharedPreferences(name, 0)
        try {
            File(directory, "flint").mkdirs()
            File(directory, "flint/theme.json").writeText("{\"version\":1,\"mode\":\"dark\"}")
            File(directory, "flint/capture.json").writeText(
                "{\"capture_audio\":false,\"input_volume\":999,\"output_volume\":\"bad\"}"
            )
            File(directory, "screenshare").mkdirs()
            File(directory, "screenshare/login.json").writeText("{\"remember\":false,\"identifier\":\"ignored\"}")

            migrateLegacyPreferences(directory, prefs)

            assertEquals(ThemeMode.Dark.name, prefs.getString("theme", null))
            assertFalse(prefs.getBoolean("captureAudio", true))
            assertEquals(100f, prefs.getFloat("inputVolume", 0f), 0f)
            assertFalse(prefs.contains("volume"))
            assertFalse(prefs.getBoolean("rememberSession", true))
            assertFalse(prefs.contains("loginIdentifier"))
        } finally {
            context.deleteSharedPreferences(name)
            directory.deleteRecursively()
        }
    }

    @Test
    fun migrationMarksMalformedInputCompleteWithoutImportingIt() {
        val directory = Files.createTempDirectory(context.cacheDir.toPath(), "legacy-malformed").toFile()
        val name = "legacy-malformed-${UUID.randomUUID()}"
        val prefs = context.getSharedPreferences(name, 0)
        try {
            File(directory, "flint").mkdirs()
            File(directory, "flint/theme.json").writeText("not-json")
            File(directory, "flint/capture.json").writeText("{\"input_volume\":\"NaN\"}")
            File(directory, "screenshare").mkdirs()
            File(directory, "screenshare/login.json").writeText("{}")

            migrateLegacyPreferences(directory, prefs)

            assertTrue(prefs.getBoolean("slintPreferencesImported", false))
            assertFalse(prefs.contains("theme"))
            assertFalse(prefs.contains("inputVolume"))
            assertFalse(prefs.contains("rememberSession"))
        } finally {
            context.deleteSharedPreferences(name)
            directory.deleteRecursively()
        }
    }

    @Test
    fun legacyPaletteRejectsWrongShapeAndUnsafeColors() {
        assertNull(legacyPalette(null))
        assertNull(legacyPalette("not-json"))
        assertNull(legacyPalette("[\"#000000\"]"))
        assertNull(legacyPalette("[\"#000000\",\"#111111\",\"#222222\",\"#333333\",\"red\"]"))
        assertNull(legacyPalette("[1,2,3,4,5]"))
        assertNull(legacyPalette("x".repeat(129)))
        assertEquals(0xffabcdefL, legacyPalette("[\"#abcdef\",\"#000000\",\"#111111\",\"#222222\",\"#333333\"]")!!.first())
    }
}
