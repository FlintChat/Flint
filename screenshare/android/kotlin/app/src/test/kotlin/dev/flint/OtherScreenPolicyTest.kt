package dev.flint

import android.app.NotificationManager
import androidx.compose.ui.graphics.Color
import org.junit.Assert.*
import org.junit.Test

class OtherScreenPolicyTest {
    private val user = Person("id", "alex", "Alex", "", "", status = "busy", accent = "#FF00FF")

    private fun canSave(
        name: String = user.name, status: String = user.status, visibility: String = user.visibility,
        style: Int = user.pillStyle, primary: String = user.accent, secondary: String = user.secondary
    ) = user.canSaveProfile(name, status, visibility, style, primary, secondary)

    @Test fun unchangedProfileAndWhitespaceOnlyNameCannotBeSubmitted() {
        assertFalse(canSave())
        assertFalse(canSave(name = "  Alex "))
        assertFalse(canSave(name = "  ", status = "new status"))
    }

    @Test fun eachIndependentProfileChangeCanBeSaved() {
        assertTrue(canSave(name = "Ola"))
        assertTrue(canSave(status = ""))
        assertTrue(canSave(visibility = "hidden"))
        assertTrue(canSave(style = 2))
        assertTrue(canSave(primary = ""))
        assertTrue(canSave(secondary = "#a0b0c0"))
    }

    @Test fun malformedEitherColorBlocksOtherEdits() {
        for (invalid in listOf("FF00FF", "0000000", "#123", "#12345678", "#1234XZ")) {
            assertFalse(invalid, canSave(name = "New", primary = invalid))
            assertFalse(invalid, canSave(status = "New", secondary = invalid))
        }
    }

    @Test fun parsedAccentIsOpaqueAndPreservesRgbChannels() {
        assertEquals(Color.Black, parseAccent("#000000"))
        assertEquals(Color.White, parseAccent("#FFFFFF"))
        assertEquals(Color(0xff10abcf), parseAccent("#10aBcF"))
        assertNull(parseAccent(""))
    }

    @Test fun deniedNotificationPermissionTakesPrecedenceOverChannelAndPreferences() {
        val status = messageAlertStatus(false, NotificationManager.IMPORTANCE_NONE, false, true, true)
        assertTrue(status.contains("Allow notifications"))
    }

    @Test fun blockedChannelAndDisabledPreferenceHaveDifferentRecoveryInstructions() {
        assertTrue(messageAlertStatus(true, NotificationManager.IMPORTANCE_NONE, false, true, true)
            .contains("blocked in Android"))
        assertTrue(messageAlertStatus(true, NotificationManager.IMPORTANCE_HIGH, false, true, true)
            .contains("alerts are off"))
    }

    @Test fun silentPersistentNotificationRequiresConnectionAndServicePermission() {
        val normal = NotificationManager.IMPORTANCE_DEFAULT
        assertTrue(messageAlertStatus(true, normal, true, true, true).contains("silent status notification"))
        assertTrue(messageAlertStatus(true, normal, true, true, false).contains("Periodic checks"))
        assertTrue(messageAlertStatus(true, normal, true, false, true).contains("Periodic checks"))
    }
}
