package dev.flint

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log

/** Permanent manifest component names. Accent order matches the saved swatch indices. */
internal enum class LauncherIcon {
    System, Blue, Periwinkle, Purple, Teal, Orange,
    DarkSystem, DarkBlue, DarkPeriwinkle, DarkPurple, DarkTeal, DarkOrange;

    companion object {
        private val dayAccents = listOf(Blue, Periwinkle, Purple, Teal, Orange)
        private val nightAccents = listOf(DarkBlue, DarkPeriwinkle, DarkPurple, DarkTeal, DarkOrange)

        fun forAccent(swatch: Int, useSystem: Boolean, dark: Boolean): LauncherIcon {
            val fallback = if (dark) DarkSystem else System
            if (useSystem) return fallback
            return (if (dark) nightAccents else dayAccents).getOrNull(swatch) ?: fallback
        }
    }
}

// Enable first on older phones so an interrupted switch always leaves a way to open Flint.
internal fun launcherChanges(active: Set<LauncherIcon>, target: LauncherIcon) = buildList {
    if (target !in active) add(target)
    addAll(active - target)
}

@Synchronized
internal fun syncLauncherIcon(context: Context, target: LauncherIcon) {
    val manager = context.packageManager
    fun component(icon: LauncherIcon) = ComponentName(context.packageName, "dev.flint.Launcher${icon.name}")
    try {
        val active = LauncherIcon.entries.filterTo(mutableSetOf()) { icon ->
            when (manager.getComponentEnabledSetting(component(icon))) {
                PackageManager.COMPONENT_ENABLED_STATE_DEFAULT -> icon == LauncherIcon.System
                PackageManager.COMPONENT_ENABLED_STATE_ENABLED -> true
                else -> false
            }
        }
        val changes = launcherChanges(active, target)
        if (changes.isEmpty()) return
        fun state(icon: LauncherIcon) = when {
            icon != target -> PackageManager.COMPONENT_ENABLED_STATE_DISABLED
            icon == LauncherIcon.System -> PackageManager.COMPONENT_ENABLED_STATE_DEFAULT
            else -> PackageManager.COMPONENT_ENABLED_STATE_ENABLED
        }
        val flags = PackageManager.DONT_KILL_APP
        if (Build.VERSION.SDK_INT >= 33) {
            manager.setComponentEnabledSettings(changes.map {
                PackageManager.ComponentEnabledSetting(component(it), state(it), flags)
            })
        } else {
            changes.forEach { manager.setComponentEnabledSetting(component(it), state(it), flags) }
        }
    } catch (error: IllegalArgumentException) {
        Log.w("FlintIcon", "Launcher component unavailable", error)
    } catch (error: SecurityException) {
        Log.w("FlintIcon", "Launcher change denied", error)
    }
}
