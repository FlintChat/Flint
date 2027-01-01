package dev.flint

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.service.notification.StatusBarNotification
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.mockito.Mockito.*

class NotificationDeliveryTest {
    private val context = mock(Context::class.java)
    private val manager = mock(NotificationManager::class.java)
    private val channel = mock(NotificationChannel::class.java)
    private val call = CallInvite("call-a", "chat", "peer", "ringing")

    @Before fun setup() {
        IncomingCallActions.clearAnswer()
        `when`(context.getSystemService(NotificationManager::class.java)).thenReturn(manager)
        `when`(manager.areNotificationsEnabled()).thenReturn(true)
        `when`(manager.getNotificationChannel(MessageNotifier.CHANNEL)).thenReturn(channel)
        `when`(channel.importance).thenReturn(NotificationManager.IMPORTANCE_HIGH)
    }

    @After fun resetAnswer() {
        IncomingCallActions.clearAnswer()
    }

    @Test fun unrelatedInvitationCannotConsumePendingAnswer() {
        mockStatic(SystemClock::class.java).use {
            `when`(SystemClock.elapsedRealtime()).thenReturn(100L)
            IncomingCallActions.requestAnswer(call.id)
            assertFalse(IncomingCallActions.takeAnswer(call.copy(id = "other")))
            assertTrue(IncomingCallActions.takeAnswer(call))
            assertFalse(IncomingCallActions.takeAnswer(call))
        }
    }

    @Test fun answerExpiresAtThirtySecondsAndCannotBeReplayed() {
        mockStatic(SystemClock::class.java).use {
            `when`(SystemClock.elapsedRealtime()).thenReturn(100L)
            IncomingCallActions.requestAnswer(call.id)
            `when`(SystemClock.elapsedRealtime()).thenReturn(30_099L)
            assertTrue(IncomingCallActions.takeAnswer(call))
            IncomingCallActions.requestAnswer(call.id)
            `when`(SystemClock.elapsedRealtime()).thenReturn(60_099L)
            assertFalse(IncomingCallActions.takeAnswer(call))
            assertFalse(IncomingCallActions.takeAnswer(call))
        }
    }

    @Test fun newerAnswerReplacesOldOneAndExpiredInviteConsumesItsGesture() {
        mockStatic(SystemClock::class.java).use {
            IncomingCallActions.requestAnswer("previous")
            IncomingCallActions.requestAnswer(call.id)
            assertFalse(IncomingCallActions.takeAnswer(call.copy(id = "previous")))
            assertFalse(IncomingCallActions.takeAnswer(call.copy(expiresAt = "2000-01-01T00:00:00Z")))
            assertFalse(IncomingCallActions.takeAnswer(call))
        }
    }

    @Test fun declineReceiverOnlyDeliversNonemptyCallIds() = runTest {
        val events = mutableListOf<String>()
        backgroundScope.launch(start = CoroutineStart.UNDISPATCHED) {
            IncomingCallActions.declines.collect { events.add(it) }
        }
        val receiver = mock(IncomingCallDeclineReceiver::class.java, CALLS_REAL_METHODS)
        val intent = mock(Intent::class.java)
        `when`(intent.getStringExtra("call_id")).thenReturn(null, "", "one", "two")
        repeat(4) { receiver.onReceive(context, intent) }
        testScheduler.runCurrent()
        assertEquals(listOf("one", "two"), events)
    }

    private fun posted(chat: String?, message: String, id: Int = 1802,
                       channelId: String = MessageNotifier.CHANNEL): StatusBarNotification {
        val item = mock(StatusBarNotification::class.java)
        val notice = mock(Notification::class.java)
        notice.extras = mock(Bundle::class.java)
        `when`(notice.extras.getString("dev.flint.notification.message")).thenReturn(message)
        `when`(notice.channelId).thenReturn(channelId)
        `when`(item.notification).thenReturn(notice)
        `when`(item.id).thenReturn(id)
        `when`(item.tag).thenReturn(chat)
        return item
    }

    private fun messages() = mockConstruction(NotificationChannel::class.java).use { MessageNotifier(context) }

    @Test fun deletingOldMessageCannotDismissReplacementOrCall() {
        val notifier = messages()
        val notifications = arrayOf(posted("chat", "new"), posted("other", "old"),
            posted("call", "old", IncomingCallNotifier.ID), posted("service", "old",
                channelId = MessageConnectionService.CHANNEL), posted(null, "old"))
        `when`(manager.activeNotifications).thenReturn(notifications)
        notifier.removeDeleted(setOf("old"))
        verify(manager).cancel("other", 1802)
        verify(manager, times(1)).cancel(any(), anyInt())
        verify(manager, never()).cancel(anyInt())
    }

    @Test fun clearAfterRestartOnlyCancelsMessageChannelOncePerConversation() {
        val notifier = messages()
        val posted = arrayOf(posted("a", "m1"), posted("b", "m2"),
            posted("a", "m3"), posted("call", "m1", channelId = IncomingCallNotifier.CHANNEL))
        `when`(manager.activeNotifications).thenReturn(posted, emptyArray())
        notifier.clear()
        notifier.clear()
        verify(manager).cancel("a", 1802)
        verify(manager).cancel("b", 1802)
        verify(manager, times(2)).cancel(any(), anyInt())
        verify(manager, never()).cancelAll()
    }

    @Test fun unavailableChannelOrRevokedPermissionBlocksDelivery() {
        val notifier = messages()
        `when`(manager.getNotificationChannel(MessageNotifier.CHANNEL)).thenReturn(null, channel)
        assertFalse(notifier.show("chat", "Alice", "m1", "body"))
        `when`(manager.areNotificationsEnabled()).thenReturn(false, true)
        assertFalse(notifier.show("chat", "Alice", "m2", "body"))
        `when`(channel.importance).thenReturn(NotificationManager.IMPORTANCE_NONE)
        assertFalse(notifier.show("chat", "Alice", "m3", "body"))
        verify(manager, never()).notify(anyString(), anyInt(), any())
    }

    @Test fun existingMutedServiceChannelStaysBlockedWithoutRecreatingIt() {
        `when`(manager.getNotificationChannel(MessageConnectionService.CHANNEL)).thenReturn(channel)
        `when`(channel.importance).thenReturn(NotificationManager.IMPORTANCE_NONE)
        assertFalse(MessageConnectionService.channelAllowed(context))
        verify(manager, never()).createNotificationChannel(any())
    }

    @Test fun newBackgroundChannelIsCheckedAfterCreation() {
        `when`(manager.getNotificationChannel(MessageConnectionService.CHANNEL)).thenReturn(null, channel)
        mockConstruction(NotificationChannel::class.java).use { channels ->
            assertTrue(MessageConnectionService.channelAllowed(context))
            verify(manager).createNotificationChannel(channels.constructed().single())
        }
    }

    private val self = withSettings().defaultAnswer(RETURNS_SELF)

    @Test fun stoppingBackgroundMessagesTargetsOnlyConnectionService() {
        val targets = mutableListOf<List<*>>()
        mockConstruction(Intent::class.java) { _, creation -> targets.add(creation.arguments()) }.use { intents ->
            MessageConnectionService.stop(context)
            assertEquals(listOf(context, MessageConnectionService::class.java), targets.single())
            verify(context).stopService(intents.constructed().single())
        }
    }

    @Test fun foregroundCallIntentBindsOneEncodedSessionSegment() {
        val uri = mock(Uri::class.java)
        mockConstruction(Uri.Builder::class.java, self) { b, _ -> `when`(b.build()).thenReturn(uri) }.use { uris ->
            mockConstruction(Intent::class.java, self).use { intents ->
                val result = CallForegroundService.intent(context, "session/a?b")
                assertSame(intents.constructed().single(), result)
                val builder = uris.constructed().single()
                verify(builder).scheme("flint-call")
                verify(builder).authority("session")
                verify(builder).appendPath("session/a?b")
                verify(result).setData(uri)
            }
        }
    }

    private fun withBuilders(check: (List<Notification.Builder>, List<Intent>) -> Unit) {
        mockConstruction(Intent::class.java, self).use { intents ->
            mockStatic(PendingIntent::class.java).use {
                mockConstruction(Uri.Builder::class.java, self) { b, _ ->
                    `when`(b.build()).thenReturn(mock(Uri::class.java))
                }.use {
                    mockConstruction(Notification.Builder::class.java, self) { b, _ ->
                        `when`(b.build()).thenReturn(mock(Notification::class.java))
                    }.use { builders ->
                        check(builders.constructed(), intents.constructed())
                    }
                }
            }
        }
    }

    @Test fun incomingCallNotificationBindsBothActionsAndBoundsItsLifetime() {
        mockConstruction(NotificationChannel::class.java).use {
            mockConstruction(Notification.Action.Builder::class.java, self).use {
                withBuilders { builders, intents ->
                    val notifier = IncomingCallNotifier(context)
                    notifier.show(call, "Alice")
                    notifier.show(call.copy(expiresAt = "2000-01-01T00:00:00Z"), "Bob")
                    notifier.show(call.copy(expiresAt = "2200-01-01T00:00:00Z"), "Chris")
                    verify(builders[0]).setTimeoutAfter(30_000L)
                    verify(builders[1]).setTimeoutAfter(1L)
                    verify(builders[2]).setTimeoutAfter(120_000L)
                    verify(builders[0]).setCategory(Notification.CATEGORY_CALL)
                    verify(builders[0]).setVisibility(Notification.VISIBILITY_PRIVATE)
                    verify(intents[1]).putExtra("call_id", call.id)
                    verify(intents[2]).putExtra("call_id", call.id)
                    val alert = builders[0].build()
                    verify(manager).notify(IncomingCallNotifier.ID, alert)
                    notifier.cancel()
                    verify(manager).cancel(IncomingCallNotifier.ID)
                }
            }
        }
    }

    @Test fun publicPreviewOmitsSenderAndBodyAndLocalClearSurvivesRevocation() {
        val notifier = messages()
        mockConstruction(Notification.BigTextStyle::class.java, self).use {
            mockConstruction(Bundle::class.java).use { extras ->
                withBuilders { builders, intents ->
                    assertTrue(notifier.show("chat", "Alex", "id", "private body"))
                    verify(intents.single()).putExtra(MessageNotifier.CONVERSATION, "chat")
                    verify(extras.constructed().single()).putString("dev.flint.notification.message", "id")
                    val privateNotice = builders.first()
                    val publicNotice = builders.last()
                    verify(privateNotice).setContentTitle("Alex")
                    verify(privateNotice).setContentText("private body")
                    verify(privateNotice).setVisibility(Notification.VISIBILITY_PRIVATE)
                    verify(publicNotice).setContentTitle("Flint")
                    verify(publicNotice).setContentText("New message")
                    verify(publicNotice, never()).setContentText("private body")
                    val redacted = publicNotice.build()
                    verify(privateNotice).setPublicVersion(redacted)
                }
            }
        }
        `when`(manager.activeNotifications).thenThrow(SecurityException())
        notifier.removeDeleted(setOf("id"))
        verify(manager, never()).cancel(anyString(), anyInt())
        notifier.clear()
        notifier.clear()
        verify(manager, times(1)).cancel("chat", 1802)
    }

    @Test fun revocationDuringPostDoesNotTrackUndeliveredMessage() {
        val notifier = messages()
        doThrow(SecurityException()).`when`(manager).notify(anyString(), anyInt(), any())
        mockConstruction(Notification.BigTextStyle::class.java, self).use {
            mockConstruction(Bundle::class.java).use {
                withBuilders { builders, _ ->
                    assertFalse(notifier.show("chat", "  ", "id", "text"))
                    verify(builders.first()).setContentTitle("Flint")
                }
            }
        }
        `when`(manager.activeNotifications).thenReturn(emptyArray())
        notifier.clear()
        verify(manager, never()).cancel(anyString(), anyInt())
    }

    @Test fun foregroundStartDenialStopsTheDeliveredStartId() {
        for (error in listOf(SecurityException(), IllegalStateException())) {
            val service = mock(MessageConnectionService::class.java)
            doCallRealMethod().`when`(service).onStartCommand(null, 0, 7)
            doThrow(error).`when`(service).startForeground(anyInt(), any())
            withBuilders { builders, _ ->
                assertEquals(Service.START_STICKY, service.onStartCommand(null, 0, 7))
                verify(builders.single()).setOnlyAlertOnce(true)
                verify(service).stopSelfResult(7)
            }
        }
    }
}
