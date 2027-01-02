package dev.flint

import android.Manifest.permission.RECORD_AUDIO
import android.app.Activity
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.ComponentName
import android.content.ContextWrapper
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.test.*
import androidx.core.app.ActivityOptionsCompat
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowAudioRecord

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class, qualifiers = "w400dp-h800dp")
class SettingsScreenInteractionTest {
    @get:Rule val ui = composeScreenRule()
    private val app = RuntimeEnvironment.getApplication()
    private val model = mock(FlintModel::class.java)
    private val manager = app.getSystemService(NotificationManager::class.java)
    private val launches = mutableListOf<Intent>()
    private val context = object : ContextWrapper(app) {
        override fun startActivity(intent: Intent) {
            launches += intent
        }
    }

    private val requests = mutableListOf<Any?>()
    private val registry = object : ActivityResultRegistryOwner {
        override val activityResultRegistry = object : ActivityResultRegistry() {
            override fun <I, O> onLaunch(
                requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?
            ) {
                requests += input
                dispatchResult(requestCode, Activity.RESULT_CANCELED, null)
            }
        }
    }

    private fun display(allowed: Boolean = true) {
        shadowOf(manager).setNotificationsEnabled(allowed)
        manager.createNotificationChannel(NotificationChannel(
            MessageNotifier.CHANNEL, "Messages", NotificationManager.IMPORTANCE_HIGH
        ))
        `when`(model.backgroundMessages).thenReturn(true)
        `when`(model.keepChatConnected).thenReturn(true)
        ui.setContent {
            CompositionLocalProvider(LocalFlintModel provides model, LocalContext provides context,
                LocalActivityResultRegistryOwner provides registry) {
                MaterialTheme { SettingsScreen(FlintState(), model) }
            }
        }
    }

    private fun click(label: String) {
        ui.onNodeWithText(label).performScrollTo().performClick()
        ui.waitForIdle()
    }

    private fun available(intent: Intent) {
        val handlers = shadowOf(app.packageManager)
        val component = ComponentName(app.packageName, "SettingsFixture")
        handlers.addActivityIfNotPresent(component).exported = true
        handlers.addIntentFilterForActivity(component, IntentFilter(requireNotNull(intent.action)).apply {
            addCategory(Intent.CATEGORY_DEFAULT)
            intent.scheme?.let { addDataScheme(it) }
        })
        assertNotNull(intent.resolveActivity(app.packageManager))
    }

    private fun assertChannel(channel: String) {
        val target = launches.single()
        assertEquals(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS, target.action)
        assertEquals(channel, target.getStringExtra(Settings.EXTRA_CHANNEL_ID))
        assertEquals(app.packageName, target.getStringExtra(Settings.EXTRA_APP_PACKAGE))
        verify(model, never()).setBackgroundMessages(anyBoolean())
        verify(model, never()).setKeepChatConnected(anyBoolean())
    }

    @Test fun aBlockedAppLinksToAppWidePermissionsWithoutPassingAChannel() {
        available(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS))
        display(allowed = false)
        click("Android notification settings")
        val target = launches.single()
        assertEquals(Settings.ACTION_APP_NOTIFICATION_SETTINGS, target.action)
        assertEquals(app.packageName, target.getStringExtra(Settings.EXTRA_APP_PACKAGE))
        assertFalse(target.hasExtra(Settings.EXTRA_CHANNEL_ID))
    }

    @Test fun messageAlertRemediationTargetsOnlyTheMessageChannel() {
        available(Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS))
        display()
        click("Android notification settings")
        assertChannel(MessageNotifier.CHANNEL)
    }

    @Test fun aBlockedServiceChannelNeverOpensTheMessagesChannel() {
        manager.createNotificationChannel(NotificationChannel(
            MessageConnectionService.CHANNEL, "Service", NotificationManager.IMPORTANCE_NONE
        ))
        available(Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS))
        display()
        click("Background messaging settings")
        assertChannel(MessageConnectionService.CHANNEL)
    }

    @Test fun missingChannelSettingsFallBackToTheCurrentApplicationDetails() {
        assertNull(Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS).resolveActivity(app.packageManager))
        display()
        click("Android notification settings")
        assertEquals(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, launches.single().action)
        assertEquals("package:${app.packageName}", launches.single().dataString)
    }

    @Test fun batteryRemediationIncludesOnlyTheCurrentPackageWhenSupported() {
        val uri = Uri.parse("package:${app.packageName}")
        available(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, uri))
        display()
        click("Ustawienia działania w tle")
        assertEquals(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, launches.single().action)
        assertEquals(uri, launches.single().data)
    }

    @Test fun missingBatteryRequestUsesTheSystemSettingsList() {
        display()
        click("Ustawienia działania w tle")
        assertEquals(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS, launches.single().action)
        assertNull(launches.single().data)
    }

    @Test fun microphoneDenialAllowsRetryAndKeepsTheMeterClosed() {
        shadowOf(app).denyPermissions(RECORD_AUDIO)
        display()
        click("Start test")
        ui.onNodeWithText("Allow microphone access to check your input.").assertExists()
        ui.onNodeWithText("Stop test").assertDoesNotExist()
        click("Start test")
        assertEquals(listOf(RECORD_AUDIO, RECORD_AUDIO), requests)
        assertTrue(launches.isEmpty())
    }

    @Test fun losingTheSyntheticAudioSourceResetsTheMeterAndAllowsRetry() {
        val reads = AtomicInteger()
        shadowOf(app).grantPermissions(RECORD_AUDIO)
        val synthetic = object : ShadowAudioRecord.AudioRecordSource {
            override fun readInShortArray(data: ShortArray, offset: Int, size: Int, blocking: Boolean): Int {
                if (reads.incrementAndGet() % 2 == 0) return 0
                data.fill(4096, offset, offset + size)
                return size
            }
        }
        ShadowAudioRecord.setSourceProvider { synthetic }
        try {
            display()
            val error = "Could not read the microphone. Check its permissions."
            for (attempt in 1..2) {
                click("Start test")
                // A stale error message alone must not count as a successful retry.
                ui.waitUntil(5000) {
                    ui.onAllNodesWithText(error).fetchSemanticsNodes().isNotEmpty() && reads.get() >= 2 * attempt
                }
                ui.onNodeWithText("Start test").assertIsEnabled()
                ui.onNodeWithText("Stop test").assertDoesNotExist()
                assertEquals(2 * attempt, reads.get())
            }
            assertTrue(requests.isEmpty())
        } finally {
            ShadowAudioRecord.clearSource()
        }
    }

    @Test fun grantingInstallationPermissionInSettingsResumesExactlyThePendingRequest() {
        val checker = AtomicInteger()
        val manager = shadowOf(app.packageManager)
        manager.setCanRequestPackageInstalls(false)
        val owner = object : ActivityResultRegistryOwner {
            override val activityResultRegistry = object : ActivityResultRegistry() {
                override fun <I, O> onLaunch(
                    requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?
                ) {
                    requests += (input as Intent).action
                    manager.setCanRequestPackageInstalls(true)
                    dispatchResult(requestCode, Activity.RESULT_OK, null)
                }
            }
        }
        ui.setContent {
            CompositionLocalProvider(LocalActivityResultRegistryOwner provides owner) {
                MaterialTheme {
                    UpdatesScreen {
                        if (checker.incrementAndGet() == 1) AndroidUpdater.Result(
                            false, "Permission required", Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES)
                        ) else AndroidUpdater.Result(false, "Already current", null)
                    }
                }
            }
        }
        click("Update now")
        ui.waitUntil(5000) { ui.onAllNodesWithText("Already current").fetchSemanticsNodes().size == 1 }
        ui.onNodeWithText("Update now").assertIsEnabled()
        assertEquals(2, checker.get())
        assertEquals(listOf(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES), requests)
    }
}
