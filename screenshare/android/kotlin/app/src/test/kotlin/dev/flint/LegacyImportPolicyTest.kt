package dev.flint

import android.content.SharedPreferences
import java.io.File
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.mockito.Mockito.*

class LegacyImportPolicyTest {
    @get:Rule val folder = TemporaryFolder()

    private fun migrate(login: String = "", theme: String = "", capture: String = "",
                        existing: Set<String> = emptySet()): SharedPreferences.Editor {
        val root = folder.newFolder()
        val preferences = mock(SharedPreferences::class.java)
        val editor = mock(SharedPreferences.Editor::class.java, RETURNS_SELF)
        `when`(preferences.edit()).thenReturn(editor)
        existing.forEach { `when`(preferences.contains(it)).thenReturn(true) }
        val files = mapOf("screenshare/login.json" to login, "flint/theme.json" to theme,
            "flint/capture.json" to capture).filterValues { it.isNotEmpty() }
        files.forEach { (name, data) ->
            File(root, name).apply { parentFile!!.mkdirs(); writeText(data) }
        }
        migrateLegacyPreferences(root, preferences)
        files.forEach { (name, data) -> assertEquals(data, File(root, name).readText()) }
        verify(editor).putBoolean("slintPreferencesImported", true)
        verify(editor).commit()
        return editor
    }

    private fun login(id: Any, remember: Any) =
        JSONObject().put("remember", remember).put("identifier", id).toString()

    @Test fun loginImportHonorsOptOutAndNeverCopiesCredentials() {
        val edit = migrate("""{"remember":false,"identifier":"sam","password":"fixture","refresh":"local"}""")
        verify(edit).putBoolean("rememberSession", false)
        verify(edit, never()).putString(anyString(), anyString())
    }

    @Test fun identifierBoundaryUsesTheFullUtf16Length() {
        val limit = "😀".repeat(128)
        verify(migrate(login(limit, true))).putString("loginIdentifier", limit)
        val oversized = migrate(login(limit + "x", true))
        verify(oversized).putBoolean("rememberSession", true)
        verify(oversized, never()).putString(anyString(), anyString())
    }

    @Test fun oldLoginCannotOverwriteNewAccountOrRestoreOptedOutIdentity() {
        val remembered = login("old", true)
        val optedOut = migrate(remembered, existing = setOf("rememberSession"))
        verify(optedOut, never()).putBoolean(eq("rememberSession"), anyBoolean())
        verify(optedOut, never()).putString(anyString(), anyString())
        val newer = migrate(remembered, existing = setOf("loginIdentifier"))
        verify(newer, never()).putString(anyString(), anyString())
        verify(newer).putBoolean("rememberSession", true)
    }

    @Test fun malformedFieldsDoNotCoerceToAuthenticationOrCaptureSettings() {
        val edit = migrate(login("alice", "true"), capture =
            """{"capture_audio":"true","input_volume":"20","output_volume":false}""")
        verify(edit, never()).putBoolean(eq("rememberSession"), anyBoolean())
        verify(edit, never()).putBoolean(eq("captureAudio"), anyBoolean())
        verify(edit, never()).putFloat(anyString(), anyFloat())
        verify(edit, never()).putString(anyString(), anyString())
        verify(migrate(login(123, true)), never()).putString(anyString(), anyString())
    }

    @Test fun legacyCaptureCannotOverrideAnExistingMuteOrVolume() {
        val edit = migrate(capture = """{"capture_audio":true,"input_volume":95,"output_volume":0.5}""",
            existing = setOf("captureAudio", "inputVolume"))
        verify(edit, never()).putBoolean(eq("captureAudio"), anyBoolean())
        verify(edit, never()).putFloat(eq("inputVolume"), anyFloat())
        verify(edit).putFloat("volume", 0.5f)
    }

    @Test fun honorsExistingThemeAndRejectsFutureFormats() {
        val light = """{"version":1,"mode":"light"}"""
        verify(migrate(theme = light)).putString("theme", "Light")
        verify(migrate(theme = """{"version":1,"mode":"matugen"}""")).putString("theme", "System")
        for (key in listOf("light", "theme")) {
            verify(migrate(theme = light, existing = setOf(key)), never()).putString(anyString(), anyString())
        }
        verify(migrate(theme = """{"version":2,"mode":"dark"}"""), never()).putString(anyString(), anyString())
    }

    @Test fun customPaletteRequiresExactlyFiveValidStringsAndPreservesCurrentSwatches() {
        val colors = """["#aBCdef","#000000","#ffffff","#112233","#001122"]"""
        val theme = """{"version":1,"mode":"custom","colors":$colors}"""
        verify(migrate(theme = theme)).putString("legacyPalette", colors)
        assertEquals(listOf(0xffabcdefL, 0xff000000L, 0xffffffffL, 0xff112233L, 0xff001122L),
            legacyPalette(colors))
        verify(migrate(theme = theme, existing = setOf("swatches")), never()).putString(anyString(), anyString())
        verify(migrate(theme = theme.replace("\"#ffffff\"", "123")), never()).putString(anyString(), anyString())
        assertNull(legacyPalette("not-json"))
        assertNull(legacyPalette(null))
    }
}
