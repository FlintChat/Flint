package dev.flint

import android.opengl.GLES20
import android.os.Looper
import android.os.HandlerThread
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.time.Duration
import livekit.org.webrtc.*
import org.junit.Assert.*
import org.junit.Test
import org.mockito.Mockito.*

/** Deterministic handler queue. Production workers retain, dispatch and release mock frame references. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class)
class VideoFrameDispatchTest {
    private val queue get() = shadowOf(Looper.getMainLooper())
    private val remote = mutableListOf<ByteArray>()
    private val local = mutableListOf<ByteArray>()
    private val context = mock(EglBase.Context::class.java)
    private var released = 0
    private val workerReleases = mutableListOf<Int>()
    private var makeCurrent: () -> Unit = {}
    private val root = VideoEngineCleanupTest.Egl(context) { released++ }
    private lateinit var engine: AndroidVideoEngine
    private var duringDisplay: () -> Unit = {}

    private fun exercise(initializationFails: Boolean = false, check: () -> Unit) {
        val mocks = mutableListOf<AutoCloseable>()
        try {
            mocks += mockStatic(GLES20::class.java)
            mocks += mockConstruction(DefaultVideoEncoderFactory::class.java)
            mocks += mockConstruction(DefaultVideoDecoderFactory::class.java)
            mocks += mockConstruction(HandlerThread::class.java) { worker, _ ->
                `when`(worker.looper).thenReturn(Looper.getMainLooper())
            }
            mocks += mockConstruction(GlRectDrawer::class.java)
            mocks += mockConstruction(GlTextureFrameBuffer::class.java)
            mocks += mockConstruction(VideoFrameDrawer::class.java)
            engine = AndroidVideoEngine({ remote.add(it); duringDisplay() }, { local.add(it) }, root = root) { shared ->
                assertSame(context, shared)
                if (initializationFails) throw IllegalStateException("no GPU")
                val index = workerReleases.size
                workerReleases.add(0)
                VideoEngineCleanupTest.Egl(current = { makeCurrent() }) { workerReleases[index]++ }
            }
            try {
                assertSame(root, engine.rootEgl())
                assertSame(context, engine.context)
                queue.idle()
                check()
            } finally {
                engine.close()
                queue.idle()
                assertEquals(1, released)
            }
        } finally {
            mocks.asReversed().forEach { it.close() }
        }
    }

    private fun frame() = mock(VideoFrame::class.java).also {
        `when`(it.rotatedWidth).thenReturn(320)
        `when`(it.rotatedHeight).thenReturn(240)
    }

    private fun draw(delay: Long) = queue.idleFor(Duration.ofMillis(delay))

    @Test fun replacingPendingFrameReleasesOldReferenceWithoutSchedulingExtraWork() = exercise {
        val old = frame()
        val latest = frame()
        engine.receive(old)
        engine.receive(latest)
        verify(old).retain()
        verify(old).release()
        verify(latest).retain()
        verify(latest, never()).release()
        draw(0)
        verify(latest).release()
        assertEquals(960 * 540 * 4, remote.single().size)
        assertTrue(local.isEmpty())
    }

    @Test fun remoteAndPreviewUseIndependentRateLimitsAndOnlyRecycleReturnedRemoteBuffers() = exercise {
        engine.receive(frame())
        engine.preview(frame())
        draw(0)
        draw(0)
        val output = remote.single()
        assertEquals(480 * 270 * 4, local.single().size)
        engine.recycleFrame(output)
        draw(10)
        engine.receive(frame())
        engine.preview(frame())
        draw(5)
        assertEquals(1, remote.size)
        draw(1)
        assertEquals(2, remote.size)
        draw(83)
        assertEquals(1, local.size)
        draw(1)
        assertSame(output, remote.last())
        assertNotSame(local.first(), local.last())
        assertEquals(2, remote.size)
        assertEquals(2, local.size)
    }

    @Test fun frameArrivingDuringEmissionGetsExactlyOneFollowup() = exercise {
        val next = frame()
        duringDisplay = {
            duringDisplay = {}
            engine.receive(next)
        }
        engine.receive(frame())
        draw(0)
        verify(next, never()).release()
        draw(16)
        verify(next).release()
        assertEquals(2, remote.size)
    }

    @Test fun closeBeforeDrawDropsPendingFrameAndRejectsFutureOffers() = exercise {
        val queued = frame()
        val rejected = frame()
        engine.receive(queued)
        engine.close()
        engine.close()
        engine.receive(rejected)
        draw(0)
        verify(queued).retain()
        verify(queued).release()
        verify(rejected, never()).retain()
        assertTrue(remote.isEmpty())
    }

    @Test fun initializationFailureReleasesWithoutEmittingAndAllowsAnotherOffer() =
        exercise(initializationFails = true) {
            repeat(2) { n ->
                val item = frame()
                engine.receive(item)
                draw(if (n == 0) 0 else 16)
                verify(item).retain()
                verify(item).release()
            }
            assertTrue(remote.isEmpty())
        }

    @Test fun initialMakeCurrentFailureDoesNotLeakEitherWorkerContext() {
        var attempts = 0
        makeCurrent = {
            attempts++
            throw IllegalStateException("surface initialization failed")
        }
        exercise {
            val item = frame()
            engine.receive(item)
            draw(0)
            verify(item).release()
            assertTrue(remote.isEmpty())
        }
        assertEquals(2, attempts)
        assertEquals(listOf(1, 1), workerReleases)
    }

    @Test fun presentationFailuresReleaseFramesAndDoNotStallLaterDelivery() = exercise {
        var attempt = 0
        makeCurrent = {
            when (++attempt) {
                1 -> throw IllegalStateException("surface lost")
                2 -> throw OutOfMemoryError("fixture")
            }
        }
        repeat(3) { n ->
            val item = frame()
            engine.receive(item)
            draw(if (n == 0) 0 else 16)
            verify(item).release()
            assertEquals(if (n == 2) 1 else 0, remote.size)
        }
    }
}
