package dev.flint

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.SharedPreferences
import android.util.LruCache
import androidx.lifecycle.viewModelScope
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.test.*
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.mockito.Mockito.*

@OptIn(ExperimentalCoroutinesApi::class)
class FlintModelTest {
    @get:Rule val folder = TemporaryFolder()
    private val me = Person("me", "me", "Me", "", "")
    private val chat = Conversation("a", Person("other", "other", "Other", "", ""))
    private val initial = FlintState(user = me, active = chat, page = Page.Chats, restoring = false)
    private val api = mock(OrbitApi::class.java)

    private fun scenario(state: FlintState = initial, test: suspend TestScope.(FlintModel) -> Unit) = runTest {
        val app = mock(Application::class.java)
        val cache = folder.newFolder()
        val manager = mock(NotificationManager::class.java)
        `when`(manager.activeNotifications).thenReturn(emptyArray())
        `when`(app.cacheDir).thenReturn(cache)
        `when`(app.getSharedPreferences("appearance", 0)).thenReturn(mock(SharedPreferences::class.java))
        `when`(app.getSystemService(NotificationManager::class.java)).thenReturn(manager)
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            mockConstruction(NotificationChannel::class.java).use {
                mockConstruction(LruCache::class.java).use {
                    val model = FlintModel(app, state, api)
                    try {
                        test(model)
                    } finally {
                        // Join the IO cache setup before JUnit removes the temporary directory.
                        model.viewModelScope.coroutineContext[Job]!!.cancelAndJoin()
                    }
                }
            }
        } finally { Dispatchers.resetMain() }
    }

    @Test fun draftRejectsOverlongChangesWithoutRotatingTheIdempotencyKey() = scenario { model ->
        val text = "a".repeat(4000)
        model.type(text)
        val draft = model.state.value.draft
        assertEquals(text, draft.text)
        assertNotEquals(initial.draft.nonce, draft.nonce)
        model.type(text + "b")
        model.type(text)
        assertEquals(draft, model.state.value.draft)
    }

    private fun message(id: String, text: String = id, time: String = "2026-01-01T10:00:00Z") =
        ChatMessage(id, me.id, text, time, false, "", "", emptyList(), emptyList(), false)

    @Test fun editAndReplyAreMutuallyExclusiveAndCancelDiscardsTheEdit() = scenario { model ->
        model.type("reply")
        model.reply(message("q"))
        assertEquals("q", model.state.value.draft.quote?.id)
        model.edit(message("m", "original"))
        val edited = model.state.value.draft
        assertEquals("original", edited.text)
        assertEquals("m", edited.editing)
        assertNull(edited.quote)
        model.reply(message("new"))
        assertEquals("", model.state.value.draft.editing)
        assertEquals("new", model.state.value.draft.quote?.id)
        model.edit(message("m"))
        model.cancelEdit()
        val cancelled = model.state.value.draft
        assertEquals("", cancelled.text)
        assertNull(cancelled.quote)
        assertEquals("", cancelled.editing)
    }

    @Test fun retryPreservesNonceAndQuoteUntilTheSendIsConfirmed() = scenario { model ->
        // The text send and quote below must be retried under the original nonce.
        model.type("draft")
        model.reply(message("parent"))
        val draft = model.state.value.draft
        val confirmed = message("sent")
        `when`(api.send(chat.id, "draft", "parent", emptyList(), draft.nonce))
            .thenAnswer { throw IOException("offline") }.thenReturn(confirmed)
        model.send()
        model.send()
        runCurrent()
        assertEquals("offline", model.state.value.notice)
        assertEquals(draft, model.state.value.draft)
        assertFalse(model.state.value.sendingHere)
        assertTrue(model.state.value.messages.isEmpty())
        model.send()
        runCurrent()
        assertEquals(listOf(confirmed), model.state.value.messages)
        assertFalse(model.state.value.sendingHere)
        assertEquals("", model.state.value.draft.text)
        assertNull(model.state.value.draft.quote)
        verify(api, times(2)).send(chat.id, "draft", "parent", emptyList(), draft.nonce)
    }

    @Test fun textTypedDuringSendSurvivesButSentQuoteDoesNot() = scenario { model ->
        model.reply(message("previous"))
        model.type("first")
        val key = model.state.value.draft.nonce
        `when`(api.send("a", "first", "previous", emptyList(), key)).thenReturn(message("sent"))
        model.send()
        assertTrue(model.state.value.sendingHere)
        model.type("second")
        model.cancelEdit()
        model.edit(message("other"))
        model.reply(null)
        assertEquals("previous", model.state.value.draft.quote?.id)
        runCurrent()
        val next = model.state.value.draft
        assertEquals("second", next.text)
        assertNull(next.quote)
        assertNotEquals(key, next.nonce)
        assertEquals(listOf("sent"), model.state.value.messages.map { it.id })
    }

    @Test fun olderPageRetriesWhenRealtimeInvalidatesTheFirstRead() =
        scenario(initial.copy(messages = listOf(message("visible")), older = "next")) { model ->
            val old = message("old", time = "2026-01-01T09:00:00Z")
            `when`(api.messageEventRevision).thenReturn(0L, 1L)
            `when`(api.messages("a", "next")).thenReturn(
                MessagePage(listOf(message("stale")), "not-current"),
                MessagePage(listOf(old), "")
            )
            model.older()
            model.older()
            assertTrue(model.state.value.loadingHistory)
            runCurrent()
            assertFalse(model.state.value.loadingHistory)
            assertEquals(listOf("old", "visible"), model.state.value.messages.map { it.id })
            assertEquals("", model.state.value.older)
            model.older()
            runCurrent()
            verify(api, times(2)).messages("a", "next")
        }

    @Test fun repeatedInvalidationsPreserveTheCursorAndAllowManualRetry() =
        scenario(initial.copy(messages = listOf(message("visible")), older = "cursor")) { model ->
            `when`(api.messageEventRevision).thenReturn(0L, 1L, 2L, 3L, 4L, 5L)
            `when`(api.messages("a", "cursor")).thenReturn(MessagePage(emptyList(), "done"))
            model.older()
            runCurrent()
            assertFalse(model.state.value.loadingHistory)
            assertEquals("cursor", model.state.value.older)
            assertEquals("Chat history changed while loading. Try again.", model.state.value.notice)
            assertEquals(listOf(message("visible")), model.state.value.messages)
            model.older()
            runCurrent()
            assertEquals("done", model.state.value.older)
            verify(api, times(4)).messages("a", "cursor")
        }

    @Test fun searchDebouncesAndDeduplicatesOverlappingPages() =
        scenario(initial.copy(page = Page.SearchMessages)) { model ->
            val params = mapOf("conversation_id" to "a", "q" to "term")
            `when`(api.call("GET", "messages/search", query = params)).thenReturn(
                JSONObject("""{"items":[{"message_id":"one","excerpt":"preview"}],"next_cursor":"C"}"""))
            `when`(api.call("GET", "messages/search", query = params + ("cursor" to "C"))).thenReturn(
                JSONObject("""{"items":[{"message_id":"one"},{"message_id":"two","content":"body"}]}"""))
            model.search("old", false)
            advanceTimeBy(150)
            model.search(" term ", false)
            advanceTimeBy(179)
            assertTrue(model.state.value.searching)
            verifyNoInteractions(api)
            advanceTimeBy(1)
            runCurrent()
            assertEquals("C", model.state.value.searchCursor)
            model.search("term", false, more = true)
            model.search("term", false, more = true)
            runCurrent()
            assertEquals(listOf("preview", "body"), model.state.value.search.map { it.body })
            assertFalse(model.state.value.searching)
            assertTrue(model.state.value.searchCursor.isEmpty())
            verify(api).call("GET", "messages/search", query = params + ("cursor" to "C"))
        }

    @Test fun mediaSearchWithoutTextPreservesAttachmentCountsAndNames() =
        scenario(initial.copy(page = Page.SharedMedia)) { model ->
            val params = mapOf("conversation_id" to "a", "has_attachments" to "true")
            `when`(api.call("GET", "messages/search", query = params)).thenReturn(JSONObject("""
                {"items":[{"message_id":"photo","attachment_count":3,
                "attachment_summaries":[{"filename":"one.png"},{"filename":"two.png"}]}]}
            """))
            model.search("", media = true)
            runCurrent()
            assertEquals(SearchHit("photo", "", "", listOf("one.png", "two.png"), 3), model.state.value.search.single())
            assertFalse(model.state.value.searching)
        }

    @Test fun changingPagesCancelsSearchAndClearsPeerTyping() =
        scenario(initial.copy(page = Page.SearchMessages, peerTyping = true, notice = "old")) { model ->
            model.search("term", false)
            runCurrent()
            model.page(Page.Settings)
            advanceUntilIdle()
            assertEquals(Page.Settings, model.state.value.page)
            assertFalse(model.state.value.peerTyping)
            assertFalse(model.state.value.searching)
            assertTrue(model.state.value.notice.isEmpty())
            verifyNoInteractions(api)
        }

    private fun share(text: String) = IncomingShare(text, emptyList(), "text/plain")

    @Test fun sharingTextAppendsToExistingDraftWithoutSending() =
        scenario(initial.copy(conversations = listOf(chat), draft = Draft(text = "draft"))) { model ->
            model.receiveShare(share("link"))
            model.shareWith(chat.person)
            assertEquals(chat.person.id, model.state.value.shareRecipient)
            runCurrent()
            assertEquals("draft\nlink", model.state.value.draft.text)
            assertNull(model.state.value.share)
            assertNull(model.state.value.shareRecipient)
            assertTrue(model.state.value.shareError.isEmpty())
            verifyNoInteractions(api)
        }

    @Test fun oversizedSharePreservesBothTheDraftAndTheShareForAnotherRecipient() =
        scenario(initial.copy(conversations = listOf(chat), draft = Draft(text = "x".repeat(3999)))) { model ->
            val incoming = share("y")
            model.receiveShare(incoming)
            model.shareWith(chat.person)
            runCurrent()
            assertSame(incoming, model.state.value.share)
            assertNull(model.state.value.shareRecipient)
            assertEquals("This draft would exceed 4,000 characters.", model.state.value.shareError)
            assertEquals("x".repeat(3999), model.state.value.draft.text)
            model.cancelShare()
            assertNull(model.state.value.share)
            assertTrue(model.state.value.shareError.isEmpty())
        }

    @Test fun busyConversationCannotSilentlyReplaceDraftWithIncomingShare() =
        scenario(initial.copy(conversations = listOf(chat), sending = setOf("a"), draft = Draft("mine"))) { model ->
            model.receiveShare(share("new"))
            model.shareWith(chat.person)
            runCurrent()
            assertEquals("This chat is busy. Try again in a moment.", model.state.value.shareError)
            assertEquals("mine", model.state.value.draft.text)
            assertEquals("new", model.state.value.share?.text)
            assertNull(model.state.value.shareRecipient)
        }

    @Test fun editingBlocksSharesUntilCancelledAndRetryUsesTheSameIncomingText() =
        scenario(initial.copy(conversations = listOf(chat), draft = Draft("edited", editing = "m"))) { model ->
            model.receiveShare(share("new"))
            model.shareWith(chat.person)
            runCurrent()
            assertEquals("Finish your edit or voice message in this chat first.", model.state.value.shareError)
            assertEquals("m", model.state.value.draft.editing)
            model.cancelEdit()
            model.shareWith(chat.person)
            runCurrent()
            assertEquals("new", model.state.value.draft.text)
            assertNull(model.state.value.share)
        }

    @Test fun historyFailureRestoresTheDraftWhenReturningAndRetryDoesNotRaceItself() =
        scenario { model ->
            val other = Conversation("b", chat.person.copy(id = "third"))
            `when`(api.messages("b")).thenAnswer { throw IOException("offline") }
                .thenReturn(MessagePage(listOf(message("b1")), "older-b"))
            `when`(api.messages("a")).thenReturn(MessagePage(listOf(message("a1")), "older-a"))
            for (id in listOf("a", "b")) {
                `when`(api.call("GET", "direct-conversations/$id/receipts")).thenReturn(JSONObject())
            }
            model.type("for a")
            model.select(other)
            assertTrue(model.state.value.loadingHistory)
            assertEquals("", model.state.value.draft.text)
            runCurrent()
            assertTrue(model.state.value.historyError)
            assertFalse(model.state.value.loadingHistory)
            assertEquals("offline", model.state.value.notice)
            model.retryHistory()
            model.retryHistory()
            runCurrent()
            assertFalse(model.state.value.historyError)
            assertEquals("older-b", model.state.value.older)
            assertEquals("b1", model.state.value.messages.single().id)
            model.type("for b")
            model.select(chat)
            assertEquals("for a", model.state.value.draft.text)
            assertTrue(model.state.value.messages.isEmpty())
            runCurrent()
            assertEquals("a1", model.state.value.messages.single().id)
            assertEquals("older-a", model.state.value.older)
            verify(api, times(2)).messages("b")
        }

    @Test fun peopleSearchFiltersSelfAndClearsResultsForShortQueries() =
        scenario(initial.copy(page = Page.AddFriend)) { model ->
            `when`(api.call("GET", "users/search", query = mapOf("q" to "team"))).thenReturn(
                JSONObject("""{"items":[{"id":"me"},{"id":"peer","username":"other"}]}"""))
            model.findPeople(" team ")
            advanceTimeBy(249)
            assertTrue(model.state.value.findingPeople)
            verifyNoInteractions(api)
            advanceTimeBy(1)
            runCurrent()
            assertFalse(model.state.value.findingPeople)
            assertEquals(listOf("peer"), model.state.value.friends.map { it.id })
            assertEquals("other", model.state.value.friends.single().name)
            model.findPeople(" a ")
            assertTrue(model.state.value.friends.isEmpty())
            assertFalse(model.state.value.findingPeople)
        }

    @Test fun friendRefreshSeparatesContactsAndPendingDirectionsWithoutDuplicates() =
        scenario { model ->
            `when`(api.call("GET", "friends")).thenReturn(
                JSONObject("""{"items":[{},{"user":{"id":"friend","display_name":"Sam"}}]}"""))
            `when`(api.call("GET", "friends/requests")).thenReturn(JSONObject("""
                {"items":[
                {"id":"old","state":"rejected","direction":"incoming"},
                {"id":"r","state":"pending","direction":"incoming","sender":{"id":"peer","username":"Val"}},
                {"state":"pending","direction":"outgoing","recipient":{"id":"pending"}},
                {"state":"pending","direction":"outgoing","recipient":{"id":"pending"}}]}
            """))
            model.refreshFriends()
            model.refreshFriends()
            runCurrent()
            assertEquals("Sam", model.state.value.contacts.single().name)
            assertEquals("r", model.state.value.requests.single().id)
            assertEquals("Val", model.state.value.requests.single().sender.name)
            assertEquals(setOf("pending"), model.state.value.pendingFriends)
            verify(api).call("GET", "friends")
            verify(api).call("GET", "friends/requests")
        }

    @Test fun sharedAttachmentLookupRejectsOtherConversationsAndDistinguishesGoneFromOffline() =
        scenario { model ->
            `when`(api.call("GET", "messages/other")).thenReturn(
                JSONObject("""{"id":"other","direct_conversation_id":"b","attachments":[]}"""))
            `when`(api.call("GET", "messages/gone")).thenAnswer { throw HttpFailure(404, "gone") }
            `when`(api.call("GET", "messages/failed")).thenAnswer { throw HttpFailure(500, "down") }
            `when`(api.call("GET", "messages/offline")).thenAnswer { throw IOException("offline") }
            assertNull(model.sharedAttachments("other"))
            assertEquals(emptyList<Attachment>(), model.sharedAttachments("gone"))
            assertNull(model.sharedAttachments("failed"))
            assertNull(model.sharedAttachments("offline"))
        }

    @Test fun jumpingToAnUnloadedSearchHitMergesChronologicallyAndIgnoresStaleCompletion() =
        scenario(initial.copy(messages = listOf(message("visible")))) { model ->
            `when`(api.call("GET", "messages/old")).thenReturn(
                JSONObject("""{"id":"old","created_at":"2026-01-01T09:00:00Z"}"""))
            model.jump("old")
            runCurrent()
            assertEquals(listOf("old", "visible"), model.state.value.messages.map { it.id })
            model.jump("visible")
            runCurrent()
            model.finishJump("old")
            assertEquals("visible", model.state.value.searchTarget)
            model.finishJump("visible")
            assertTrue(model.state.value.searchTarget.isEmpty())
            verify(api, never()).call("GET", "messages/visible")
        }

    @Test fun invalidCredentialsDoNotCallTheServerAndNetworkFailureReleasesTheForm() =
        scenario(initial.copy(user = null)) { model ->
            model.signIn(" ", "input", false, false)
            model.signIn("alice", "", false, false)
            assertFalse(model.state.value.busy)
            verifyNoInteractions(api)
            `when`(api.signIn("alice", "input", false, false)).thenAnswer { throw IOException("offline") }
            model.signIn("alice", "input", false, false)
            model.signIn("alice", "input", false, false)
            assertTrue(model.state.value.busy)
            runCurrent()
            assertFalse(model.state.value.busy)
            assertNull(model.state.value.user)
            assertEquals("offline", model.state.value.notice)
            verify(api).signIn("alice", "input", false, false)
        }

    @Test fun deletingLoadedMessageClearsSensitiveFieldsAndInvalidatesSharedMedia() {
        val doomed = message("remove", "private").copy(
            attachments = listOf(Attachment("u", "secret.txt", "text/plain", 5, "digest")),
            reactions = listOf(MessageReaction("!", "other")), quote = "quoted", pinned = true
        )
        val keep = message("keep")
        val results = listOf(SearchHit("remove", "private", ""), SearchHit("keep", "keep", ""))
        scenario(initial.copy(messages = listOf(doomed, keep), search = results)) { model ->
            `when`(api.call("DELETE", "messages/remove")).thenReturn(JSONObject())
            model.delete(doomed)
            runCurrent()
            assertEquals(listOf(message("remove", "").copy(deleted = true), keep), model.state.value.messages)
            assertEquals(listOf(results.last()), model.state.value.search)
            assertEquals(1L, model.attachmentChanges.value)
            assertEquals(emptyList<Attachment>(), model.sharedAttachments("remove"))
            model.delete(doomed)
            runCurrent()
            verify(api).call("DELETE", "messages/remove")
            assertEquals(1L, model.attachmentChanges.value)
        }
    }

    @Test fun reactionUsesCurrentMembershipAndRejectsAnOlderSnapshot() {
        val displayed = message("m")
        val latest = displayed.copy(reactionsRevision = 3, reactions = listOf(MessageReaction("!", me.id)))
        scenario(initial.copy(messages = listOf(latest))) { model ->
            `when`(api.call("GET", "messages/m")).thenReturn(
                JSONObject("""{"id":"m","reactions_revision":2,"reactions":[]}"""),
                JSONObject("""{"id":"m","reactions_revision":4,"reactions":[],"content":"stale"}""")
            )
            model.react(displayed, "!")
            runCurrent()
            assertEquals(latest, model.state.value.messages.single())
            model.react(displayed, "!")
            runCurrent()
            assertEquals(displayed.copy(reactionsRevision = 4), model.state.value.messages.single())
            verify(api, times(2)).setMessageReaction("m", "!", remove = true)
        }
    }

    @Test fun pinAndUnpinOnlyChangeTheTargetRow() {
        val first = message("one")
        val second = message("two")
        scenario(initial.copy(messages = listOf(first, second))) { model ->
            `when`(api.call("PUT", "messages/two/pin")).thenReturn(JSONObject())
            `when`(api.call("DELETE", "messages/two/pin")).thenReturn(JSONObject())
            model.pin(second)
            runCurrent()
            assertEquals(listOf(first, second.copy(pinned = true)), model.state.value.messages)
            model.pin(model.state.value.messages.last())
            runCurrent()
            assertEquals(listOf(first, second), model.state.value.messages)
            verify(api).call("PUT", "messages/two/pin")
            verify(api).call("DELETE", "messages/two/pin")
        }
    }

    @Test fun viewerDeletesItsOwnCopyWhenVideoChangesButLeavesSiblingFilesAlone() {
        val video = Attachment("01234567-89ab-cdef-0123-456789abcdef", "video.mp4", "video/mp4", 3, "d")
        val other = video.copy(id = "abcdef01-2345-6789-abcd-ef0123456789")
        val existing = folder.newFile().also { it.writeText("old") }
        val sibling = folder.newFile().also { it.writeText("keep") }
        scenario(initial.copy(media = MediaFile(video, existing))) { model ->
            assertEquals(existing, model.videoFile(video))
            model.open(other)
            assertFalse(existing.exists())
            assertEquals(MediaFile(other), model.state.value.media)
            val failure = runCatching { model.videoFile(video) }.exceptionOrNull()
            assertTrue(failure is kotlinx.coroutines.CancellationException)
            model.closeMedia()
            assertNull(model.state.value.media)
            assertEquals("keep", sibling.readText())
            verifyNoInteractions(api)
        }
    }

    @Test fun failedSendReusesTheUploadedAttachmentAndReleasesItOnlyAfterConfirmation() {
        val local = folder.newFile().also { it.writeText("staged") }
        val staged = StagedFile(local, "sample.txt", "text/plain", "digest")
        val draft = Draft(files = listOf(staged))
        scenario(initial.copy(draft = draft)) { model ->
            `when`(api.upload("a", staged)).thenReturn("upload")
            `when`(api.send("a", "", "", listOf("upload"), draft.nonce))
                .thenAnswer { throw IOException("offline") }.thenReturn(message("sent"))
            model.send()
            runCurrent()
            assertEquals("staged", local.readText())
            assertEquals(draft, model.state.value.draft)
            assertEquals("offline", model.state.value.notice)
            model.send()
            runCurrent()
            verify(api).upload("a", staged)
            verify(api, times(2)).send("a", "", "", listOf("upload"), draft.nonce)
            assertFalse(local.exists())
            assertTrue(model.state.value.draft.files.isEmpty())
            assertEquals("sent", model.state.value.messages.single().id)
        }
    }
}
