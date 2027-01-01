package dev.flint

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.NotificationManager.IMPORTANCE_HIGH
import android.app.NotificationManager.IMPORTANCE_LOW
import android.app.NotificationManager.IMPORTANCE_NONE
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class)
class SettingsScreenTest {
    @get:Rule val ui = composeScreenRule()
    private val model = mock(FlintModel::class.java)
    private val manager = RuntimeEnvironment.getApplication().getSystemService(NotificationManager::class.java)
    private val owner = object : LifecycleOwner {
        override val lifecycle = LifecycleRegistry(this)
    }

    private fun display(
        state: FlintState = FlintState(),
        allowed: Boolean = true,
        importance: Int = IMPORTANCE_HIGH,
        connected: Boolean = true
    ) {
        shadowOf(manager).setNotificationsEnabled(allowed)
        manager.createNotificationChannel(NotificationChannel(MessageNotifier.CHANNEL, "Messages", importance))
        assertEquals(importance, manager.getNotificationChannel(MessageNotifier.CHANNEL).importance)
        `when`(model.backgroundMessages).thenReturn(true)
        `when`(model.keepChatConnected).thenReturn(connected)
        ui.runOnIdle { owner.lifecycle.currentState = Lifecycle.State.RESUMED }
        ui.setContent {
            CompositionLocalProvider(LocalLifecycleOwner provides owner, LocalFlintModel provides model) {
                MaterialTheme { SettingsScreen(state, model) }
            }
        }
    }

    // Compose flattens both rows into the same message alerts panel, in reading order.
    private val alertSwitches get() = ui.onAllNodes(
        isToggleable() and hasAnySibling(hasText("Message alerts in the background"))
    )

    @Test fun resumingAfterGrantingNotificationsRechecksAndroidAndKeepsPreferences() {
        display(allowed = false)
        val warning = ui.onNodeWithText("Allow notifications in Android to receive message alerts.")
        warning.assertExists()
        ui.onNodeWithText("Keep chat connected").assertDoesNotExist()
        ui.runOnIdle {
            owner.lifecycle.currentState = Lifecycle.State.STARTED
            shadowOf(manager).setNotificationsEnabled(true)
        }
        warning.assertExists()
        ui.runOnIdle { owner.lifecycle.currentState = Lifecycle.State.RESUMED }
        warning.assertDoesNotExist()
        alertSwitches.assertCountEquals(2)[1].assertIsOn()
        ui.onNodeWithText("Flint keeps chat connected", substring = true).assertExists()
        verify(model, never()).setKeepChatConnected(anyBoolean())
    }

    @Test fun blockedMessageChannelHidesConnectionSwitchEvenWithGlobalPermission() {
        display(importance = IMPORTANCE_NONE)
        ui.onNodeWithText("Message notifications are blocked in Android.").assertExists()
        ui.onNodeWithText("Keep chat connected").assertDoesNotExist()
        ui.onNodeWithText("For banners", substring = true).assertDoesNotExist()
        ui.onNodeWithText("Android notification settings").assertIsEnabled()
    }

    @Test fun turningOffBackgroundMessagesHidesConnectionWithoutResettingIt() {
        display(importance = IMPORTANCE_LOW)
        ui.onNodeWithText("For banners, enable pop-up alerts for Messages in Android.").assertExists()
        val background = alertSwitches[0]
        background.assertIsOn().performScrollTo().performClick()
        verify(model).setBackgroundMessages(false)
        background.assertIsOff()
        ui.onNodeWithText("Message alerts are off while Flint is in the background.").assertExists()
        ui.onNodeWithText("Keep chat connected").assertDoesNotExist()
        background.performClick()
        verify(model).setBackgroundMessages(true)
        alertSwitches.assertCountEquals(2)[1].assertIsOn()
        verify(model, never()).setKeepChatConnected(anyBoolean())
    }

    @Test fun blockedServiceChannelOnlyOffersRemediationWhenConnectionRequested() {
        manager.createNotificationChannel(NotificationChannel(MessageConnectionService.CHANNEL, "Service", IMPORTANCE_NONE))
        display(connected = false)
        val remediation = ui.onNodeWithText("Background messaging settings")
        remediation.assertDoesNotExist()
        val keep = alertSwitches.assertCountEquals(2)[1]
        keep.assertIsOff().performScrollTo().performClick()
        verify(model).setKeepChatConnected(true)
        remediation.assertIsEnabled()
        ui.onNodeWithText("Android may delay alerts", substring = true).assertExists()
        ui.onNodeWithText("Flint keeps chat connected", substring = true).assertDoesNotExist()
        keep.performScrollTo().performClick()
        verify(model).setKeepChatConnected(false)
        remediation.assertDoesNotExist()
    }

    @Test fun themeAndDeviceAudioControlsReflectStoredStateAndRouteChangesIndependently() {
        display(FlintState(theme = ThemeMode.Dark, captureAudio = true))
        ui.onNodeWithText("Dark").assertIsSelected()
        ui.onNodeWithText("System").assertIsNotSelected().performScrollTo().performClick()
        verify(model).changeTheme(ThemeMode.System)
        ui.onNodeWithContentDescription("Selected accent").assertExists()
        ui.onNode(isToggleable() and hasAnySibling(hasText("Capture device audio")))
            .assertIsOn().performScrollTo().performClick()
        verify(model).setCaptureAudio(false)
    }

    @Test fun slidersClampStoredLevelsAndSendEditsToSeparateAudioPaths() {
        display(FlintState(inputVolume = -10f, volume = 125f))
        ui.onNodeWithText("0%").assertExists()
        ui.onNodeWithText("100%").assertExists()
        val sliders = ui.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.SetProgress))
        sliders.assertCountEquals(2)
        sliders[0].performScrollTo().performSemanticsAction(SemanticsActions.SetProgress) { it(60f) }
        sliders[1].performScrollTo().performSemanticsAction(SemanticsActions.SetProgress) { it(30f) }
        verify(model).setVolume(60f, true)
        verify(model).setVolume(30f, false)
    }
}
