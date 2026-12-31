package dev.flint

import android.content.Context
import android.content.SharedPreferences
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlinx.coroutines.runBlocking
import org.mockito.ArgumentMatchers.anyLong
import org.mockito.ArgumentMatchers.anyString
import org.mockito.ArgumentMatchers.anyBoolean
import org.mockito.Mockito.*

class MessageChecksTest {
    private val context = mock(Context::class.java)
    private val preferences = mock(SharedPreferences::class.java)
    private val editor = mock(SharedPreferences.Editor::class.java)

    init {
        `when`(context.getSharedPreferences("message-checks", Context.MODE_PRIVATE)).thenReturn(preferences)
        `when`(preferences.edit()).thenReturn(editor)
        `when`(editor.putLong(anyString(), anyLong())).thenReturn(editor)
        `when`(editor.putString(anyString(), anyString())).thenReturn(editor)
        `when`(editor.putBoolean(anyString(), anyBoolean())).thenReturn(editor)
    }

    @Test
    fun alreadyAlertedMatchesOnlyTheStoredMessageForThatConversation() {
        `when`(preferences.getString("message:chat", null)).thenReturn("m-1")

        assertTrue(MessageChecks.alreadyAlerted(context, "chat", "m-1"))
        assertFalse(MessageChecks.alreadyAlerted(context, "chat", "m-2"))
        assertFalse(MessageChecks.alreadyAlerted(context, "other", "m-1"))
    }

    @Test
    fun alertedIgnoresMalformedAndOlderTimestamps() {
        `when`(preferences.getLong("time:chat", 0L)).thenReturn(2_000L)

        MessageChecks.alerted(context, "chat", "bad", "not-an-instant")
        MessageChecks.alerted(context, "chat", "old", "1970-01-01T00:00:01Z")

        verify(preferences, never()).edit()
    }

    @Test
    fun alertedPersistsTheNewestTimestampAndMessageId() {
        `when`(preferences.getLong("time:chat", 0L)).thenReturn(1_000L)

        MessageChecks.alerted(context, "chat", "m-2", "1970-01-01T00:00:02Z")

        verify(editor).putLong("time:chat", 2_000L)
        verify(editor).putString("message:chat", "m-2")
        verify(editor).apply()
    }

    @Test
    fun alertedAcceptsAnEqualTimestampToCompleteAPreviouslyPostedNotification() {
        `when`(preferences.getLong("time:chat", 0L)).thenReturn(2_000L)

        MessageChecks.alerted(context, "chat", "m-2", "1970-01-01T00:00:02Z")

        verify(editor).putLong("time:chat", 2_000L)
        verify(editor).putString("message:chat", "m-2")
        verify(editor).apply()
    }

    @Test
    fun checkReturnsWithoutAnRememberedAccount() = runBlocking {
        `when`(context.getSharedPreferences("message-checks", Context.MODE_PRIVATE)).thenReturn(preferences)
        `when`(preferences.getString("account", null)).thenReturn(null)

        MessageChecks.check(context)

        verifyNoInteractions(editor)
    }
}

