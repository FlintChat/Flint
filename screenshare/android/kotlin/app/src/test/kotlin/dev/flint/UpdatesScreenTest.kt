package dev.flint

import android.app.Activity
import android.content.Intent
import android.provider.Settings
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.*
import androidx.core.app.ActivityOptionsCompat
import java.io.IOException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class UpdatesScreenTest {
    @get:Rule val ui = composeScreenRule()
    private val requests = AtomicInteger()

    private fun awaitStatus(text: String) {
        ui.waitUntil(5_000) { ui.onAllNodesWithText(text).fetchSemanticsNodes().size == 1 }
        ui.onNodeWithText("Update now").assertIsEnabled()
    }

    @Test fun failedPreparationHidesTechnicalDetailsAndPermitsExplicitRetry() {
        val release = CountDownLatch(1)
        ui.setContent {
            MaterialTheme {
                UpdatesScreen {
                    if (requests.incrementAndGet() == 1) {
                        check(release.await(15, TimeUnit.SECONDS))
                        throw IOException("internal transport error")
                    }
                    AndroidUpdater.Result(false, "Already current", null)
                }
            }
        }
        try {
            ui.onNodeWithText("Update now").performScrollTo().performClick()
            ui.onNodeWithText("Updating…").assertIsNotEnabled()
            ui.onNodeWithText("Checking and preparing the latest update…").assertExists()
        } finally {
            release.countDown()
        }
        awaitStatus("Could not prepare the update. Try again when online.")
        ui.onNodeWithText("internal transport error", substring = true).assertDoesNotExist()
        assertEquals(1, requests.get())
        ui.onNodeWithText("Update now").performClick()
        awaitStatus("Already current")
        assertEquals(2, requests.get())
    }

    @Test fun cancelledInstallationPermissionDoesNotRetryUntilUserRequestsIt() {
        val launches = mutableListOf<String?>()
        val owner = object : ActivityResultRegistryOwner {
            override val activityResultRegistry = object : ActivityResultRegistry() {
                override fun <I, O> onLaunch(
                    requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?
                ) {
                    launches.add((input as Intent).action)
                    dispatchResult(requestCode, Activity.RESULT_CANCELED, null)
                }
            }
        }
        ui.setContent {
            CompositionLocalProvider(LocalActivityResultRegistryOwner provides owner) {
                MaterialTheme {
                    UpdatesScreen {
                        if (requests.incrementAndGet() == 1) AndroidUpdater.Result(
                            false, "Permission required", Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES)
                        ) else AndroidUpdater.Result(false, "No pending update", null)
                    }
                }
            }
        }
        ui.onNodeWithText("Update now").performScrollTo().performClick()
        awaitStatus("Installation permission was not granted. Tap Update now to try again.")
        assertEquals(listOf(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES), launches)
        assertEquals(1, requests.get())
        ui.onNodeWithText("Update now").performClick()
        awaitStatus("No pending update")
        assertEquals(2, requests.get())
        assertEquals(1, launches.size)
    }
}
