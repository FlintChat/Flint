package dev.flint

import android.Manifest.permission.CAMERA
import android.Manifest.permission.POST_NOTIFICATIONS
import android.Manifest.permission.RECORD_AUDIO
import android.content.Intent
import android.content.pm.PackageManager.PERMISSION_DENIED
import android.net.Uri
import android.os.Bundle
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.ArgumentCaptor
import org.mockito.Mockito.*
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.annotation.Config
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class FlintActivityTest {
    private val signed = FlintState(user = Person("id", "sam", "Sam", "online", ""), restoring = false)
    private val state = MutableStateFlow(FlintState(restoring = false))
    private val app = RuntimeEnvironment.getApplication()

    // Intercept the application model at creation so that the real Activity and
    // ActivityResultRegistry run without session restoration, network or services.
    private fun activity(
        intent: Intent = Intent(Intent.ACTION_MAIN),
        restored: Bundle? = null,
        test: ActivityController<FlintActivity>.(FlintModel) -> Unit
    ) {
        mockConstruction(FlintModel::class.java) { model, _ ->
            `when`(model.state).thenReturn(state)
            `when`(model.rememberedIdentifier).thenReturn("")
        }.use { models ->
            Robolectric.buildActivity(FlintActivity::class.java, intent).use { controller ->
                controller.create(restored).start()
                controller.test(models.constructed().single())
            }
        }
    }

    private fun notification(id: String) = Intent(Intent.ACTION_VIEW).putExtra(MessageNotifier.CONVERSATION, id)

    @Test fun coldAndWarmNotificationOpensRouteOnceAndReplaceLaunchIntent() = activity(notification("first")) { model ->
        verify(model).openNotificationConversation("first")
        verify(model, never()).answerFromNotification()
        resume()
        newIntent(notification("second"))
        assertEquals("second", get().intent.getStringExtra(MessageNotifier.CONVERSATION))
        inOrder(model).apply {
            verify(model).answerFromNotification()
            verify(model).openNotificationConversation("second")
        }
        verify(model, never()).receiveShare(any())
    }

    @Test fun sharedTextTakesPrecedenceOverNotificationAndRepeatedDeliveryIsDistinct() {
        val intent = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, "  note  ")
            .putExtra(MessageNotifier.CONVERSATION, "unrelated")
        activity(intent) { model ->
            resume()
            newIntent(Intent(intent))
            val shares = ArgumentCaptor.forClass(IncomingShare::class.java)
            verify(model, times(2)).receiveShare(shares.capture())
            assertNotSame(shares.allValues.first(), shares.allValues.last())
            assertEquals(listOf("note", "note"), shares.allValues.map { it.text })
            verify(model, never()).openNotificationConversation(anyString())
        }
    }

    @Test fun multiShareDeduplicatesAttachmentsAndRejectsAnUnsafeReplacement() = activity { model ->
        resume()
        val a = Uri.parse("content://gallery/1")
        val b = Uri.parse("content://gallery/2")
        newIntent(Intent(Intent.ACTION_SEND_MULTIPLE).setType("image/*")
            .putParcelableArrayListExtra(Intent.EXTRA_STREAM, arrayListOf(a, b, a)))
        val share = ArgumentCaptor.forClass(IncomingShare::class.java)
        verify(model).receiveShare(share.capture())
        assertEquals(listOf(a, b), share.value.files)
        assertEquals("image/*", share.value.mime)
        newIntent(Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, Uri.parse("file:///private.txt")))
        verify(model).receiveShare(null)
        verify(model, never()).openNotificationConversation(anyString())
    }

    @Test fun restoredTicketSurvivesAnotherSaveWithoutReopeningOldNotification() {
        val saved = Bundle().apply {
            putString("shareCall", "original")
            putLong("shareGeneration", 9L)
        }
        activity(notification("stale"), saved) { model ->
            verify(model, never()).openNotificationConversation(anyString())
            resume()
            val next = Bundle()
            pause().saveInstanceState(next)
            assertEquals("original", next.getString("shareCall"))
            assertEquals(9L, next.getLong("shareGeneration"))
        }
    }

    @Test fun resumedHomeCallIsVisibleOnlyWhenMediaIsClosedAndActivityIsForeground() = activity { model ->
        val session = CallSession.get(get())
        val active = state.value.copy(call = CallInvite("call", "thread", "peer", "active"))
        state.value = active
        assertTrue(session.lifecycle.visible)
        assertFalse(get().isRtcPreviewVisible)
        resume()
        assertTrue(session.isRtcPreviewVisible())
        state.value = active.copy(page = Page.Chats)
        assertFalse(get().isRtcPreviewVisible)
        state.value = active.copy(media = MediaFile(Attachment("a", "foo.png", "image/png", 25, "")))
        assertFalse(get().isRtcPreviewVisible)
        state.value = active.copy(call = null)
        assertFalse(get().isRtcPreviewVisible)
        state.value = active
        assertTrue(get().isRtcPreviewVisible)
        pause()
        assertFalse(session.isRtcPreviewVisible())
        stop()
        assertFalse(session.lifecycle.visible)
        inOrder(model).apply {
            verify(model).setForeground(true)
            verify(model).setForeground(false)
        }
    }

    @Test fun signedOutResumeDefersAlertsAndDenialResyncsWithoutAskingAgain() {
        shadowOf(app).denyPermissions(POST_NOTIFICATIONS)
        activity { model ->
            resume()
            val host = shadowOf(get())
            assertNull(host.lastRequestedPermission)
            verify(model, never()).syncBackgroundMessages()
            pause()
            state.value = signed
            resume()
            val request = checkNotNull(host.lastRequestedPermission)
            assertArrayEquals(arrayOf(POST_NOTIFICATIONS), request.requestedPermissions)
            verify(model).syncBackgroundMessages()
            get().onRequestPermissionsResult(request.requestCode, arrayOf(POST_NOTIFICATIONS), intArrayOf(PERMISSION_DENIED))
            verify(model, times(2)).syncBackgroundMessages()
            pause().resume()
            assertSame(request, host.lastRequestedPermission)
            verify(model, times(3)).syncBackgroundMessages()
        }
    }

    @Test fun alreadyGrantedNotificationsDoNotConsumeTheOneTimePrompt() {
        shadowOf(app).grantPermissions(POST_NOTIFICATIONS)
        state.value = signed
        activity { model ->
            resume()
            assertNull(shadowOf(get()).lastRequestedPermission)
            verify(model).syncBackgroundMessages()
            pause().stop()
            shadowOf(app).denyPermissions(POST_NOTIFICATIONS)
            get().offerIncomingCallAlerts()
            assertNull(shadowOf(get()).lastRequestedPermission)
            restart().start().resume()
            assertArrayEquals(arrayOf(POST_NOTIFICATIONS), shadowOf(get()).lastRequestedPermission.requestedPermissions)
        }
    }

    @Test fun cameraAndMicrophoneRequestsDoNotTriggerNotificationResync() {
        shadowOf(app).denyPermissions(CAMERA, RECORD_AUDIO)
        activity { model ->
            resume()
            val host = shadowOf(get())
            for ((code, permission) in listOf(74 to CAMERA, 75 to RECORD_AUDIO)) {
                get().requestRuntimePermissions(arrayOf(permission), code)
                val request = checkNotNull(host.lastRequestedPermission)
                assertArrayEquals(arrayOf(permission), request.requestedPermissions)
                get().onRequestPermissionsResult(request.requestCode, arrayOf(permission), intArrayOf(PERMISSION_DENIED))
            }
            verify(model, never()).syncBackgroundMessages()
            get().stopMicrophoneForCall()
            verify(model).stopMicrophoneTest()
        }
    }
}
