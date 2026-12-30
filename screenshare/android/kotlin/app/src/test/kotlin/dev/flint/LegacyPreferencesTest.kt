package dev.flint

import android.content.SharedPreferences
import java.io.File
import java.nio.file.Files
import java.util.concurrent.ConcurrentHashMap
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private class MemoryPreferences : SharedPreferences {
    private val values = ConcurrentHashMap<String, Any?>()

    override fun getAll(): Map<String, *> = values.toMap()
    override fun getString(key: String, defValue: String?): String? = values[key] as? String ?: defValue
    @Suppress("UNCHECKED_CAST")
    override fun getStringSet(key: String, defValue: Set<String>?): Set<String>? = values[key] as? Set<String> ?: defValue
    override fun getInt(key: String, defValue: Int): Int = values[key] as? Int ?: defValue
    override fun getLong(key: String, defValue: Long): Long = values[key] as? Long ?: defValue
    override fun getFloat(key: String, defValue: Float): Float = values[key] as? Float ?: defValue
    override fun getBoolean(key: String, defValue: Boolean): Boolean = values[key] as? Boolean ?: defValue
    override fun contains(key: String): Boolean = values.containsKey(key)
    override fun edit(): SharedPreferences.Editor = Editor()
    override fun registerOnSharedPreferenceChangeListener(listener: SharedPreferences.OnSharedPreferenceChangeListener) = Unit
    override fun unregisterOnSharedPreferenceChangeListener(listener: SharedPreferences.OnSharedPreferenceChangeListener) = Unit

    private inner class Editor : SharedPreferences.Editor {
        private val updates = mutableMapOf<String, Any?>()
        private var clear = false
        override fun putString(key: String, value: String?) = apply { updates[key] = value }
        override fun putStringSet(key: String, values: Set<String>?) = apply { updates[key] = values }
        override fun putInt(key: String, value: Int) = apply { updates[key] = value }
        override fun putLong(key: String, value: Long) = apply { updates[key] = value }
        override fun putFloat(key: String, value: Float) = apply { updates[key] = value }
        override fun putBoolean(key: String, value: Boolean) = apply { updates[key] = value }
        override fun remove(key: String) = apply { updates[key] = null }
        override fun clear() = apply { clear = true }
        override fun commit(): Boolean { applyChanges(); return true }
        override fun apply() = applyChanges()
        private fun applyChanges() {
            if (clear) values.clear()
            updates.forEach { (key, value) -> if (value == null) values.remove(key) else values[key] = value }
        }
    }
}

class LegacyPreferencesTest {
    @Test
    fun legacyPaletteAcceptsOnlyFiveHexColors() {
        assertEquals(5, legacyPalette("[\"#000000\",\"#ffffff\",\"#123456\",\"#abcdef\",\"#ABCDEF\"]")?.size)
        assertNull(legacyPalette("[\"#000000\"]"))
        assertNull(legacyPalette("[\"#000000\",\"#ffffff\",\"#123456\",\"#abcdef\",\"oops\"]"))
        assertNull(legacyPalette("[\"#000000\",\"#ffffff\",\"#123456\",\"#abcdef\",\"#abcdef\"]".repeat(30)))
    }

    @Test
    fun migrationImportsThemeCaptureAndRememberedLoginOnce() {
        val files = Files.createTempDirectory("flint-legacy-").toFile()
        File(files, "flint").mkdirs()
        File(files, "flint/theme.json").writeText("{\"version\":1,\"mode\":\"dark\"}")
        File(files, "flint/capture.json").writeText("{\"capture_audio\":true,\"input_volume\":125,\"output_volume\":-2}")
        File(files, "screenshare").mkdirs()
        File(files, "screenshare/login.json").writeText("{\"remember\":true,\"identifier\":\"alice\"}")
        val preferences = MemoryPreferences()

        migrateLegacyPreferences(files, preferences)

        assertEquals(ThemeMode.Dark.name, preferences.getString("theme", null))
        assertTrue(preferences.getBoolean("captureAudio", false))
        assertEquals(100f, preferences.getFloat("inputVolume", 0f))
        assertEquals(0f, preferences.getFloat("volume", 99f))
        assertTrue(preferences.getBoolean("rememberSession", false))
        assertEquals("alice", preferences.getString("loginIdentifier", null))
        assertTrue(preferences.getBoolean("slintPreferencesImported", false))

        preferences.edit().remove("theme").apply()
        File(files, "flint/theme.json").writeText("{\"version\":1,\"mode\":\"light\"}")
        migrateLegacyPreferences(files, preferences)
        assertFalse(preferences.contains("theme"))
    }

    @Test
    fun migrationIgnoresMalformedAndOversizedInputWithoutWritingPartialState() {
        val malformed = Files.createTempDirectory("flint-legacy-invalid-").toFile()
        File(malformed, "flint").mkdirs()
        File(malformed, "flint/theme.json").writeText("{")
        val malformedPreferences = MemoryPreferences()
        migrateLegacyPreferences(malformed, malformedPreferences)
        assertFalse(malformedPreferences.contains("theme"))

        val json = "{\"capture_audio\":true}"
        val withinLimit = Files.createTempDirectory("flint-legacy-limit-").toFile()
        File(withinLimit, "flint").mkdirs()
        File(withinLimit, "flint/capture.json").writeText(json + " ".repeat(16_384 - json.length))
        val withinPreferences = MemoryPreferences()
        migrateLegacyPreferences(withinLimit, withinPreferences)
        assertTrue(withinPreferences.getBoolean("captureAudio", false))

        val overLimit = Files.createTempDirectory("flint-legacy-oversized-").toFile()
        File(overLimit, "flint").mkdirs()
        File(overLimit, "flint/capture.json").writeText(json + " ".repeat(16_385 - json.length))
        val overPreferences = MemoryPreferences()
        migrateLegacyPreferences(overLimit, overPreferences)
        assertFalse(overPreferences.contains("captureAudio"))
    }
}
