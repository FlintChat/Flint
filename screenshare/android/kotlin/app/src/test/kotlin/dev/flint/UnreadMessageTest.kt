package dev.flint

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.Context
import android.content.SharedPreferences
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.Assert.*
import org.junit.Test
import org.mockito.Mockito.*

class UnreadMessageTest {
    private val context = mock(Context::class.java)
    private val state = mock(SharedPreferences::class.java)
    private val appearance = mock(SharedPreferences::class.java)
    private val editor = mock(SharedPreferences.Editor::class.java, RETURNS_SELF)
    private val manager = mock(NotificationManager::class.java)
    private val scheduler = mock(JobScheduler::class.java)
    private val server = MockWebServer()
    private val enabled = AtomicBoolean(true)
    private var revokeOnMessages = false

    private fun reply(body: String, status: Int = 200) {
        server.enqueue(MockResponse().setResponseCode(status).setBody(body))
    }

    private fun withSession(accepted: Boolean = true, check: suspend (List<MessageNotifier>) -> Unit) = runBlocking {
        server.use {
            val channel = mock(NotificationChannel::class.java)
            val job = mock(JobInfo::class.java)
            `when`(context.getSharedPreferences("message-checks", Context.MODE_PRIVATE)).thenReturn(state)
            `when`(context.getSharedPreferences("appearance", Context.MODE_PRIVATE)).thenReturn(appearance)
            `when`(appearance.getBoolean("keepChatConnected", true)).thenReturn(true)
            `when`(appearance.getBoolean("backgroundMessages", true)).thenReturn(true)
            `when`(state.edit()).thenReturn(editor)
            `when`(state.getString("account", null)).thenReturn("me")
            `when`(state.getBoolean("remember", false)).thenReturn(true)
            `when`(state.getLong("since", Long.MAX_VALUE)).thenReturn(1000L)
            `when`(context.getSystemService(NotificationManager::class.java)).thenReturn(manager)
            `when`(manager.getNotificationChannel(MessageNotifier.CHANNEL)).thenReturn(channel)
            `when`(manager.areNotificationsEnabled()).thenAnswer { enabled.get() }
            `when`(channel.importance).thenReturn(NotificationManager.IMPORTANCE_HIGH)
            `when`(context.getSystemService(JobScheduler::class.java)).thenReturn(scheduler)
            `when`(scheduler.getPendingJob(MessageChecks.JOB)).thenReturn(job)
            `when`(job.isPersisted).thenReturn(true)

            val api = OrbitApi(mock(SessionPersistence::class.java), server.url("/api/v1/"),
                OkHttpClient.Builder().callTimeout(5, TimeUnit.SECONDS).addInterceptor { chain ->
                    val response = chain.proceed(chain.request())
                    if (revokeOnMessages && response.request.url.encodedPath.endsWith("/messages")) {
                        enabled.set(false)
                    }
                    response
                }.build())
            reply("""{"access_token":"local","expires_in":900,"session":{"expires_at":"2099-01-01T00:00:00Z"}}""")
            reply("""{"id":"me"}""")
            val user = api.signIn("fixture", "fixture-only", false, false)
            assertEquals("/api/v1/auth/login", server.takeRequest(1, TimeUnit.SECONDS)?.path)
            assertEquals("/api/v1/users/me", server.takeRequest(1, TimeUnit.SECONDS)?.path)
            try {
                assertTrue(MessageChecks.schedule(context, api, user.id, true))
                verify(scheduler, never()).schedule(any())
                clearInvocations(editor)
                mockConstruction(MessageNotifier::class.java) { notifier, _ ->
                    `when`(notifier.show(anyString(), any(), anyString(), anyString())).thenReturn(accepted)
                }.use { notifications ->
                    check(notifications.constructed())
                }
            } finally {
                MessageChecks.detach(context, api)
            }
        }
    }

    private val chat = """{"id":"dm","last_activity_at":"1970-01-01T00:00:06Z","participants":[{"id":"peer","display_name":"Alex"}]}"""
    private val message = """{"id":"m","author_id":"peer","created_at":"1970-01-01T00:00:04Z","content":"Good  morning"}"""

    @Test
    fun postsNewestIncomingMessageIgnoringDeletedAndOwnMessages() = withSession {
        reply("""{"items":[$chat]}""")
        reply("""{"unread_count":3}""")
        reply("""{"items":[$message,
            {"id":"own","author_id":"me","created_at":"1970-01-01T00:00:06Z"},
            {"id":"older","author_id":"peer","created_at":"1970-01-01T00:00:03Z"},
            {"id":"gone","author_id":"peer","created_at":"1970-01-01T00:00:05Z","deleted_at":"now"}]}""")
        MessageChecks.check(context)
        verify(it.single()).show("dm", "Alex", "m", "Good morning")
        verify(editor).putString("message:dm", "m")
        assertEquals(5, server.requestCount)
        assertEquals(listOf("/api/v1/direct-conversations", "/api/v1/direct-conversations/dm/read-state",
            "/api/v1/direct-conversations/dm/messages?limit=20"), List(3) { server.takeRequest(1, TimeUnit.SECONDS)?.path })
    }

    private fun queueUnread() {
        reply("""{"items":[$chat]}""")
        reply("""{"unread_count":1}""")
        reply("""{"items":[$message]}""")
    }

    @Test
    fun lastReadMessageStopsScanEvenIfOlderIncomingMessagesFollow() = withSession {
        reply("""{"items":[$chat]}""")
        reply("""{"unread_count":1,"last_read_message_id":"read"}""")
        reply("""{"items":[$message,
            {"id":"read","author_id":"peer","created_at":"1970-01-01T00:00:05Z"},
            {"id":"own","author_id":"me","created_at":"1970-01-01T00:00:06Z"}]}""")
        MessageChecks.check(context)
        verifyNoInteractions(it.single())
        verify(editor).putLong("time:dm", 6000L)
        verify(editor, never()).putString(anyString(), anyString())
    }

    @Test
    fun malformedStaleAndUnidentifiedChatsCauseNoFollowupRequests() = withSession {
        `when`(state.getLong("time:dm", 0)).thenReturn(6000L)
        reply("""{"items":[$chat, {"id":"bad","last_activity_at":"not-a-date"},
            {"id":" ","last_activity_at":"1970-01-01T00:00:07Z"},
            {"id":"before","last_activity_at":"1970-01-01T00:00:01Z"}]}""")
        MessageChecks.check(context)
        assertEquals(3, server.requestCount)
        verifyNoInteractions(it.single(), editor)
    }

    @Test
    fun alreadyReadChatAdvancesCheckpointWithoutFetchingMessages() = withSession {
        reply("""{"items":[$chat]}""")
        reply("""{"unread_count":0}""")
        MessageChecks.check(context)
        assertEquals(4, server.requestCount)
        verifyNoInteractions(it.single())
        verify(editor).putLong("time:dm", 6000L)
        verify(editor).apply()
    }

    @Test
    fun previouslyPostedMessageIsNotRepeatedAfterARefresh() = withSession {
        `when`(state.getString("message:dm", null)).thenReturn("m")
        queueUnread()
        MessageChecks.check(context)
        assertEquals(5, server.requestCount)
        verifyNoInteractions(it.single())
        verify(editor).putLong("time:dm", 6000L)
        verify(editor, never()).putString(anyString(), anyString())
    }

    @Test
    fun newerRealtimeCheckpointPreventsBothAnAlertAndBackwardsWrite() = withSession {
        `when`(state.getLong("time:dm", 0)).thenReturn(2000L, 8000L)
        queueUnread()
        MessageChecks.check(context)
        assertEquals(5, server.requestCount)
        verifyNoInteractions(it.single(), editor)
    }

    @Test
    fun rejectedNotificationLeavesMessageEligibleForRetry() = withSession(accepted = false) {
        queueUnread()
        MessageChecks.check(context)
        verify(it.single()).show("dm", "Alex", "m", "Good morning")
        verifyNoInteractions(editor)
    }

    @Test
    fun failedReadLeavesThatChatPendingAndContinuesToNext() = withSession {
        reply("""{"items":[{"id":"failed","last_activity_at":"1970-01-01T00:00:05Z"},$chat]}""")
        reply("{}", 503)
        reply("""{"unread_count":1}""")
        reply("""{"items":[$message]}""")
        MessageChecks.check(context)
        verify(editor, never()).putLong(eq("time:failed"), anyLong())
        verify(it.single()).show("dm", "Alex", "m", "Good morning")
        verify(editor).putString("message:dm", "m")
    }

    @Test
    fun offlineCheckRetainsCheckpointAndReleasesLockForRetry() = withSession {
        reply("{}", 503)
        MessageChecks.tryCheck(context)
        verifyNoInteractions(editor)
        queueUnread()
        MessageChecks.check(context)
        assertEquals(2, it.size)
        verifyNoInteractions(it.first())
        verify(it.last()).show("dm", "Alex", "m", "Good morning")
        verify(editor).putLong("time:dm", 6000L)
    }

    @Test
    fun revokingNotificationsDuringFetchPreventsPostingAndCheckpointWrites() = withSession {
        queueUnread()
        revokeOnMessages = true
        MessageChecks.check(context)
        assertEquals(5, server.requestCount)
        verifyNoInteractions(it.single(), editor)
    }

    @Test
    fun cancellationEscapesTryCheckAndReleasesTheLock() = withSession {
        val cancelled = CancellationException("job stopped")
        `when`(state.getString("account", null)).thenThrow(cancelled).thenReturn("me")
        try {
            MessageChecks.tryCheck(context)
            fail("Job cancellation must propagate")
        } catch (error: CancellationException) {
            assertEquals("job stopped", error.message)
        }
        verifyNoInteractions(editor)
        queueUnread()
        MessageChecks.check(context)
        verify(it.single()).show("dm", "Alex", "m", "Good morning")
    }

    @Test
    fun disabledBackgroundMessagingAndHiddenChannelAvoidEvenListingChats() = withSession {
        `when`(appearance.getBoolean("backgroundMessages", true)).thenReturn(false, true)
        MessageChecks.check(context)
        `when`(manager.getNotificationChannel(MessageNotifier.CHANNEL)).thenReturn(null)
        MessageChecks.check(context)
        assertTrue(it.isEmpty())
        assertEquals(2, server.requestCount)
        verifyNoInteractions(editor)
    }
}
