package dev.flint

import java.nio.ByteBuffer
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** Instrumentation coverage for stateful capture and audio-adjacent primitives used by the client. */
class AndroidPlatformCoreTest {
    @Test
    fun captureFenceEnforcesGenerationAndCancellation() = runBlocking {
        val fence = CaptureFence()
        assertEquals(CaptureFence.State(), fence.state("camera"))
        assertTrue(fence.request("camera", 1))
        assertFalse(fence.request("camera", 1))
        assertTrue(fence.start("camera", 1))
        assertTrue(fence.starting("camera", 1))
        assertTrue(fence.complete("camera", 1, "active"))
        assertTrue(fence.live("camera", 1))
        assertFalse(fence.complete("camera", 1, "active"))
        assertTrue(fence.stop("camera", 1))
        assertTrue(fence.cancellation("camera", 1).isCompleted)
        assertTrue(fence.request("camera", 2))
        assertFalse(fence.owns("camera", 1))
        fence.invalidatePending()
        assertEquals("failed", fence.state("camera").phase)
        fence.close()
        assertFalse(fence.request("camera", 3))
        assertFalse(fence.owns("camera", 2))
        assertTrue(fence.rejected >= 3)
    }

    @Test
    fun captureFenceKeepsCameraAndScreenGenerationsIndependent() {
        val fence = CaptureFence()
        assertTrue(fence.request("camera", 4))
        assertTrue(fence.request("screen", 9))
        assertTrue(fence.start("camera", 4))
        assertTrue(fence.complete("camera", 4, "active"))
        assertEquals("requested", fence.state("screen").phase)
        assertTrue(fence.owns("screen", 9))
        assertFalse(fence.owns("screen", 8))
    }

    @Test
    fun framePoolReusesMatchingBuffersAndBoundsCapacity() {
        val pool = FramePool(capacity = 2)
        val first = pool.acquire(16)
        val second = pool.acquire(16)
        assertEquals(0, pool.available())
        pool.recycle(first)
        pool.recycle(second)
        pool.recycle(ByteArray(16))
        assertEquals(2, pool.available())
        val reused = pool.acquire(16)
        assertTrue(reused === first || reused === second)
        val resized = pool.acquire(8)
        assertEquals(8, resized.size)
        assertNotSame(reused, resized)
    }

    @Test
    fun copyFlippedRowsReversesRgbaRowsAndValidatesGeometry() {
        val source = ByteBuffer.wrap(byteArrayOf(
            1, 2, 3, 4, 5, 6, 7, 8,
            9, 10, 11, 12, 13, 14, 15, 16))
        val target = ByteArray(16)
        copyFlippedRows(source, target, width = 1, height = 4)
        assertArrayEquals(byteArrayOf(
            13, 14, 15, 16, 9, 10, 11, 12,
            5, 6, 7, 8, 1, 2, 3, 4), target)
        val oneRow = ByteArray(4)
        copyFlippedRows(ByteBuffer.wrap(byteArrayOf(21, 22, 23, 24)), oneRow, 1, 1)
        assertArrayEquals(byteArrayOf(21, 22, 23, 24), oneRow)
        try {
            copyFlippedRows(ByteBuffer.allocate(4), ByteArray(3), 1, 1)
            throw AssertionError("geometry mismatch must fail")
        } catch (expected: IllegalArgumentException) {
            assertTrue(expected.message!!.contains("RGBA geometry"))
        }
    }

    @Test
    fun microphoneHighPassHonorsEnabledStateAndReset() {
        val filter = MicrophoneHighPass()
        assertEquals(2.5, filter.sample(2.5, channel = 0, channels = 1, sampleRate = 16_000, enabled = false), 0.0)
        val first = filter.sample(1.0, channel = 0, channels = 1, sampleRate = 16_000, enabled = true)
        assertTrue(first in 0.9..1.0)
        val second = filter.sample(1.0, channel = 0, channels = 1, sampleRate = 16_000, enabled = true)
        assertTrue(second in 0.8..first)
        filter.reset()
        val afterReset = filter.sample(1.0, channel = 0, channels = 1, sampleRate = 16_000, enabled = true)
        assertEquals(first, afterReset, 1e-9)
    }

    @Test
    fun microphoneSettingsClampUntrustedJsonAndDynamicsReturnFiniteEnvelope() {
        val settings = AudioProcessingSettings.from(org.json.JSONObject().apply {
            put("auto_gain_strength", 999)
            put("gate_threshold_db", -999)
            put("gate_strength", "NaN")
            put("echo_cancellation", false)
        })
        assertFalse(settings.echoCancellation)
        assertEquals(100f, settings.autoGainStrength)
        assertEquals(-80f, settings.gateThresholdDb)
        assertEquals(0f, settings.gateStrength)
        val dynamics = MicrophoneDynamics()
        val envelope = dynamics.gains(0.01, frames = 32, sampleRate = 16_000, settings)
        assertEquals(32, envelope.size)
        assertTrue(envelope.all { it.isFinite() && it > 0f })
        dynamics.reset()
        assertEquals(32, dynamics.gains(0.0, 32, 16_000, settings).size)
    }
}
