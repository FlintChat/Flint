package dev.flint

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.job.JobScheduler
import android.content.Intent
import android.content.SharedPreferences
import android.util.LruCache
import androidx.lifecycle.viewModelScope
import java.io.IOException
import java.time.Instant
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.test.*
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.mockito.Mockito.*

@OptIn(ExperimentalCoroutinesApi::class)
class FlintModelRealtimeTest {
    @get:Rule val folder = TemporaryFolder()
    private val me = Person("me", "me", "Me", "", "")
    private val chat = Conversation("a", Person("other", "other", "Other", "", ""))
    private val api = mock(OrbitApi::class.java)
    private val events = MutableSharedFlow<RealtimeEvent>(extraBufferCapacity = 8)
    private val time = "2026-01-01T10:00:00Z"
    private val latest = ChatMessage("latest", "me", "hello", time, false, "", "", emptyList(), emptyList(), false)
    private val older = latest.copy(id = "older", body = "first", time = "2026-01-01T09:00:00Z")
    private val initial = FlintState(user = me, active = chat, conversations = listOf(chat),
        messages = listOf(latest), page = Page.Chats, restoring = false)

    private fun session(state: FlintState = initial, test: suspend TestScope.(FlintModel) -> Unit) = runTest {
        val app = mock(Application::class.java)
        val prefs = mock(SharedPreferences::class.java)
        val editor = mock(SharedPreferences.Editor::class.java, RETURNS_SELF)
        `when`(prefs.edit()).thenReturn(editor)
        `when`(app.cacheDir).thenReturn(folder.newFolder())
        `when`(app.getSharedPreferences(anyString(), eq(0))).thenReturn(prefs)
        `when`(app.getSystemService(JobScheduler::class.java)).thenReturn(mock(JobScheduler::class.java))
        val manager = mock(NotificationManager::class.java)
        `when`(manager.activeNotifications).thenReturn(emptyArray())
        `when`(app.getSystemService(NotificationManager::class.java)).thenReturn(manager)
        `when`(api.conversations(me)).thenReturn(listOf(chat))
        `when`(api.callList()).thenReturn(emptyList())
        `when`(api.messages(chat.id)).thenReturn(MessagePage(listOf(latest), "page2"))
        `when`(api.events()).thenReturn(events)
        for (path in listOf("friends", "friends/requests", "direct-conversations/a/receipts")) {
            `when`(api.call("GET", path)).thenReturn(JSONObject())
        }
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            mockConstruction(Intent::class.java).use {
                mockConstruction(NotificationChannel::class.java).use {
                    mockConstruction(LruCache::class.java).use {
                        val model = FlintModel(app, state, api)
                        try {
                            test(model)
                        } finally {
                            model.setForeground(false)
                            model.viewModelScope.coroutineContext[Job]!!.cancelAndJoin()
                        }
                    }
                }
            }
        } finally { Dispatchers.resetMain() }
    }

    private fun TestScope.receive(vararg batch: RealtimeEvent) {
        assertEquals(1, events.subscriptionCount.value)
        batch.forEach { assertTrue(events.tryEmit(it)) }
        advanceTimeBy(200)
        runCurrent()
    }

    @Test fun connectionAppearsOnlyAfterTheSocketHandshake() = session { model ->
        model.setForeground(true)
        runCurrent()
        assertFalse(model.state.value.online)
        receive(RealtimeEvent("connected"))
        assertTrue(model.state.value.online)
        assertEquals(listOf(latest), model.state.value.messages)
        assertEquals("page2", model.state.value.older)
    }

    private fun sentMarkers(endpoint: String, key: String) = mockingDetails(api).invocations
        .filter { it.method.name == "call" && it.arguments[0] == "PUT" &&
            it.arguments[1] == "direct-conversations/a/$endpoint" }
        .map { (it.arguments[2] as JSONObject).getString(key) }

    @Test fun noAccountMeansNoSocketOrAuthenticatedRefresh() =
        session(FlintState(restoring = false, online = true)) { model ->
            model.setForeground(true)
            runCurrent()
            assertFalse(model.state.value.online)
            verify(api, never()).events()
            verify(api, never()).callList()
        }

    @Test fun loginRejectsEmptyInputsAndConcurrentRequestsAndReleasesBusyAfterNetworkError() =
        session(FlintState(restoring = false)) { model ->
            `when`(api.signIn("name", "pass", false, false)).thenAnswer { throw IOException("offline") }
            model.signIn(" ", "pass", false, false)
            model.signIn("name", "", false, false)
            assertFalse(model.state.value.busy)
            model.signIn("name", "pass", false, false)
            assertTrue(model.state.value.busy)
            model.signIn("name", "pass", false, false)
            runCurrent()
            verify(api).signIn("name", "pass", false, false)
            assertNull(model.state.value.user)
            assertFalse(model.state.value.busy)
            assertEquals("offline", model.state.value.notice)
            verify(api, never()).events()
        }

    @Test fun failedSyncBacksOffAndCanReconnectToAServerWithoutCallingSupport() = session { model ->
        `when`(api.callList())
            .thenAnswer { throw HttpFailure(503, "unavailable") }
            .thenAnswer { throw IOException("offline") }
            .thenAnswer { throw HttpFailure(404, "unsupported") }
        model.setForeground(true)
        advanceTimeBy(1_000)
        verify(api).callList()
        runCurrent()
        advanceTimeBy(2_000)
        verify(api, times(2)).callList()
        verify(api, never()).events()
        runCurrent()
        receive(RealtimeEvent("connected"))
        assertTrue(model.state.value.online)
        assertNull(model.state.value.incoming)
        assertEquals(listOf(latest), model.state.value.messages)
    }

    @Test fun socketFailureAfterHandshakeResetsTheRetryDelayAndDropsOnlineState() = session { model ->
        `when`(api.events()).thenReturn(
            flow { throw IOException("unavailable") },
            flow {
                emit(RealtimeEvent("connected"))
                kotlinx.coroutines.delay(500)
                throw IOException("lost connection")
            },
            events
        )
        model.setForeground(true)
        advanceTimeBy(1_300)
        assertTrue(model.state.value.online)
        advanceTimeBy(1_200)
        assertFalse(model.state.value.online)
        verify(api, times(2)).events()
        runCurrent()
        receive(RealtimeEvent("connected"))
        assertTrue(model.state.value.online)
    }

    @Test fun unrelatedTypingDoesNotReplaceTheActivePeerAndTypingExpiresAutomatically() = session { model ->
        model.setForeground(true)
        runCurrent()
        val typing = RealtimeEvent("typing.started", conversationId = "a", actorId = "other",
            expiresAt = "2099-01-01T00:00:00Z")
        receive(typing.copy(actorId = "me"), typing.copy(conversationId = "b"), typing.copy(expiresAt = "bad"))
        assertFalse(model.state.value.peerTyping)
        receive(typing)
        assertTrue(model.state.value.peerTyping)
        advanceTimeBy(29_000)
        receive(typing)
        advanceTimeBy(1_000)
        assertTrue(model.state.value.peerTyping)
        advanceTimeBy(29_000)
        assertFalse(model.state.value.peerTyping)
        verify(api).messages("a")
    }

    @Test fun peerMessageAndBackgroundingStopTypingAndResumeRefreshesOnlyOneSocket() = session { model ->
        model.setForeground(true)
        model.setForeground(true)
        runCurrent()
        val typing = RealtimeEvent("typing.started", conversationId = "a", actorId = "other",
            expiresAt = "2099-01-01T00:00:00Z")
        receive(typing)
        assertTrue(model.state.value.peerTyping)
        receive(RealtimeEvent("message.created", "new", "a", "other", createdAt = time))
        assertFalse(model.state.value.peerTyping)
        receive(typing)
        assertTrue(model.state.value.peerTyping)
        model.setForeground(false)
        assertFalse(model.state.value.peerTyping)
        receive(typing, RealtimeEvent("message.updated", "latest", "a", "other"))
        assertFalse(model.state.value.peerTyping)
        verify(api, times(2)).messages("a")
        model.setForeground(true)
        runCurrent()
        verify(api, times(2)).events()
        verify(api, times(3)).messages("a")
        assertEquals(1, events.subscriptionCount.value)
    }

    @Test fun peerReceiptsUseLoadedTimestampsOnLegacyEventsWithoutRefetchingHistory() = session { model ->
        model.setForeground(true)
        runCurrent()
        val read = RealtimeEvent("read_state.updated", "latest", "a", "other", readAt = "2026-01-01T12:00:00Z")
        receive(read.copy(actorId = "me"), read.copy(conversationId = "b"), read.copy(messageId = ""),
            read.copy(messageId = "unknown"))
        assertNull(model.state.value.peerRead)
        receive(read, RealtimeEvent("delivery.updated", "unloaded", "a", "other", createdAt = older.time))
        assertEquals(PeerRead(MessagePosition(Instant.parse(time), "latest"), Instant.parse(read.readAt)),
            model.state.value.peerRead)
        assertEquals(MessagePosition(Instant.parse(older.time), "unloaded"), model.state.value.delivered)
        verify(api).messages("a")
    }

    @Test fun durableReceiptsRequireCorrectPeerAndValidPositionsButNotAnOptionalReadTime() = session { model ->
        `when`(api.call("GET", "direct-conversations/a/receipts")).thenReturn(
            JSONObject("""{"user_id":"me","read":{"message_id":"latest","created_at":"$time"}}"""),
            JSONObject("""{"user_id":"other","read":{"message_id":"latest","created_at":"bad"},
                "delivered":{"message_id":" ","created_at":"$time"}}"""),
            JSONObject("""{"user_id":"other","read":{"message_id":"latest","created_at":"$time","read_at":"bad"},
                "delivered":{"message_id":"latest","created_at":"$time"}}""")
        )
        model.setForeground(true)
        runCurrent()
        assertNull(model.state.value.peerRead)
        receive(RealtimeEvent("resync"))
        assertNull(model.state.value.peerRead)
        assertNull(model.state.value.delivered)
        receive(RealtimeEvent("resync"))
        val marker = MessagePosition(Instant.parse(time), "latest")
        assertEquals(marker, model.state.value.delivered)
        assertEquals(PeerRead(marker, null), model.state.value.peerRead)
        assertEquals(listOf("latest"), sentMarkers("read-state", "last_read_message_id"))
    }

    @Test fun coalescedEventsAcknowledgeOnlyNewestValidIncomingPosition() = session { model ->
        model.setForeground(true)
        runCurrent()
        val incoming = RealtimeEvent("message.created", "new", "a", "other", createdAt = time)
        receive(incoming, incoming.copy(messageId = "early", createdAt = older.time),
            incoming.copy(messageId = "z", actorId = "me"), incoming.copy(messageId = "bad", createdAt = "invalid"),
            incoming.copy(messageId = ""), incoming.copy(messageId = "zz", createdAt = time))
        assertEquals(listOf("zz"), sentMarkers("delivery", "message_id"))
        verify(api, times(2)).messages("a")
        verify(api).conversations(me)
    }

    @Test fun resyncRecoversEditsAndTombstonesFromPagesWithoutMovingThePaginationCursor() =
        session(initial.copy(messages = listOf(older, latest), older = "before-loaded-window")) { model ->
            val edited = older.copy(body = "corrected", edited = true)
            val removed = older.copy(body = "", deleted = true)
            `when`(api.messages("a", "page2")).thenReturn(
                MessagePage(listOf(older.copy(id = "outside")), "page3"),
                MessagePage(listOf(removed), "page3"))
            `when`(api.messages("a", "page3")).thenReturn(MessagePage(listOf(edited), "page4"))
            model.setForeground(true)
            runCurrent()
            assertEquals(listOf(edited, latest), model.state.value.messages)
            receive(RealtimeEvent("resync"))
            assertEquals(listOf(removed, latest), model.state.value.messages)
            assertEquals("before-loaded-window", model.state.value.older)
            verify(api).messages("a", "page3")
            verify(api, never()).call("GET", "messages/older")
        }

    @Test fun repeatedPageCursorFallsBackToSparseLookupAndOnly404RemovesTheRow() =
        session(initial.copy(messages = listOf(older, latest), older = "original")) { model ->
            `when`(api.messages("a", "page2")).thenReturn(MessagePage(emptyList(), "page2"))
            `when`(api.call("GET", "messages/older"))
                .thenAnswer { throw HttpFailure(500, "server busy") }
                .thenAnswer { throw HttpFailure(404, "gone") }
            model.setForeground(true)
            runCurrent()
            verify(api).messages("a", "page2")
            verify(api).call("GET", "messages/older")
            assertEquals(listOf(older, latest), model.state.value.messages)
            assertEquals("original", model.state.value.older)
            assertEquals(0, events.subscriptionCount.value)
            advanceTimeBy(1_000)
            runCurrent()
            assertEquals(listOf(latest), model.state.value.messages)
            assertEquals(1, events.subscriptionCount.value)
            verify(api, times(2)).messages("a", "page2")
        }

    @Test fun realtimeChangeOutsideNewestPageOnlyFetchesTheAffectedLoadedRow() =
        session(initial.copy(messages = listOf(older, latest))) { model ->
            `when`(api.messages("a", "page2")).thenReturn(MessagePage(listOf(older), ""))
            `when`(api.call("GET", "messages/older")).thenReturn(JSONObject("""
                {"id":"older","created_at":"${older.time}","author_id":"me","content":"revised"}
            """))
            model.setForeground(true)
            runCurrent()
            receive(RealtimeEvent("message.updated", "older", "a", "me"),
                RealtimeEvent("reaction.added", "unloaded", "a", "other"))
            verify(api).messages("a", "page2")
            verify(api, never()).call("GET", "messages/unloaded")
            assertEquals(listOf(older.copy(body = "revised"), latest), model.state.value.messages)
        }

    @Test fun realtimeDeletionClearsSearchAndDoesNotResurrectTextFromAStaleSnapshot() =
        session(initial.copy(search = listOf(older, latest).map { SearchHit(it.id, it.body, it.time) })) { model ->
            model.setForeground(true)
            runCurrent()
            receive(RealtimeEvent("message.deleted", "latest", "a", "me"))
            assertEquals(listOf(SearchHit("older", "first", older.time)), model.state.value.search)
            assertEquals(listOf(latest.copy(body = "", deleted = true)), model.state.value.messages)
            receive(RealtimeEvent("resync"))
            assertTrue(model.state.value.messages.single().deleted)
            assertEquals("", model.state.value.messages.single().body)
        }

    @Test fun overlappingHistoryMutationDiscardsOldResultAndReadsFreshSnapshotBeforeAcknowledging() =
        session { model ->
            var revision = 0L
            `when`(api.messageEventRevision).thenAnswer { revision }
            val fresh = latest.copy(id = "current", body = "correct")
            `when`(api.messages("a")).thenAnswer {
                revision++
                MessagePage(listOf(latest.copy(id = "stale")), "bad-cursor")
            }.thenReturn(MessagePage(listOf(latest, fresh), "correct-cursor"))
            model.setForeground(true)
            runCurrent()
            verify(api, times(2)).messages("a")
            assertEquals(listOf(latest, fresh), model.state.value.messages)
            assertEquals("correct-cursor", model.state.value.older)
            assertEquals(listOf("current"), sentMarkers("read-state", "last_read_message_id"))
        }

    @Test fun sustainedMutationLeavesExistingHistoryAndCursorUntouchedUntilAStableRetry() =
        session(initial.copy(older = "original")) { model ->
            var revision = 0L
            var mutating = true
            `when`(api.messageEventRevision).thenAnswer { revision }
            `when`(api.messages("a")).thenAnswer {
                if (mutating) revision++
                MessagePage(listOf(latest.copy(body = "replacement")), "new")
            }
            model.setForeground(true)
            runCurrent()
            assertEquals("original", model.state.value.older)
            assertEquals(listOf(latest), model.state.value.messages)
            assertEquals(0, events.subscriptionCount.value)
            mutating = false
            advanceTimeBy(1_000)
            runCurrent()
            assertEquals("new", model.state.value.older)
            assertEquals("replacement", model.state.value.messages.single().body)
            assertEquals(1, events.subscriptionCount.value)
        }

    @Test fun historyDeliversNewestLivePeerMessageEvenWhenReceiptLookupFails() = session { model ->
        val incoming = older.copy(author = "other")
        val removed = incoming.copy(id = "deleted", deleted = true, body = "", time = "2026-01-01T09:30:00Z")
        `when`(api.messages("a")).thenReturn(MessagePage(listOf(incoming, removed, latest), ""))
        `when`(api.call("GET", "direct-conversations/a/receipts")).thenAnswer { throw IOException("offline") }
        model.setForeground(true)
        runCurrent()
        assertEquals(listOf("older"), sentMarkers("delivery", "message_id"))
        assertEquals(listOf("latest"), sentMarkers("read-state", "last_read_message_id"))
        assertEquals(1, events.subscriptionCount.value)
        assertNull(model.state.value.peerRead)
    }

    @Test fun expiredOutgoingAndCompletedInvitesAreNeverPresentedAsIncomingCalls() = session { model ->
        val invite = CallInvite("ignored", "a", "other", "ringing")
        `when`(api.callList()).thenReturn(listOf(
            invite.copy(id = "expired", expiresAt = "2001-01-01T00:00:00Z"),
            invite.copy(id = "own", caller = "me"),
            invite.copy(id = "accepted", state = "accepted")
        ))
        model.setForeground(true)
        runCurrent()
        assertEquals(1, events.subscriptionCount.value)
        assertNull(model.state.value.incoming)
    }

    @Test fun restoreFailureReleasesTheLoadingScreenAndDoesNotConnect() =
        session(FlintState(restoring = true)) { model ->
            `when`(api.restore()).thenAnswer { throw IOException("session unavailable") }
            model.restore()
            runCurrent()
            assertFalse(model.state.value.restoring)
            assertNull(model.state.value.user)
            assertEquals("session unavailable", model.state.value.notice)
            verify(api, never()).events()
        }
}
