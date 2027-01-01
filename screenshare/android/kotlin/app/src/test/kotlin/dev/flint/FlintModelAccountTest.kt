package dev.flint

import android.app.Application
import android.net.Uri
import androidx.lifecycle.viewModelScope
import java.io.File
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.*
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@OptIn(ExperimentalCoroutinesApi::class)
class FlintModelAccountTest {
    private val app get() = RuntimeEnvironment.getApplication()
    private val appearance get() = app.getSharedPreferences("appearance", 0)
    private val me = Person("me", "alex", "Alex", "", "")
    private val sam = Person("sam", "sam", "Sam", "", "")
    private val pat = Person("pat", "pat", "Pat", "", "")
    private val chat = Conversation("a", sam)
    private val initial = FlintState(user = me, active = chat, conversations = listOf(chat),
        page = Page.Chats, restoring = false)
    private val events = MutableSharedFlow<RealtimeEvent>()
    private val uploads = mutableListOf<StagedFile>()
    private val requests = mutableListOf<Pair<String, JSONObject?>>()
    private var respond: (String, JSONObject?) -> JSONObject = { _, _ -> JSONObject() }
    private val api = mock(OrbitApi::class.java) { call ->
        when (call.method.name) {
            "upload" -> {
                assertEquals("", call.arguments[0])
                assertEquals("avatar", call.arguments[2])
                assertEquals(41L, call.arguments[3])
                val staged = call.getArgument<StagedFile>(1)
                assertEquals("sample", staged.file.readText())
                uploads.add(staged)
                "upload"
            }
            "events" -> events
            "callList" -> emptyList<CallInvite>()
            "call" -> {
                val route = "${call.arguments[0]} ${call.arguments[1]}"
                val body = call.getArgument<JSONObject?>(2)
                requests.add(route to body)
                respond(route, body)
            }
            else -> RETURNS_DEFAULTS.answer(call)
        }
    }

    private fun scenario(state: FlintState = initial, test: suspend TestScope.(FlintModel) -> Unit) = runTest {
        appearance.edit().putBoolean("backgroundMessages", false).apply()
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            val model = FlintModel(app, state, api)
            try {
                test(model)
            } finally {
                model.viewModelScope.coroutineContext[Job]!!.cancelAndJoin()
                MessageChecks.detach(app, api)
            }
        } finally { Dispatchers.resetMain() }
    }

    @Test fun rememberedLoginConnectsAndSignOutClearsPrivateStateAndClosesSocket() =
        scenario(FlintState(restoring = false)) { model ->
            `when`(api.signIn(" alex ", "example", true, false)).thenReturn(me)
            model.signIn(" alex ", "example", remember = true, register = false)
            runCurrent()
            assertEquals(me, model.state.value.user)
            assertFalse(model.state.value.busy)
            assertTrue(model.rememberSession)
            assertEquals("alex", model.rememberedIdentifier)
            assertEquals(1, events.subscriptionCount.value)
            model.signOut()
            assertNull(model.state.value.user)
            assertTrue(model.state.value.busy)
            runCurrent()
            verify(api).signOut()
            assertEquals(0, events.subscriptionCount.value)
            assertFalse(model.state.value.busy)
            assertEquals("alex", model.rememberedIdentifier)
        }

    @Test fun registrationOptOutForgetsPreviouslyRememberedIdentityAndOpensSession() =
        scenario(FlintState(restoring = false)) { model ->
            appearance.edit().putString("loginIdentifier", "previous").putBoolean("rememberSession", true).apply()
            `when`(api.signIn("alex", "example", false, true)).thenReturn(me)
            model.signIn("alex", "example", remember = false, register = true)
            runCurrent()
            assertEquals(me, model.state.value.user)
            assertFalse(model.rememberSession)
            assertEquals("", model.rememberedIdentifier)
            assertFalse(appearance.all.containsValue("example"))
            assertEquals(1, events.subscriptionCount.value)
        }

    @Test fun restoreStartsAConnectionWithoutReplacingLoginPreferences() =
        scenario(FlintState(restoring = true)) { model ->
            appearance.edit().putString("loginIdentifier", "saved").apply()
            `when`(api.restore()).thenReturn(me)
            model.restore().join()
            runCurrent()
            assertEquals(me, model.state.value.user)
            assertFalse(model.state.value.restoring)
            assertEquals("saved", model.rememberedIdentifier)
            assertEquals(1, events.subscriptionCount.value)
            verify(api).callList()
        }

    @Test fun missingSessionDiscardsPreviousAccountsBackgroundChecksWithoutOpeningASocket() =
        scenario(FlintState(restoring = true)) { model ->
            val checks = app.getSharedPreferences("message-checks", 0)
            checks.edit().putString("account", "previous").putString("message:a", "old").apply()
            `when`(api.restore()).thenReturn(null)
            model.restore().join()
            assertFalse(model.state.value.restoring)
            assertNull(model.state.value.user)
            assertTrue(checks.all.isEmpty())
            verify(api, never()).events()
        }

    @Test fun logoutDropsPrivateCollectionsAndFilesEvenWhenRevocationFails() {
        val viewer = File.createTempFile("viewer-", ".media", app.cacheDir).apply { writeText("private") }
        val item = Attachment("item", "photo.jpg", "image/jpeg", 7, "")
        val message = ChatMessage("m", me.id, "private", "2026-01-01T10:00:00Z", false, "", "",
            emptyList(), emptyList(), false)
        val state = initial.copy(messages = listOf(message), media = MediaFile(item, viewer),
            online = true, search = listOf(SearchHit("m", "private", "")), contacts = listOf(sam),
            requests = listOf(FriendRequest("one", pat)), sending = setOf("b"), importing = setOf("b"),
            pendingFriends = setOf(pat.id), older = "cursor", theme = ThemeMode.Dark)
        scenario(state) { model ->
            val source = File.createTempFile("source-", ".txt", app.cacheDir).apply { writeText("draft") }
            model.stage(listOf(Uri.fromFile(source)))
            val staged = model.state.first { !it.importingHere }.draft.files.single()
            assertEquals("draft", staged.file.readText())
            `when`(api.signOut()).thenAnswer { throw IOException("revocation unavailable") }
            model.signOut()
            val cleared = model.state.value
            assertNull(cleared.user)
            assertNull(cleared.active)
            assertFalse(cleared.online)
            assertTrue(cleared.messages.isEmpty())
            assertTrue(cleared.search.isEmpty())
            assertTrue(cleared.contacts.isEmpty())
            assertTrue(cleared.requests.isEmpty())
            assertTrue(cleared.pendingFriends.isEmpty())
            assertTrue(cleared.draft.files.isEmpty())
            assertTrue(cleared.importing.isEmpty())
            assertTrue(cleared.sending.isEmpty())
            assertEquals("", cleared.older)
            assertNull(cleared.media)
            assertFalse(viewer.exists())
            assertFalse(staged.file.exists())
            assertEquals("draft", source.readText())
            assertEquals(Page.Home, cleared.page)
            assertEquals(ThemeMode.Dark, cleared.theme)
            runCurrent()
            assertFalse(model.state.value.busy)
            assertNull(model.state.value.user)
            assertEquals("revocation unavailable", model.state.value.notice)
        }
    }

    @Test fun logoutInvalidatesPendingFriendResponseAndStopsTheFollowUpRefresh() =
        scenario(initial.copy(requests = listOf(FriendRequest("one", sam)))) { model ->
            val request = model.state.value.requests.single()
            respond = { route, _ ->
                if (route == "POST friends/requests/one/accept") model.signOut()
                JSONObject()
            }
            model.respondToFriend(request, accept = true)
            runCurrent()
            assertEquals(listOf("POST friends/requests/one/accept"), requests.map { it.first })
            assertTrue(model.state.value.contacts.isEmpty())
            assertTrue(model.state.value.requests.isEmpty())
            assertNull(model.state.value.user)
        }

    @Test fun newFriendRequestIsDeduplicatedBothWhileSendingAndWhilePending() = scenario { model ->
        model.addFriend(sam)
        model.addFriend(sam)
        assertEquals(setOf("sam"), model.state.value.addingFriends)
        runCurrent()
        model.addFriend(sam)
        runCurrent()
        val (route, body) = requests.single()
        assertEquals("POST friends/requests", route)
        assertEquals("sam", body!!.getString("recipient_id"))
        assertTrue(model.state.value.addingFriends.isEmpty())
        assertEquals(setOf("sam"), model.state.value.pendingFriends)
    }

    @Test fun failedFriendRequestAllowsRetryWithoutCreatingPhantomPendingState() = scenario { model ->
        respond = { _, _ -> throw HttpFailure(403, "not allowed") }
        model.addFriend(pat)
        runCurrent()
        assertTrue(model.state.value.addingFriends.isEmpty())
        assertTrue(model.state.value.pendingFriends.isEmpty())
        assertEquals("not allowed", model.state.value.notice)
        respond = { _, _ -> JSONObject() }
        model.addFriend(pat)
        runCurrent()
        assertEquals(setOf("pat"), model.state.value.pendingFriends)
        assertEquals("Friend request sent.", model.state.value.notice)
        assertEquals(2, requests.size)
    }

    @Test fun acceptingRequestKeepsContactWhenTheImmediateRefreshFails() {
        val incoming = FriendRequest("one", sam)
        val unrelated = FriendRequest("two", pat)
        scenario(initial.copy(requests = listOf(incoming, unrelated))) { model ->
            respond = { route, _ ->
                if (route == "GET friends") throw IOException("refresh failed")
                JSONObject()
            }
            model.respondToFriend(incoming, accept = true)
            runCurrent()
            assertEquals(listOf("POST friends/requests/one/accept", "GET friends"), requests.map { it.first })
            assertEquals(listOf(sam), model.state.value.contacts)
            assertEquals(listOf(unrelated), model.state.value.requests)
            assertEquals("refresh failed", model.state.value.notice)
        }
    }

    @Test fun rejectionCanBeRetriedAfterFailureAndNeverAddsTheSenderToContacts() {
        val incoming = FriendRequest("two", pat)
        scenario(initial.copy(requests = listOf(incoming))) { model ->
            respond = { _, _ -> throw IOException("offline") }
            model.respondToFriend(incoming, accept = false)
            runCurrent()
            assertEquals(listOf(incoming), model.state.value.requests)
            assertEquals("offline", model.state.value.notice)
            respond = { _, _ -> JSONObject() }
            model.respondToFriend(incoming, accept = false)
            runCurrent()
            assertEquals(listOf("POST friends/requests/two/reject", "POST friends/requests/two/reject",
                "GET friends", "GET friends/requests"), requests.map { it.first })
            assertTrue(model.state.value.contacts.isEmpty())
            assertTrue(model.state.value.requests.isEmpty())
        }
    }

    @Test fun serverDenialCannotSwitchToAPrivateConversationOrClearTheCurrentDraft() = scenario { model ->
        respond = { _, _ -> throw HttpFailure(403, "request friendship first") }
        model.type("unfinished")
        val draft = model.state.value.draft
        model.openConversation(pat).join()
        assertEquals("POST direct-conversations", requests.single().first)
        assertEquals("pat", requests.single().second!!.getString("participant_id"))
        assertEquals(chat, model.state.value.active)
        assertEquals(draft, model.state.value.draft)
        assertEquals("request friendship first", model.state.value.notice)
    }

    @Test fun newlyCreatedConversationLoadsHistoryAndIsReusedWhenReturningToTheSamePerson() =
        scenario(initial.copy(page = Page.AddFriend)) { model ->
            respond = { route, _ -> if (route == "POST direct-conversations") JSONObject().put("id", "b") else JSONObject() }
            `when`(api.messages("b")).thenReturn(MessagePage(emptyList(), "history"))
            model.openConversation(pat)
            runCurrent()
            model.openConversation(pat)
            runCurrent()
            assertEquals(Page.Chats, model.state.value.page)
            assertEquals(Conversation("b", pat), model.state.value.active)
            assertEquals(listOf("b", "a"), model.state.value.conversations.map { it.id })
            assertEquals("history", model.state.value.older)
            assertEquals(1, requests.count { it.first == "POST direct-conversations" })
            verify(api).messages("b")
        }

    @Test fun profilePatchTrimsFieldsAndUsesServerCanonicalValues() = scenario { model ->
        respond = { _, _ -> JSONObject("""
            {"id":"me","username":"alex","display_name":"Alex S.","status_text":"online",
             "presence_preference":"friends","pill_style":2,"accent_color":"#FF8800","pill_secondary_color":"#000011"}
        """) }
        model.updateProfile(" Alex ", " online ", "friends", 2, "#FF8800", "#000011").join()
        val (route, payload) = requests.single()
        assertEquals("PATCH users/me", route)
        assertEquals("Alex", payload!!.getString("display_name"))
        assertEquals("online", payload.getString("status_text"))
        assertEquals("friends", payload.getString("presence_preference"))
        assertEquals(2, payload.getInt("pill_style"))
        assertEquals("#FF8800", payload.getString("accent_color"))
        assertEquals("#000011", payload.getString("pill_secondary_color"))
        assertEquals(me.copy(name = "Alex S.", status = "online", pillStyle = 2,
            accent = "#FF8800", secondary = "#000011"), model.state.value.user)
        assertEquals("Profile saved.", model.state.value.notice)
    }

    @Test fun malformedProfileResponsePreservesCurrentUserAndBlankColorsAreOmitted() = scenario { model ->
        model.updateProfile("Changed", "status", "friends", 1, " ", "").join()
        val payload = requests.single().second!!
        assertFalse(payload.has("accent_color"))
        assertFalse(payload.has("pill_secondary_color"))
        assertEquals(me, model.state.value.user)
        assertEquals("Unable to complete that action.", model.state.value.notice)
    }

    @Test fun themeAndAccentPreferencesRetireTheLegacyPaletteAndRestoreSystemIcon() =
        scenario(initial.copy(legacyPalette = listOf(1L, 2L))) { model ->
            appearance.edit().putString("legacyPalette", "1,2").apply()
            model.changeAccent(3)
            assertFalse(appearance.contains("legacyPalette"))
            assertNull(model.state.value.legacyPalette)
            assertEquals(3, appearance.getInt("swatches", -1))
            assertEquals(3, model.state.value.swatches)
            assertFalse(model.state.value.systemLauncherIcon)
            model.changeTheme(ThemeMode.Dark)
            assertEquals("Dark", appearance.getString("theme", null))
            assertFalse(appearance.getBoolean("systemLauncherIcon", true))
            model.changeTheme(ThemeMode.System)
            assertEquals(ThemeMode.System, model.state.value.theme)
            assertTrue(appearance.getBoolean("systemLauncherIcon", false))
            assertTrue(model.state.value.systemLauncherIcon)
        }

    @Test fun inputOutputAndCaptureSettingsStayIndependentAndPersistWithoutAnActiveCall() = scenario { model ->
        model.setVolume(35f, input = true)
        model.setVolume(76f, input = false)
        model.setCaptureAudio(true)
        assertEquals(35f, model.state.value.inputVolume, 0f)
        assertEquals(76f, model.state.value.volume, 0f)
        assertTrue(model.state.value.captureAudio)
        assertEquals(35f, appearance.getFloat("inputVolume", -1f), 0f)
        assertEquals(76f, appearance.getFloat("volume", -1f), 0f)
        assertTrue(appearance.getBoolean("captureAudio", false))
        model.setCaptureAudio(false)
        assertFalse(appearance.getBoolean("captureAudio", true))
        assertFalse(model.state.value.captureAudio)
        verifyNoInteractions(api)
    }

    @Test fun changingNotificationPermissionRemovesTheScheduledJobAndPreviousAccountMarkers() = scenario { model ->
        val scheduler = app.getSystemService(android.app.job.JobScheduler::class.java)
        val notifications = app.getSystemService(android.app.NotificationManager::class.java)
        val shadow = org.robolectric.Shadows.shadowOf(notifications)
        val checks = app.getSharedPreferences("message-checks", 0)
        appearance.edit().putBoolean("rememberSession", true).apply()
        model.setKeepChatConnected(false)
        shadow.setNotificationsEnabled(true)
        model.setBackgroundMessages(true)
        assertTrue(model.backgroundMessages)
        assertFalse(model.keepChatConnected)
        val job = requireNotNull(scheduler.getPendingJob(MessageChecks.JOB))
        assertTrue(job.isPersisted)
        assertEquals(android.app.job.JobInfo.NETWORK_TYPE_ANY, job.networkType)
        assertEquals("me", checks.getString("account", null))
        shadow.setNotificationsEnabled(false)
        model.syncBackgroundMessages()
        assertNull(scheduler.getPendingJob(MessageChecks.JOB))
        assertTrue(checks.all.isEmpty())
        shadow.setNotificationsEnabled(true)
        model.setBackgroundMessages(false)
        assertFalse(model.backgroundMessages)
        assertNull(scheduler.getPendingJob(MessageChecks.JOB))
    }

    @Test fun profilePhotoAndBannerUseSeparateFieldsAndNeverKeepTheStagedUpload() = scenario { model ->
        val source = File.createTempFile("photo-", ".jpg", app.cacheDir).apply { writeText("sample") }
        `when`(api.authenticationGeneration()).thenReturn(41L)
        respond = { _, _ -> JSONObject("""{"id":"me","avatar_storage_id":"face","banner_storage_id":"background"}""") }
        for (banner in listOf(false, true)) {
            model.updatePhoto(Uri.fromFile(source), banner).join()
            val (route, body) = requests.last()
            assertEquals("PATCH users/me", route)
            assertEquals(1, body!!.length())
            assertEquals("upload", body.getString(if (banner) "banner_upload_id" else "avatar_upload_id"))
            assertEquals("face", model.state.value.user?.avatar)
            assertEquals("background", model.state.value.user?.banner)
            assertEquals("Profile photo saved.", model.state.value.notice)
            assertFalse(uploads.last().file.exists())
        }
        assertEquals(2, uploads.size)
        assertEquals("sample", source.readText())
    }

    @Test fun changedSessionAfterUploadCannotPatchTheNewAccountsAvatar() = scenario { model ->
        val source = File.createTempFile("photo-", ".jpg", app.cacheDir).apply { writeText("sample") }
        `when`(api.authenticationGeneration()).thenReturn(41L, 41L, 42L)
        model.updatePhoto(Uri.fromFile(source), banner = false).join()
        assertFalse(uploads.single().file.exists())
        assertTrue(requests.isEmpty())
        assertEquals(me, model.state.value.user)
        assertEquals("", model.state.value.notice)
    }

    @Test fun changedSessionWhilePatchingCannotReplaceCurrentProfileWithStaleServerResponse() = scenario { model ->
        val source = File.createTempFile("photo-", ".jpg", app.cacheDir).apply { writeText("sample") }
        `when`(api.authenticationGeneration()).thenReturn(41L, 41L, 41L, 42L)
        respond = { _, _ -> JSONObject("""{"id":"previous","avatar_storage_id":"stale"}""") }
        model.updatePhoto(Uri.fromFile(source), banner = false).join()
        assertFalse(uploads.single().file.exists())
        assertEquals("PATCH users/me", requests.single().first)
        assertEquals(me, model.state.value.user)
        assertEquals("", model.state.value.notice)
    }
}
