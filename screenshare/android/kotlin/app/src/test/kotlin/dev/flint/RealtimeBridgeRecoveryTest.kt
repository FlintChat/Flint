package dev.flint

import android.Manifest.permission.RECORD_AUDIO
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager.PERMISSION_DENIED
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.media.AudioDeviceInfo
import io.livekit.android.events.RoomEvent
import io.livekit.android.room.Room
import io.livekit.android.room.participant.LocalParticipant
import io.livekit.android.room.participant.Participant
import io.livekit.android.room.participant.RemoteParticipant
import io.livekit.android.room.track.LocalAudioTrack
import io.livekit.android.room.track.LocalAudioTrackOptions
import io.livekit.android.room.track.Track
import io.livekit.android.room.track.VideoTrack
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.test.*
import livekit.org.webrtc.RTCStats
import livekit.org.webrtc.RTCStatsCollectorCallback
import livekit.org.webrtc.RTCStatsReport
import livekit.org.webrtc.audio.JavaAudioDeviceModule
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.*
import org.junit.Test
import org.mockito.Mockito.*

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class RealtimeBridgeRecoveryTest {
    private val host = mock(RtcHost::class.java)
    private lateinit var bridge: RealtimeBridge

    @After fun cleanup() {
        try {
            if (::bridge.isInitialized) bridge.destroy()
        } finally {
            Dispatchers.resetMain()
        }
    }

    private fun TestScope.create() {
        Dispatchers.setMain(UnconfinedTestDispatcher(testScheduler))
        bridge = RealtimeBridge(host) { listOf("h264", "vp8") }
    }

    private fun TestScope.active(): Room {
        create()
        val room = mock(Room::class.java, RETURNS_DEEP_STUBS)
        val local = mock(LocalParticipant::class.java)
        val module = mock(JavaAudioDeviceModule::class.java)
        `when`(room.localParticipant).thenReturn(local)
        `when`(room.lkObjects.audioDeviceModule).thenReturn(module)
        `when`(room.remoteParticipants).thenReturn(emptyMap())
        // Install the same SDK boundary as MediaIsolationTest without opening a native connection.
        for ((key, value) in listOf("room" to room, "connected" to true, "id" to "call")) {
            bridge.javaClass.getDeclaredField(key).apply { isAccessible = true }.set(bridge, value)
        }
        return room
    }

    private fun state(id: String = "call") = JSONObject(bridge.request("rtcState", id))

    private fun startWithPermissionPending() {
        `when`(host.checkSelfPermission(RECORD_AUDIO)).thenReturn(PERMISSION_DENIED)
        assertEquals("OK", bridge.request("rtcConnect",
            """{"id":"call","url":"fixture","token":"fixture","microphone":true,"inputVolume":36}"""))
    }

    @Test fun connectionTimesOutAtSixtySecondsAndLatePermissionCannotStartMedia() = runTest {
        create()
        startWithPermissionPending()
        verify(host).requestPermissions(arrayOf(RECORD_AUDIO), 75)
        assertEquals(36.0, state().getDouble("inputGainPercent"), 0.0)
        advanceTimeBy(59_999)
        runCurrent()
        assertEquals("", state().getString("error"))
        advanceTimeBy(1)
        runCurrent()
        assertEquals("Microphone permission was denied or timed out.", state().getString("error"))
        `when`(host.checkSelfPermission(RECORD_AUDIO)).thenReturn(PERMISSION_GRANTED)
        bridge.microphonePermissionResult()
        advanceUntilIdle()
        assertFalse(state().getBoolean("connected"))
        assertFalse(state().getBoolean("microphoneEnabled"))
        verify(host, never()).stopMicrophoneForCall()
        verify(host, never()).applicationContext
    }

    @Test fun closingPendingConnectionInvalidatesPermissionAndKeepsCallEndedState() = runTest {
        create()
        startWithPermissionPending()
        assertEquals("ERROR:Wait for the media connection.", bridge.request("rtcCameraSwitch", "call"))
        assertEquals("OK", bridge.request("rtcClose", "call"))
        `when`(host.checkSelfPermission(RECORD_AUDIO)).thenReturn(PERMISSION_GRANTED)
        bridge.microphonePermissionResult()
        advanceUntilIdle()
        assertEquals("Call ended.", state().getString("error"))
        assertFalse(state().getBoolean("microphoneEnabled"))
        assertEquals(0, state("other").length())
        verify(host, never()).stopMicrophoneForCall()
        verify(host, never()).applicationContext
    }

    @Test fun disconnectedCallRejectsUnmuteAndNewCaptureButKeepsInputGainConfigurable() = runTest {
        val room = active()
        `when`(room.localParticipant.setMicrophoneEnabled(false)).thenReturn(true)
        bridge.reconnecting()
        assertEquals("ERROR:Call is disconnected.", bridge.request("rtcMute", """{"id":"call","muted":false}"""))
        assertEquals("ERROR:Call is disconnected.", bridge.request("rtcCaptureRequest", "call"))
        assertEquals("OK", bridge.request("rtcInputGain", """{"id":"call","percent":24}"""))
        bridge.reconnected()
        assertTrue(state().getBoolean("connected"))
        assertEquals(24.0, state().getDouble("inputGainPercent"), 0.0)
        verify(host, never()).requireForeground("call")
        verify(room, never()).disconnect()
    }

    @Test fun malformedCaptureAndUnknownCommandsCannotMutateAnActiveCall() = runTest {
        active()
        for (command in listOf("rtcVideoStop", "rtcCaptureRequest")) {
            assertEquals("ERROR:Capture source is required.",
                bridge.request(command, """{"id":"call","source":"audio","generation":5}"""))
        }
        assertEquals("ERROR:Unknown RTC action.", bridge.request("rtcUnknown", "call"))
        assertEquals(0L, state().getJSONObject("screen").getLong("generation"))
        assertEquals(0L, state().getJSONObject("camera").getLong("generation"))
        assertTrue(bridge.isConnected())
    }

    private fun screen(generation: Int, audio: Boolean = false): String {
        assertEquals("OK", bridge.request("rtcCaptureRequest",
            """{"id":"call","source":"screen","generation":$generation}"""))
        return bridge.request("rtcVideo", """{"id":"call","camera":false,"generation":$generation,
            "resolution":"640x360","fps":30,"bitrate":800000,"codec":"h264","captureAudio":$audio}""")
    }

    @Test fun codecMismatchAcrossPeersFailsBeforeAskingForProjection() = runTest {
        val room = active()
        fun peer(codec: String) = mock(RemoteParticipant::class.java).also {
            `when`(it.attributes).thenReturn(mapOf("orbitchat_video_receive_codecs" to codec))
        }
        val receivers = mapOf(Participant.Identity("one") to peer("vp8"), Participant.Identity("two") to peer("h264"))
        `when`(room.remoteParticipants).thenReturn(receivers)
        assertEquals("ERROR:No confirmed common codec. Select H.264 or update the receiver.", screen(1))
        assertEquals("failed", state().getJSONObject("screen").getString("phase"))
        verify(host, never()).requestRtcShare(anyString(), anyLong())
        `when`(room.remoteParticipants).thenReturn(receivers.filterKeys { it == Participant.Identity("one") })
        `when`(room.localParticipant.setScreenShareEnabled(false)).thenReturn(true)
        `when`(host.requestRtcShare("call", 2)).thenReturn(true)
        assertEquals("OK", screen(2))
        assertEquals("Requested codec is unavailable; using VP8.", state().getString("fallback"))
        verify(host).requestRtcShare("call", 2)
    }

    @Test fun deniedSharedAudioPermissionCancelsScreenBeforeProjection() = runTest {
        val room = active()
        `when`(host.checkSelfPermission(RECORD_AUDIO)).thenReturn(PERMISSION_DENIED)
        `when`(room.localParticipant.setScreenShareEnabled(false)).thenReturn(true)
        assertEquals("OK", screen(4, audio = true))
        bridge.microphonePermissionResult()
        runCurrent()
        assertEquals("failed", state().getJSONObject("screen").getString("phase"))
        assertEquals("Microphone/audio permission was denied or timed out.", state().getString("error"))
        verify(host, never()).requestRtcShare(anyString(), anyLong())
        verify(room.localParticipant).setScreenShareEnabled(false)
        assertTrue(bridge.isConnected())
    }

    @Test fun rejectedScreenPublicationRollsBackOnlyTheScreen() = runTest {
        val room = active()
        `when`(host.requestRtcShare("call", 3)).thenReturn(true)
        `when`(room.localParticipant.setScreenShareEnabled(false)).thenReturn(true)
        screen(3)
        verify(host).requestRtcShare("call", 3)
        bridge.screenResult("call", 3, Activity.RESULT_OK, mock(Intent::class.java))
        runCurrent()
        assertEquals("failed", state().getJSONObject("screen").getString("phase"))
        assertEquals("Screen sharing audio/video could not start. Check capture and audio permissions.",
            state().getString("error"))
        verify(room.localParticipant, times(2)).setScreenShareEnabled(false)
        verify(room.localParticipant).setScreenShareEnabled(eq(true), isNotNull())
        verify(room.localParticipant, never()).setCameraEnabled(anyBoolean())
        assertTrue(bridge.isConnected())
    }

    @Test fun cancelledForegroundRequestReportsExactMuteAttemptAndRetiresRecording() = runTest {
        val room = active()
        doThrow(CancellationException("cancelled")).`when`(host).requireForeground("call")
        bridge.request("rtcMute", """{"id":"call","muted":false,"muteRequest":97}""")
        runCurrent()
        assertEquals("Microphone activation was cancelled. Tap Unmute again to retry.", state().getString("error"))
        assertEquals(97L, state().getLong("microphoneFailureRequest"))
        verify(room.lkObjects.audioDeviceModule as JavaAudioDeviceModule).setAudioRecordEnabled(false)
        verify(room.localParticipant, never()).setMicrophoneEnabled(true)
        assertTrue(bridge.isConnected())
    }

    @Test fun processingPreferencesDoNotActivateMicrophoneAndApplyOnNextUnmute() = runTest {
        val room = active()
        val voice = mock(LocalAudioTrack::class.java)
        val local = room.localParticipant
        `when`(local.getOrCreateDefaultAudioTrack()).thenReturn(voice)
        `when`(local.setMicrophoneEnabled(true)).thenReturn(true)
        assertEquals("OK", bridge.request("rtcProcessing", """{"id":"call","settings":{
            "echo_cancellation":false,"noise_suppression":true,"auto_gain_control":true}}"""))
        runCurrent()
        verify(local, never()).getOrCreateDefaultAudioTrack()
        verify(local, never()).setMicrophoneEnabled(true)
        assertFalse(bridge.usesCallMicrophone())
        bridge.request("rtcMute", """{"id":"call","muted":false,"muteRequest":77}""")
        runCurrent()
        // Gain is applied by the PCM callback, not a second time by the platform.
        verify(voice).applyOptions(LocalAudioTrackOptions(echoCancellation = false, noiseSuppression = true,
            autoGainControl = false, highPassFilter = false, typingNoiseDetection = false))
        assertTrue(bridge.usesCallMicrophone())
    }

    @Test fun projectionPromptFailureReleasesSourceAndNextRequestCanProceed() = runTest {
        val room = active()
        `when`(room.localParticipant.setScreenShareEnabled(false)).thenReturn(true)
        `when`(host.requestRtcShare("call", 1)).thenReturn(false)
        `when`(host.requestRtcShare("call", 2)).thenReturn(true)
        screen(1)
        assertEquals("failed", state().getJSONObject("screen").getString("phase"))
        assertEquals("Android media action failed. Retry after checking permissions.", state().getString("error"))
        screen(2)
        verify(host).requestRtcShare("call", 2)
        assertEquals("starting", state().getJSONObject("screen").getString("phase"))
        assertTrue(bridge.isConnected())
    }

    @Test fun inputUnpluggedBetweenSelectionAndApplicationCanBeReselected() = runTest {
        val room = active()
        val mic = mock(AudioDeviceInfo::class.java)
        `when`(host.inputDevice("usb")).thenReturn(mic, null, mic)
        assertEquals("OK", bridge.selectInputDevice("usb"))
        assertEquals("Selected microphone could not be applied.", state().getString("error"))
        assertEquals("OK", bridge.selectInputDevice("usb"))
        verify(room.lkObjects.audioDeviceModule as JavaAudioDeviceModule).setPreferredInputDevice(mic)
        verify(room.localParticipant, never()).setMicrophoneEnabled(true)
    }

    @Test fun videoSubscriptionIsScopedToCurrentRoomAndEpoch() = runTest {
        val room = active()
        val track = mock(VideoTrack::class.java)
        val start = mock(RoomEvent.TrackSubscribed::class.java, RETURNS_DEEP_STUBS)
        `when`(start.track).thenReturn(track)
        `when`(start.publication.source).thenReturn(Track.Source.CAMERA)
        val end = mock(RoomEvent.TrackUnsubscribed::class.java)
        `when`(end.track).thenReturn(track)
        bridge.handleRoomEvent(room, "obsolete", 0, start)
        assertFalse(state().getBoolean("remoteVideo"))
        bridge.handleRoomEvent(room, "call", 0, start)
        assertTrue(state().getBoolean("remoteVideo"))
        bridge.handleRoomEvent(room, "call", 1, end)
        assertTrue(state().getBoolean("remoteVideo"))
        bridge.handleRoomEvent(room, "call", 0, end)
        assertFalse(state().getBoolean("remoteVideo"))
    }

    @Test fun statsRouteVideoByDirectionResolveCodecAndRejectUnexpectedMetadata() = runTest {
        val room = active()
        val entries = listOf(
            RTCStats(1, "outbound-rtp", "voice", mapOf("kind" to "audio", "packetsSent" to 999)),
            RTCStats(1, "inbound-rtp", "recv", mapOf("kind" to "video", "framesDecoded" to 12,
                "powerEfficientDecoder" to false, "jitter" to listOf(9))),
            RTCStats(1, "codec", "c1", mapOf("mimeType" to "video/H264")),
            RTCStats(1, "outbound-rtp", "sent", mapOf("kind" to "video", "codecId" to "c1",
                "framesEncoded" to 27, "encoderImplementation" to "external", "other" to "private"))
        )
        val report = RTCStatsReport(1, entries.associateBy { it.id })
        state()
        for (method in listOf("getPublisherRTCStats", "getSubscriberRTCStats")) {
            val callback = mockingDetails(room).invocations.first { it.method.name == method }.arguments[0]
            (callback as RTCStatsCollectorCallback).onStatsDelivered(report)
        }
        val snapshot = state()
        val sender = snapshot.getJSONObject("sender")
        val receiver = snapshot.getJSONObject("receiver")
        assertEquals("video/H264", sender.getString("codec"))
        assertEquals(27, sender.getInt("framesEncoded"))
        assertEquals("external", sender.getString("encoderImplementation"))
        assertFalse(sender.has("packetsSent") || sender.has("other") || sender.has("framesDecoded"))
        assertEquals(12, receiver.getInt("framesDecoded"))
        assertFalse(receiver.getBoolean("powerEfficientDecoder"))
        assertFalse(receiver.has("jitter") || receiver.has("codec") || receiver.has("framesEncoded"))
    }
}
