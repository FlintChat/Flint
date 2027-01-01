package dev.flint

import android.app.Application
import androidx.lifecycle.viewModelScope
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.test.*
import org.json.JSONArray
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
class FlintModelCallsTest {
    private val me = Person("me", "alex", "Alex", "", "")
    private val chat = Conversation("a", Person("sam", "sam", "Sam", "", ""))
    private val initial = FlintState(user = me, conversations = listOf(chat), restoring = false)
    private val incoming = CallInvite("incoming", "b", "pat", "ringing")
    private val active = CallInvite("current", "a", "me", "accepted")
    private data class Command(val chat: String, val id: String, val action: String)
    private val grants = mutableListOf<Pair<String, List<String>>>()
    private val commands = mutableListOf<Command>()
    private val media = mutableListOf<Pair<String, JSONObject>>()
    private var invitations = emptyList<CallInvite>()
    private var handle: (Command) -> CallInvite = { CallInvite(it.id, it.chat, me.id, "ringing") }
    private var grant = JSONObject().put("server_url", BuildConfig.MEDIA_ORIGIN).put("participant_token", "fixture")
    private var rtcState = JSONObject()
    private var bridge: (String) -> String = { "OK" }
    private var microphone: String? = null
    private val events = MutableSharedFlow<RealtimeEvent>()
    private val api = mock(OrbitApi::class.java) { call ->
        when (call.method.name) {
            "call" -> JSONObject()
            "events" -> events
            "conversations" -> listOf(chat)
            "callList" -> invitations
            "callAction" -> {
                val command = Command(call.getArgument(0), call.getArgument(1), call.getArgument(2))
                commands.add(command)
                handle(command)
            }
            "mediaToken" -> {
                val codecs = call.getArgument<JSONArray>(1)
                grants.add(call.getArgument<String>(0) to (0 until codecs.length()).map(codecs::getString))
                grant
            }
            else -> RETURNS_DEFAULTS.answer(call)
        }
    }
    private val session = mock(CallSession::class.java) { call ->
        when (call.method.name) {
            "request" -> when (val operation = call.getArgument<String>(0)) {
                "rtcCodecs" -> """["h264","vp9"]"""
                "rtcState" -> rtcState.toString()
                else -> {
                    media.add(operation to JSONObject(call.getArgument<String>(1)))
                    bridge(operation)
                }
            }
            else -> RETURNS_DEFAULTS.answer(call)
        }
    }

    private fun scenario(state: FlintState = initial, test: suspend TestScope.(FlintModel) -> Unit) = runTest {
        val app = RuntimeEnvironment.getApplication()
        app.getSharedPreferences("appearance", 0).edit().putBoolean("backgroundMessages", false).apply()
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            mockConstruction(CallSounds::class.java).use {
                mockConstruction(IncomingCallNotifier::class.java).use {
                    val model = FlintModel(app, state, api)
                    // Replace only this model's media boundary. Never touch the process CallSession singleton.
                    FlintModel::class.java.getDeclaredField("calls\$delegate").apply {
                        isAccessible = true
                        set(model, lazyOf(session))
                    }
                    `when`(session.phoneMicId()).thenAnswer { microphone }
                    try {
                        test(model)
                    } finally {
                        model.viewModelScope.coroutineContext[Job]!!.cancelAndJoin()
                        MessageChecks.visibility(false)
                    }
                }
            }
        } finally { Dispatchers.resetMain() }
    }

    private fun TestScope.foreground(model: FlintModel) {
        model.setForeground(true)
        runCurrent()
        assertEquals(1, events.subscriptionCount.value)
    }

    @Test fun outgoingConnectionSendsCodecGrantAndWaitsForBridgeStateBeforeReportingConnected() = scenario { model ->
        foreground(model)
        handle = { CallInvite(it.id, it.chat, me.id, "accepted") }
        microphone = "phone"
        model.startCall(chat)
        model.startCall(chat)
        val id = model.state.value.call!!.id
        assertEquals("Calling Sam…", model.state.value.callStatus)
        runCurrent()
        assertEquals(listOf(Command("a", id, "start")), commands)
        assertEquals("Connecting…", model.state.value.callStatus)
        assertFalse(model.state.value.connected)
        assertEquals(listOf("a" to listOf("h264", "vp9")), grants)
        val (operation, connect) = media.single()
        assertEquals("rtcConnect", operation)
        assertEquals(id, connect.getString("id"))
        assertEquals(BuildConfig.MEDIA_ORIGIN, connect.getString("url"))
        assertTrue(connect.getBoolean("microphone"))
        assertEquals("phone", connect.getString("device"))
        rtcState = JSONObject("""{"connected":true,"microphoneEnabled":true,
            "camera":{"phase":"starting"},"screen":{"phase":"requested"}}""")
        advanceTimeBy(450)
        assertFalse(model.state.value.connected)
        runCurrent()
        val state = model.state.value
        assertTrue(state.connected)
        assertFalse(state.muted)
        assertTrue(state.camera)
        assertTrue(state.sharing)
        assertEquals("Connected", state.callStatus)
    }

    @Test fun busyResponseClearsOutgoingCallAndLetsTheNextAttemptProceed() = scenario { model ->
        foreground(model)
        handle = { throw HttpFailure(409, "line busy") }
        model.startCall(chat)
        val first = model.state.value.call!!.id
        runCurrent()
        verify(session).end(first)
        assertNull(model.state.value.call)
        assertEquals("", model.state.value.callStatus)
        assertEquals("line busy", model.state.value.notice)
        assertTrue(media.isEmpty())
        handle = { CallInvite(it.id, it.chat, me.id, "ringing") }
        model.startCall(chat)
        runCurrent()
        assertNotEquals(first, model.state.value.call!!.id)
        assertEquals("ringing", model.state.value.call!!.state)
        assertEquals(2, commands.size)
    }

    @Test fun startingAnotherCallDeclinesAnIncomingInviteEvenWhenDeclineFails() =
        scenario(initial.copy(incoming = incoming)) { model ->
            handle = {
                if (it.action == "decline") throw IOException("already closed")
                CallInvite(it.id, it.chat, me.id, "ringing")
            }
            model.startCall(chat)
            assertNull(model.state.value.incoming)
            val id = model.state.value.call!!.id
            runCurrent()
            assertEquals(listOf(Command("b", "incoming", "decline"), Command("a", id, "start")), commands)
            assertEquals(id, model.state.value.call?.id)
            assertEquals("", model.state.value.notice)
        }

    @Test fun missingOutgoingInvitationEndsLocallyWithoutSendingDuplicateHangup() = scenario { model ->
        model.startCall(chat)
        val id = model.state.value.call!!.id
        invitations = listOf(incoming)
        advanceTimeBy(1_800)
        assertEquals(id, model.state.value.call?.id)
        runCurrent()
        assertNull(model.state.value.call)
        verify(session).end(id)
        advanceTimeBy(60_000)
        verify(api).callList()
        assertEquals(listOf(Command("a", id, "start")), commands)
    }

    @Test fun unansweredCallTimesOutAfterThirtyPollsAndReleasesResourcesExactlyOnce() = scenario { model ->
        model.startCall(chat)
        val ringing = model.state.value.call!!
        invitations = listOf(ringing)
        advanceTimeBy(54_000)
        assertEquals(ringing, model.state.value.call)
        verify(api, times(29)).callList()
        runCurrent()
        assertNull(model.state.value.call)
        assertEquals("", model.state.value.callStatus)
        verify(session).end(ringing.id)
        verify(api, times(30)).callList()
        assertEquals(listOf("start", "end"), commands.map { it.action })
        assertTrue(commands.all { it.id == ringing.id })
    }

    @Test fun acceptedDuringPollingConnectsOnceWithoutEnablingAnUnavailableMicrophone() = scenario { model ->
        foreground(model)
        model.startCall(chat)
        val ringing = model.state.value.call!!
        invitations = listOf(incoming, ringing.copy(state = "accepted"))
        advanceTimeBy(1_800)
        assertTrue(media.isEmpty())
        runCurrent()
        assertEquals("accepted", model.state.value.call?.state)
        assertEquals("rtcConnect", media.single().first)
        val payload = media.single().second
        assertEquals(ringing.id, payload.getString("id"))
        assertFalse(payload.getBoolean("microphone"))
        assertEquals("", payload.getString("device"))
        advanceTimeBy(4_000)
        verify(api, times(2)).callList()
        assertEquals(1, media.size)
    }

    @Test fun hangupBeforeStartResponsePreventsLateAcceptanceFromOpeningMedia() = scenario { model ->
        handle = {
            if (it.action == "start") model.endCall()
            CallInvite(it.id, it.chat, me.id, "accepted")
        }
        model.startCall(chat)
        val id = model.state.value.call!!.id
        runCurrent()
        assertNull(model.state.value.call)
        assertEquals(listOf(Command("a", id, "start"), Command("a", id, "end")), commands)
        verify(session).end(id)
        verify(session, never()).request(anyString(), anyString())
        assertTrue(media.isEmpty())
    }

    @Test fun staleDeclineAndExpiryCannotDismissAnotherInvitation() = scenario(initial.copy(incoming = incoming)) { model ->
        model.declineInvitation("old")
        model.expireInvitation("old")
        runCurrent()
        assertEquals(incoming, model.state.value.incoming)
        model.expireInvitation(incoming.id)
        model.answer(true)
        runCurrent()
        assertNull(model.state.value.incoming)
        assertNull(model.state.value.call)
        assertTrue(commands.isEmpty())
        assertTrue(media.isEmpty())
    }

    @Test fun decliningAnInvitationKeepsTheExistingCallAndItsVideoState() =
        scenario(initial.copy(incoming = incoming, call = active, connected = true, camera = true)) { model ->
            model.declineInvitation(incoming.id)
            model.declineInvitation(incoming.id)
            runCurrent()
            assertNull(model.state.value.incoming)
            assertEquals(active, model.state.value.call)
            assertTrue(model.state.value.connected)
            assertTrue(model.state.value.camera)
            assertEquals(listOf(Command("b", incoming.id, "decline")), commands)
            verify(session, never()).end(anyString())
        }

    @Test fun acceptingReleasesThePreviousOwnerEvenIfTheServerCannotEndItAndRefusesTheNextCall() =
        scenario(initial.copy(incoming = incoming, call = active, connected = true, muted = false,
            camera = true, sharing = true, callStatus = "Connected")) { model ->
            handle = {
                if (it.action == "end") throw IOException("old call gone")
                throw HttpFailure(403, "access denied")
            }
            model.answer(true)
            verify(session).end(active.id)
            assertEquals(incoming, model.state.value.call)
            assertFalse(model.state.value.connected)
            assertFalse(model.state.value.camera)
            assertFalse(model.state.value.sharing)
            assertTrue(model.state.value.muted)
            runCurrent()
            verify(session).end(incoming.id)
            assertEquals(listOf(Command("a", active.id, "end"), Command("b", incoming.id, "accept")), commands)
            assertEquals("access denied", model.state.value.notice)
            assertNull(model.state.value.call)
            assertNull(model.state.value.incoming)
            assertTrue(media.isEmpty())
        }

    @Test fun mediaGrantWithAnUnexpectedOriginIsRejectedBeforeConnecting() = scenario { model ->
        foreground(model)
        grant.put("server_url", "wss://untrusted.invalid")
        handle = { CallInvite(it.id, it.chat, me.id, "accepted") }
        model.startCall(chat)
        val id = model.state.value.call!!.id
        runCurrent()
        assertEquals("Untrusted media server", model.state.value.notice)
        assertNull(model.state.value.call)
        verify(session).end(id)
        assertTrue(media.isEmpty())
    }

    @Test fun backgroundAcceptanceDoesNotStartANativeRoom() = scenario(initial.copy(incoming = incoming)) { model ->
        handle = { incoming.copy(state = "accepted") }
        model.answer(true)
        runCurrent()
        assertNull(model.state.value.call)
        verify(session).end(incoming.id)
        assertEquals(listOf(Command("b", incoming.id, "accept")), commands)
        assertEquals("Unable to complete that action.", model.state.value.notice)
        assertTrue(media.isEmpty())
    }

    @Test fun bridgeFailureOnAcceptDropsTheCallAndDoesNotStartPolling() = scenario { model ->
        invitations = listOf(incoming)
        foreground(model)
        assertEquals(incoming, model.state.value.incoming)
        handle = { incoming.copy(state = "accepted") }
        bridge = { "ERROR:No compatible audio route" }
        model.answer(true)
        advanceTimeBy(2_000)
        assertEquals("No compatible audio route", model.state.value.notice)
        assertNull(model.state.value.call)
        verify(session).end(incoming.id)
        verify(session, never()).request("rtcState", incoming.id)
        assertEquals("rtcConnect", media.single().first)
    }

    @Test fun connectionErrorsOverrideConnectedLabelAndRemoteEndStopsThePoller() = scenario { model ->
        foreground(model)
        handle = { CallInvite(it.id, it.chat, me.id, "accepted") }
        model.startCall(chat)
        val id = model.state.value.call!!.id
        rtcState = JSONObject("""{"connected":true,"error":"Recovering","camera":{"phase":"stopped"}}""")
        advanceTimeBy(451)
        assertEquals("Recovering", model.state.value.callStatus)
        assertFalse(model.state.value.camera)
        assertFalse(model.state.value.sharing)
        assertTrue(model.state.value.muted)
        rtcState = JSONObject("""{"error":"Call ended."}""")
        advanceTimeBy(2_000)
        assertNull(model.state.value.call)
        assertFalse(model.state.value.connected)
        assertEquals("", model.state.value.callStatus)
        verify(session, times(2)).request("rtcState", id)
        verify(session).end(id)
        assertEquals(listOf(Command("a", id, "start"), Command("a", id, "end")), commands)
    }

    @Test fun switchingCameraIsLimitedToAnActiveCaptureAndUsesItsCurrentGeneration() =
        scenario(initial.copy(call = active)) { model ->
            model.switchCamera().join()
            rtcState = JSONObject("""{"camera":{"phase":"requested","generation":2}}""")
            model.switchCamera().join()
            assertTrue(media.isEmpty())
            rtcState = JSONObject("""{"camera":{"phase":"active","generation":7}}""")
            model.switchCamera().join()
            assertEquals("rtcCameraSwitch", media.single().first)
            assertEquals(active.id, media.single().second.getString("id"))
            assertEquals(7L, media.single().second.getLong("generation"))
        }

    @Test fun cancelRequestedCameraOrStartingScreenStopsOnlyTheReportedCaptureGeneration() =
        scenario(initial.copy(call = active)) { model ->
            rtcState = JSONObject("""{"camera":{"phase":"requested","generation":4},
                "screen":{"phase":"starting","generation":11}}""")
            model.toggleVideo(camera = true).join()
            model.toggleVideo(camera = false).join()
            assertEquals(listOf("rtcVideoStop", "rtcVideoStop"), media.map { it.first })
            assertEquals(listOf("camera", "screen"), media.map { it.second.getString("source") })
            assertEquals(listOf(4L, 11L), media.map { it.second.getLong("generation") })
            assertTrue(media.all { it.second.getString("id") == active.id })
        }

    @Test fun independentCameraAndScreenStartsUseMonotonicGenerationsAndTheCorrectConstraints() =
        scenario(initial.copy(call = active, captureAudio = true)) { model ->
            rtcState = JSONObject("""{"camera":{"phase":"stopped","generation":9}}""")
            model.toggleVideo(camera = true).join()
            model.toggleVideo(camera = false).join()
            assertEquals(listOf("rtcCaptureRequest", "rtcVideo", "rtcCaptureRequest", "rtcVideo"),
                media.map { it.first })
            assertEquals(listOf(10L, 10L, 11L, 11L), media.map { it.second.getLong("generation") })
            assertEquals("camera", media[0].second.getString("source"))
            assertEquals("screen", media[2].second.getString("source"))
            val camera = media[1].second
            assertTrue(camera.getBoolean("camera"))
            assertEquals("1280x720", camera.getString("resolution"))
            assertEquals(30, camera.getInt("fps"))
            val screen = media[3].second
            assertFalse(screen.getBoolean("camera"))
            assertEquals("source", screen.getString("resolution"))
            assertEquals(60, screen.getInt("fps"))
            assertTrue(screen.getBoolean("captureAudio"))
            assertTrue(media.all { it.second.getString("id") == active.id })
        }

    @Test fun failedCaptureRequestDoesNotStartPublishingAndCanBeRetried() =
        scenario(initial.copy(call = active)) { model ->
            bridge = { "ERROR:Permission denied" }
            model.toggleVideo(camera = false).join()
            assertEquals("Permission denied", model.state.value.notice)
            assertEquals("rtcCaptureRequest", media.single().first)
            assertFalse(model.state.value.sharing)
            bridge = { "OK" }
            model.toggleVideo(camera = false).join()
            assertEquals(listOf("rtcCaptureRequest", "rtcCaptureRequest", "rtcVideo"), media.map { it.first })
            assertEquals(listOf(1L, 2L, 2L), media.map { it.second.getLong("generation") })
        }

    @Test fun muteAndVolumeControlsUseTheActiveCallAndRespectInputAndOutputUnits() =
        scenario(initial.copy(call = active, muted = false)) { model ->
            model.toggleMute().join()
            model.setVolume(35f, input = true)
            model.setVolume(80f, input = false)
            runCurrent()
            assertEquals(listOf("rtcMute", "rtcInputGain", "rtcVolumes"), media.map { it.first })
            assertTrue(media.all { it.second.getString("id") == active.id })
            assertTrue(media[0].second.getBoolean("muted"))
            assertEquals(35, media[1].second.getInt("percent"))
            assertEquals(0.8, media[2].second.getDouble("screen"), 0.0001)
            assertEquals(0.8, media[2].second.getDouble("voice"), 0.0001)
            model.endCall()
            model.toggleMute().join()
            model.toggleVideo(camera = true).join()
            model.switchCamera().join()
            assertEquals(3, media.size)
            assertNull(model.state.value.call)
        }
}
