package dev.flint

import android.content.ComponentName
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.createComposeRule
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

// The release manifest must not expose a test activity. Only register the
// empty Compose host in this sandbox's package manager, before rule launch.
internal fun composeScreenRule() = run {
    val context = RuntimeEnvironment.getApplication()
    shadowOf(context.packageManager).addActivityIfNotPresent(ComponentName(context, ComponentActivity::class.java))
    createComposeRule()
}
