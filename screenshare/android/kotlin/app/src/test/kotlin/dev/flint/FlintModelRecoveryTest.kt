package dev.flint

import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import java.io.File
import java.io.IOException
import java.time.Duration
import java.time.Instant
import java.util.Base64
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.job
import kotlinx.coroutines.test.*
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowSystemClock

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@OptIn(ExperimentalCoroutinesApi::class)
class FlintModelRecoveryTest {
    private val app get() = RuntimeEnvironment.getApplication()
    private val prefs get() = app.getSharedPreferences("appearance", 0)
    private val me = Person("me", "sam", "Sam", "", "")
    private val chat = Conversation("a", Person("a1", "alex", "Alex", "", ""))
    private val other = Conversation("b", Person("b1", "lee", "Lee", "", ""))
    private val initial = FlintState(user = me, active = chat, conversations = listOf(chat, other),
        page = Page.Chats, restoring = false)
    private val activeCall = initial.copy(call = CallInvite("active", chat.id, me.id, "accepted"),
        callStatus = "Connected", connected = true, muted = false, camera = true, sharing = true)
    private val events = MutableSharedFlow<RealtimeEvent>(extraBufferCapacity = 8)
    private val photo = Attachment("86f00cee-c753-4e31-9d8b-59973213e422", "one.png", "image/png", 113L, "")
    private val downloads = mutableListOf<File>()
    private val requests = mutableListOf<String>()
    private var response: (String) -> JSONObject = { JSONObject() }
    private var writePhoto: (File) -> Unit = { file ->
        // 64 x 32 RGB source used by PhotoPreviewTest, without an Android encoder.
        file.writeBytes(Base64.getDecoder().decode(
            "iVBORw0KGgoAAAANSUhEUgAAAEAAAAAgCAIAAAAt/+nTAAAAOElEQVR4nO3PsQ0AAAzCMP5/ur0hu6WMMHjbpdq61w8AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPHwOGn4aiVbu10AAAAASUVORK5CYII="
        ))
    }
    private val api = mock(OrbitApi::class.java) { call ->
        when (call.method.name) {
            "events" -> events
            "callList" -> emptyList<CallInvite>()
            "messages" -> MessagePage(emptyList(), "")
            "conversations" -> initial.conversations
            "call" -> {
                val route = call.getArgument<String>(1)
                requests.add(route)
                response(route)
            }
            "download" -> {
                val file = call.getArgument<File>(1)
                downloads.add(file)
                writePhoto(file)
                file.toPath()
            }
            else -> RETURNS_DEFAULTS.answer(call)
        }
    }

    private val store = ViewModelStore()

    private fun session(state: FlintState = initial, test: suspend TestScope.(FlintModel) -> Unit) = runTest {
        prefs.edit().putBoolean("backgroundMessages", false).putBoolean("keepChatConnected", false).apply()
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            val factory = viewModelFactory { initializer { FlintModel(app, state, api) } }
            val model = ViewModelProvider.create(store, factory)[FlintModel::class]
            val lifetime = model.viewModelScope.coroutineContext.job
            try {
                test(model)
            } finally {
                store.clear()
                lifetime.join()
            }
        } finally {
            MessageChecks.visibility(false)
            Dispatchers.resetMain()
        }
    }

    @Test fun resyncLosingActiveCallResetsAllMediaAndDoesNotEndItAgain() {
        mockConstruction(CallSounds::class.java).use { sounds ->
            session(activeCall) { model ->
                model.setForeground(true)
                runCurrent()
                val ended = model.state.value
                assertNull(ended.call)
                assertFalse(ended.connected || ended.sharing || ended.camera)
                assertTrue(ended.muted)
                assertEquals("", ended.callStatus)
                verify(sounds.constructed().single()).signal(CallTone.End)
                assertTrue(events.tryEmit(RealtimeEvent("resync")))
                advanceTimeBy(250)
                runCurrent()
                verify(sounds.constructed().single()).signal(CallTone.End)
                verify(api, never()).callAction(chat.id, "active", "end")
            }
        }
    }

    @Test fun signOutWhileConnectedClearsMediaBeforeRemoteSignOut() = session(activeCall) { model ->
        model.signOut()
        verify(api, never()).signOut()
        val signedOut = model.state.value
        assertNull(signedOut.call)
        assertNull(signedOut.user)
        assertTrue(signedOut.muted)
        assertFalse(signedOut.connected || signedOut.sharing || signedOut.camera)
        assertTrue(signedOut.busy)
        runCurrent()
        verify(api).signOut()
        assertFalse(model.state.value.busy)
    }

    @Test fun queuedNotificationOpensAfterRefreshAndIsConsumedOnlyOnce() =
        session(initial.copy(conversations = emptyList(), active = null, page = Page.Home)) { model ->
            model.openNotificationConversation("")
            model.openNotificationConversation(other.id)
            assertNull(model.state.value.active)
            model.setForeground(true)
            runCurrent()
            assertEquals(other, model.state.value.active)
            assertEquals(Page.Chats, model.state.value.page)
            model.select(chat)
            assertTrue(events.tryEmit(RealtimeEvent("resync")))
            advanceTimeBy(250)
            runCurrent()
            assertEquals(chat, model.state.value.active)
        }

    @Test fun queuedNotificationCannotCrossSignOutAndFreshLogin() =
        session(initial.copy(active = null, conversations = emptyList(), page = Page.Home)) { model ->
            model.openNotificationConversation(other.id)
            model.signOut()
            runCurrent()
            assertNull(model.state.value.user)
            val next = me.copy(id = "new")
            `when`(api.signIn("name", "pass", false, false)).thenReturn(next)
            model.signIn("name", "pass", false, false)
            runCurrent()
            model.setForeground(true)
            runCurrent()
            assertEquals(next, model.state.value.user)
            assertTrue(other in model.state.value.conversations)
            assertNull(model.state.value.active)
            assertEquals(Page.Home, model.state.value.page)
        }

    @Test fun typingRenewsAtThreeSecondsAndOnlyLatestEditStartsIdleTimer() = session { model ->
        model.setForeground(true)
        runCurrent()
        `when`(api.typing(chat.id, true)).thenReturn(true)
        model.type("a")
        runCurrent()
        ShadowSystemClock.advanceBy(Duration.ofMillis(2999))
        advanceTimeBy(2999)
        model.type("ab")
        verify(api).typing(chat.id, true)
        ShadowSystemClock.advanceBy(Duration.ofMillis(1))
        advanceTimeBy(1)
        model.type("abc")
        verify(api, times(2)).typing(chat.id, true)
        advanceTimeBy(3999)
        runCurrent()
        verify(api, never()).typing(chat.id, false)
        advanceTimeBy(1)
        runCurrent()
        verify(api).typing(chat.id, false)
    }

    @Test fun failedTypingSendCanRetryImmediatelyAndLeavingChatClearsTheOldIndicator() = session { model ->
        model.setForeground(true)
        runCurrent()
        `when`(api.typing(chat.id, true)).thenReturn(false, true)
        model.type("a")
        model.type("ab")
        verify(api, times(2)).typing(chat.id, true)
        model.select(other)
        advanceTimeBy(5000)
        runCurrent()
        verify(api).typing(chat.id, false)
        verify(api, never()).typing(other.id, false)
    }

    @Test fun clearingViewModelDeletesViewerCopyAndStopsTypingExactlyOnce() {
        val viewer = File.createTempFile("viewer-", ".png", app.cacheDir).apply { writeText("owned") }
        val unrelated = File.createTempFile("other-", ".txt", app.cacheDir).apply { writeText("keep") }
        session(initial.copy(media = MediaFile(photo, viewer))) { model ->
            model.setForeground(true)
            runCurrent()
            `when`(api.typing(chat.id, true)).thenReturn(true)
            model.type("writing")
            runCurrent()
            assertTrue(viewer.exists())
            store.clear()
            advanceTimeBy(5000)
            runCurrent()
            verify(api).typing(chat.id, false)
            assertFalse(viewer.exists())
            assertEquals("keep", unrelated.readText())
            assertEquals(0, events.subscriptionCount.value)
        }
    }

    @Test fun deniedSchedulerWarnsWithoutTurningOffAlerts() = session { model ->
        val scheduler = app.getSystemService(JobScheduler::class.java)
        shadowOf(app.getSystemService(NotificationManager::class.java)).setNotificationsEnabled(true)
        shadowOf(scheduler).failOnJob(MessageChecks.JOB)
        model.setBackgroundMessages(true)
        assertEquals("Android could not schedule background message checks.", model.state.value.notice)
        assertNull(scheduler.getPendingJob(MessageChecks.JOB))
        assertTrue(model.backgroundMessages)
    }

    class BlockedServiceApp : Application() {
        val attempts = mutableListOf<ComponentName?>()

        override fun startForegroundService(service: Intent): ComponentName? {
            attempts.add(service.component)
            throw IllegalStateException("Foreground service unavailable")
        }
    }

    @Test
    @Config(application = BlockedServiceApp::class)
    fun blockedConnectionServiceWarnsOnlyWhenVisibleAndLeavesPeriodicJobIntact() = session { model ->
        shadowOf(app.getSystemService(NotificationManager::class.java)).setNotificationsEnabled(true)
        val blocked = app as BlockedServiceApp
        model.setKeepChatConnected(true)
        model.setBackgroundMessages(true)
        assertTrue(blocked.attempts.isEmpty())
        model.setForeground(true)
        assertEquals(listOf(ComponentName(app, MessageConnectionService::class.java)), blocked.attempts)
        assertEquals("Android prevented Flint from keeping chat connected.", model.state.value.notice)
        assertNotNull(app.getSystemService(JobScheduler::class.java).getPendingJob(MessageChecks.JOB))
        model.setForeground(false)
        assertEquals(1, blocked.attempts.size)
    }

    @Test fun messageAlertDeduplicatesReplaysAndOpeningConversationCancelsIt() = session { model ->
        val manager = app.getSystemService(NotificationManager::class.java)
        shadowOf(manager).setNotificationsEnabled(true)
        model.setBackgroundMessages(true)
        model.setForeground(true)
        runCurrent()
        val message = RealtimeEvent("message.created", messageId = "m", conversationId = other.id,
            actorId = other.person.id, occurredAt = Instant.now().toString(), preview = "first")
        assertTrue(events.tryEmit(message))
        advanceTimeBy(250)
        runCurrent()
        val alert = manager.activeNotifications.single { it.tag == other.id }.notification
        assertEquals("Lee", alert.extras.getString(Notification.EXTRA_TITLE))
        assertEquals("first", alert.extras.getString(Notification.EXTRA_TEXT))
        assertTrue(MessageChecks.alreadyAlerted(app, other.id, "m"))
        assertTrue(events.tryEmit(message.copy(preview = "replayed")))
        advanceTimeBy(250)
        runCurrent()
        assertEquals("first", manager.activeNotifications.single { it.tag == other.id }.notification
            .extras.getString(Notification.EXTRA_TEXT))
        model.openNotificationConversation(other.id)
        assertTrue(manager.activeNotifications.none { it.tag == other.id })
        assertEquals(other, model.state.value.active)
    }

    @Test fun openingAStillPhotoHoldsOnlyTheViewerCopyUntilClosed() = session { model ->
        model.open(photo)
        val opened = model.state.first { it.media != null || it.notice.isNotEmpty() }
        val media = requireNotNull(opened.media) { opened.notice }
        val copy = requireNotNull(media.file)
        assertEquals(photo, media.attachment)
        assertEquals(downloads.single(), copy)
        assertTrue(copy.length() > 0)
        model.closeMedia()
        assertFalse(copy.exists())
        assertNull(model.state.value.media)
    }

    @Test fun streamingVideoExportsFromFreshDownloadWithoutReplacingViewer() = session { model ->
        val video = photo.copy(name = "movie.mp4", type = "video/mp4")
        val data = byteArrayOf(5, 1, 8, 2)
        writePhoto = { it.writeBytes(data) }
        val destination = File.createTempFile("saved-", ".mp4", app.cacheDir)
        model.open(video)
        assertEquals(MediaFile(video), model.state.value.media)
        assertTrue(downloads.isEmpty())
        val scope = model.viewModelScope.coroutineContext.job
        val existing = scope.children.toSet()
        model.saveMedia(Uri.fromFile(destination))
        // The success notice precedes deletion in the export job's non-cancellable IO cleanup.
        scope.children.single { it !in existing }.join()
        val saved = model.state.value
        assertEquals("Attachment saved.", saved.notice)
        assertEquals(MediaFile(video), saved.media)
        assertArrayEquals(data, destination.readBytes())
        assertFalse(downloads.single().exists())
    }

    @Test fun previewCachesBySizeBucketAndRemovesItsTemporaryFiles() = session { model ->
        val small = requireNotNull(model.attachmentPreview(photo, 1))
        assertEquals(64, small.width)
        assertEquals(32, small.height)
        assertSame(small, model.attachmentPreview(photo, 128))
        val larger = requireNotNull(model.attachmentPreview(photo, 129))
        assertNotSame(small, larger)
        assertSame(larger, model.attachmentPreview(photo, 256))
        assertEquals(2, downloads.size)
        assertTrue(downloads.none(File::exists))
    }

    @Test fun avatarRequiresImageMetadataAndSeparatesSquareCropFromBanner() = session { model ->
        var size = 16_000_001
        response = { path ->
            assertEquals("uploads/${photo.id}", path)
            JSONObject().put("filename", photo.name).put("detected_content_type", photo.type).put("actual_size", size)
        }
        assertNull(model.avatar(photo.id, 64))
        assertTrue(downloads.isEmpty())
        size = 16_000_000
        val avatar = requireNotNull(model.avatar(photo.id, 64, square = true))
        assertEquals(32, avatar.width)
        assertEquals(32, avatar.height)
        assertSame(avatar, model.avatar(photo.id, 1, square = true))
        assertEquals(64, requireNotNull(model.avatar(photo.id, 64)).width)
        assertEquals(2, downloads.size)
        assertTrue(downloads.none(File::exists))
    }

    @Test fun invalidPreviewsNeverStartTransfersOrFetchProfileData() = session { model ->
        for (invalid in listOf(photo.copy(bytes = 0), photo.copy(bytes = 32_000_001),
            photo.copy(type = "text/plain", name = "one.txt"), photo.copy(id = "not-a-uuid"))) {
            assertNull(model.attachmentPreview(invalid, 128))
        }
        assertNull(model.avatar("", 128))
        assertNull(model.avatar(photo.id.uppercase(), 128))
        assertTrue(downloads.isEmpty())
        assertTrue(requests.isEmpty())
    }

    @Test fun failedPreviewIsRetriedButCallerCancellationPropagatesAndCleansUp() = session { model ->
        writePhoto = { throw IOException("offline") }
        assertNull(model.attachmentPreview(photo, 128))
        writePhoto = { throw CancellationException("viewer left") }
        val failure = runCatching { model.attachmentPreview(photo, 128) }.exceptionOrNull()
        assertTrue(failure is CancellationException)
        assertEquals(2, downloads.size)
        assertTrue(downloads.none(File::exists))
    }

    private fun sharedMessage(deleted: Boolean = false) = JSONObject()
        .put("id", "shared").put("direct_conversation_id", chat.id)
        .put("deleted_at", if (deleted) "2027-01-01T10:00:00Z" else JSONObject.NULL)
        .put("attachments", org.json.JSONArray().put(JSONObject()
            .put("upload_id", photo.id).put("filename", photo.name)
            .put("content_type", photo.type).put("size", photo.bytes)))

    @Test fun attachmentCacheIsInvalidatedWhenEditedMessageIsDeletedOnTheServer() = session { model ->
        model.setForeground(true)
        runCurrent()
        var deleted = false
        response = { path -> if (path == "messages/shared") sharedMessage(deleted) else JSONObject() }
        assertEquals(listOf(photo), model.sharedAttachments("shared"))
        assertEquals(listOf(photo), model.sharedAttachments("shared"))
        assertEquals(1, requests.count { it == "messages/shared" })
        deleted = true
        assertTrue(events.tryEmit(RealtimeEvent("message.updated", "shared", chat.id, chat.person.id)))
        advanceTimeBy(250)
        runCurrent()
        assertEquals(emptyList<Attachment>(), model.sharedAttachments("shared"))
        assertEquals(2, requests.count { it == "messages/shared" })
    }

    @Test fun sharedLookupDropsResponsesAfterChatChangeAndPropagatesCancellation() = session { model ->
        response = { model.select(other); sharedMessage() }
        assertNull(model.sharedAttachments("shared"))
        model.select(chat)
        response = { throw CancellationException("viewer left") }
        val error = runCatching { model.sharedAttachments("shared") }.exceptionOrNull()
        assertTrue(error is CancellationException)
        response = { sharedMessage() }
        assertEquals(listOf(photo), model.sharedAttachments("shared"))
    }

    @Test fun signingOutDuringAvatarLookupDoesNotExposeFinishedPreview() = session { model ->
        response = {
            model.signOut()
            JSONObject().put("filename", photo.name).put("detected_content_type", photo.type)
                .put("actual_size", photo.bytes)
        }
        assertNull(model.avatar(photo.id, 128))
        assertNull(model.state.value.user)
        val count = requests.size
        assertNull(model.avatar(photo.id, 128))
        assertEquals(count, requests.size)
        assertTrue(downloads.none(File::exists))
    }

    @Test fun rejectedVoiceDraftNeverStartsRecordingAndKeepsTheEdit() =
        session(initial.copy(draft = Draft("correction", editing = "message"))) { model ->
            // captureVoice reads this before creating any file or opening an audio input.
            val finish = object : Deferred<Boolean> by CompletableDeferred<Boolean>() {
                override val isCompleted: Boolean
                    get() = throw AssertionError("Voice capture was attempted while editing")
            }
            model.recordVoice(finish) { fail("unexpected recording") }
            assertEquals("message", model.state.value.draft.editing)
            assertEquals("correction", model.state.value.draft.text)
            assertEquals("", model.state.value.notice)
            model.microphonePermissionDenied()
            assertEquals("Allow microphone access to record voice messages.", model.state.value.notice)
        }

    @Test fun coldStartupRestoresLegacyThemeUntilExplicitSelectionTakesPrecedence() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            // Read only initial state, before the queued session restore can run.
            suspend fun launch(): FlintState {
                val owner = ViewModelStore()
                val factory = viewModelFactory { initializer { FlintModel(app) } }
                val model = ViewModelProvider.create(owner, factory)[FlintModel::class]
                val lifetime = model.viewModelScope.coroutineContext.job
                return try {
                    model.state.value
                } finally {
                    owner.clear()
                    lifetime.join()
                }
            }
            val fresh = launch()
            assertEquals(ThemeMode.System, fresh.theme)
            assertTrue(fresh.systemLauncherIcon)
            prefs.edit().putString("theme", "obsolete").putBoolean("light", true)
                .putInt("swatches", 3).putBoolean("captureAudio", true)
                .putFloat("inputVolume", 42f).putFloat("volume", 67f).apply()
            val old = launch()
            assertEquals(ThemeMode.Light, old.theme)
            assertFalse(old.systemLauncherIcon)
            assertTrue(old.captureAudio)
            assertEquals(3, old.swatches)
            assertEquals(42f, old.inputVolume, 0f)
            assertEquals(67f, old.volume, 0f)
            prefs.edit().putBoolean("light", false).apply()
            assertEquals(ThemeMode.Dark, launch().theme)
            prefs.edit().putString("theme", "Light").apply()
            assertEquals(ThemeMode.Light, launch().theme)
        } finally {
            Dispatchers.resetMain()
        }
    }
}
