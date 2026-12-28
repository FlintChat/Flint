package dev.flint

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class LauncherIconTest {
    @Test fun swatchesAndSystemModeChooseTheExpectedAlias() {
        val swatches = listOf(LauncherIcon.Blue, LauncherIcon.Periwinkle, LauncherIcon.Purple,
            LauncherIcon.Teal, LauncherIcon.Orange)
        val darkSwatches = listOf(LauncherIcon.DarkBlue, LauncherIcon.DarkPeriwinkle,
            LauncherIcon.DarkPurple, LauncherIcon.DarkTeal, LauncherIcon.DarkOrange)
        for (dark in listOf(false, true)) {
            val system = if (dark) LauncherIcon.DarkSystem else LauncherIcon.System
            val expected = if (dark) darkSwatches else swatches
            expected.forEachIndexed { index, icon ->
                assertEquals(icon, LauncherIcon.forAccent(index, false, dark))
                assertEquals(system, LauncherIcon.forAccent(index, true, dark))
            }
            assertEquals(system, LauncherIcon.forAccent(-1, false, dark))
            assertEquals(system, LauncherIcon.forAccent(expected.size, false, dark))
        }
    }

    @Test fun switchingAndRecoveryLeaveOneEntryWithoutDisablingTheLastLauncher() {
        val icons = LauncherIcon.entries
        for (mask in 0 until (1 shl icons.size)) {
            for (target in icons) {
                val active = icons.filterTo(mutableSetOf()) { mask and (1 shl it.ordinal) != 0 }
                val changes = launcherChanges(active, target)
                if (active == setOf(target)) assertTrue(changes.isEmpty())
                for (icon in changes) {
                    if (icon == target) active.add(icon) else active.remove(icon)
                    assertTrue(active.isNotEmpty())
                }
                assertEquals(setOf(target), active)
            }
        }
    }
}
