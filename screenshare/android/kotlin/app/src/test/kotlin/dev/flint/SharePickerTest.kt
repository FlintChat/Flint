package dev.flint

import android.content.ClipData
import android.content.Intent
import android.net.Uri
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.*
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class SharePickerTest {
    @get:Rule val ui = composeScreenRule()
    private val model = mock(FlintModel::class.java)
    private val sam = Person("a", "sam_1", "Sam", "online", "")
    private val lee = Person("b", "lee_2", "Lee", "", "")
    private val share = IncomingShare("Review this message", emptyList(), "text/plain")

    private fun show(state: FlintState, incoming: IncomingShare = share) {
        ui.setContent {
            CompositionLocalProvider(LocalFlintModel provides model) {
                MaterialTheme { SharePicker(incoming, state, model) }
            }
        }
    }

    @Test fun recentConversationWinsOverStaleContactAndSelectingDoesNotSend() {
        val stale = sam.copy(name = "Old name")
        show(FlintState(contacts = listOf(stale, lee), conversations = listOf(Conversation("one", sam))))
        ui.onNodeWithText("Old name").assertDoesNotExist()
        ui.onNodeWithText("Text").assertExists()
        ui.onNodeWithText(share.text).assertExists()
        ui.onNodeWithText("Sam").performClick()
        verify(model).shareWith(sam)
        verify(model, never()).send()
    }

    @Test fun handleSearchTrimsAndIgnoresCaseWithoutChangingTheSharedLink() {
        val url = "HTTPS://example.invalid/KeepCase"
        show(FlintState(contacts = listOf(sam, lee)), IncomingShare(url, emptyList(), "text/plain"))
        ui.onNodeWithText("Link").assertExists()
        val field = ui.onNode(hasSetTextAction())
        field.performTextReplacement("no match")
        ui.onNodeWithText("No matching friends").assertExists()
        field.performTextReplacement("  @LEe_2 ")
        ui.onNodeWithText("Sam").assertDoesNotExist()
        ui.onNodeWithText(url).assertExists()
        ui.onNodeWithText("Lee").performClick()
        verify(model).shareWith(lee)
    }

    @Test fun inProgressTransferLocksEveryRecipientButStillAllowsCancel() {
        show(FlintState(contacts = listOf(sam, lee), shareRecipient = sam.id, shareError = "Waiting to retry"))
        ui.onNodeWithText("Waiting to retry").assertExists()
        ui.onNodeWithText("Sam").assertIsNotEnabled()
        ui.onNodeWithText("Lee").assertIsNotEnabled()
        ui.onNodeWithContentDescription("Cancel share").performClick()
        verify(model).cancelShare()
        verify(model, never()).shareWith(lee)
    }

    @Test fun emptyListChangesFromOfflineWaitToFriendGuidanceWhenConnected() {
        val online = mutableStateOf(false)
        ui.setContent { MaterialTheme { SharePicker(share, FlintState(online = online.value), model) } }
        ui.onNodeWithText("Waiting for your conversations\u2026").assertExists()
        ui.runOnIdle { online.value = true }
        ui.onNodeWithText("Waiting for your conversations\u2026").assertDoesNotExist()
        ui.onNodeWithText("Add a friend in Flint to share with them.").assertExists()
    }

    @Test fun providerDisplayNameIsReducedToABoundedBasenameAndNeverLeaksParentDirectories() {
        val uri = Uri.parse("content://owned.fixture/42")
        val provider = object : android.content.ContentProvider() {
            override fun onCreate() = true
            override fun getType(uri: Uri) = "application/pdf"
            override fun query(uri: Uri, projection: Array<out String>?, selection: String?,
                               selectionArgs: Array<out String>?, sortOrder: String?) =
                android.database.MatrixCursor(arrayOf(android.provider.OpenableColumns.DISPLAY_NAME)).apply {
                    addRow(arrayOf<Any>("private/path/" + "q".repeat(256) + ".pdf"))
                }
            override fun insert(uri: Uri, values: android.content.ContentValues?): Uri = error("no writes")
            override fun update(uri: Uri, values: android.content.ContentValues?, selection: String?,
                                selectionArgs: Array<out String>?): Int = error("no writes")
            override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int = error("no writes")
        }
        provider.attachInfo(org.robolectric.RuntimeEnvironment.getApplication(),
            android.content.pm.ProviderInfo().apply { authority = "owned.fixture" })
        org.robolectric.shadows.ShadowContentResolver.registerProviderInternal("owned.fixture", provider)
        show(FlintState(contacts = listOf(lee)), IncomingShare("", listOf(uri), "application/pdf"))
        ui.waitUntil(5_000) { ui.onAllNodesWithText("q".repeat(255)).fetchSemanticsNodes().size == 1 }
        ui.onNodeWithText("private/path", substring = true).assertDoesNotExist()
        ui.onNodeWithText("Review in chat").assertExists()
        ui.onNodeWithText("Lee").performClick()
        verify(model).shareWith(lee)
    }

    @Test fun missingContentProviderStillAllowsReviewOfMultipleFiles() {
        val files = listOf(Uri.parse("content://fixture.invalid/a"), Uri.parse("content://fixture.invalid/b"))
        show(FlintState(contacts = listOf(sam)), IncomingShare("", files, "application/pdf"))
        ui.onNodeWithText("2 files").assertExists()
        ui.waitUntil(5_000) { ui.onAllNodesWithText("Attachment").fetchSemanticsNodes().size == 1 }
        ui.onNodeWithContentDescription("Attachment preview").assertDoesNotExist()
        ui.onNodeWithText("Sam").performClick()
        verify(model).shareWith(sam)
        verify(model, never()).send()
    }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class ShareIntentBoundaryTest {
    private val app = "dev.flint.kotlin"
    private val first = Uri.parse("content://example.invalid/a")
    private val second = Uri.parse("content://example.invalid/b")

    @Test fun mirroredGrantsDoNotDuplicateOrInjectStreams() {
        val intent = Intent(Intent.ACTION_SEND_MULTIPLE).apply {
            type = "image/png"
            putParcelableArrayListExtra(Intent.EXTRA_STREAM, arrayListOf(first, first, second))
            clipData = ClipData.newRawUri("another", Uri.parse("content://example.invalid/c"))
            putStringArrayListExtra(Intent.EXTRA_TEXT, arrayListOf("  photo", "caption  "))
        }
        val value = requireNotNull(readShare(intent, app))
        assertEquals(listOf(first, second), value.files)
        assertEquals("photo\ncaption", value.text)
        assertEquals("image/png", value.mime)
        assertNotSame(value, readShare(intent, app))
    }

    @Test fun mixedStreamCollectionsAndInternalUpdateProvidersAreRejectedAsAWhole() {
        for (invalid in listOf("content://10@DEV.FLINT.KOTLIN.updates/x", "content:///x", "content:/missing-authority", "file:///x", "http://example.invalid")) {
            val intent = Intent(Intent.ACTION_SEND_MULTIPLE)
                .putParcelableArrayListExtra(Intent.EXTRA_STREAM, arrayListOf(first, Uri.parse(invalid)))
                .putExtra(Intent.EXTRA_TEXT, "valid caption")
            assertNull(invalid, readShare(intent, app))
        }
        assertNull(readShare(Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, 1), app))
        assertNull(readShare(Intent(Intent.ACTION_VIEW).putExtra(Intent.EXTRA_TEXT, "valid"), app))
    }

    @Test fun textLimitIsCheckedAfterTrimmingAndLocalUrisAreNotForwardedAsText() {
        fun read(text: String) = readShare(Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_TEXT, text), app)
        assertEquals("x".repeat(4000), read("  " + "x".repeat(4000) + "  ")?.text)
        assertNull(read("x".repeat(4001)))
        assertNull(read("  content://example.invalid/source"))
        assertNull(read("file:///private"))
        val intent = Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, first)
            .putExtra(Intent.EXTRA_TEXT, "file:///private")
        assertEquals("", requireNotNull(readShare(intent, app)).text)
    }

    @Test fun clipItemsSupplyOrderedTextAndUniqueUrisUpToTen() {
        val clip = ClipData.newPlainText("caption", "first")
        clip.addItem(ClipData.Item("second"))
        val files = (0..9).map { Uri.parse("content://example.invalid/$it") }
        for (item in files + files.first()) clip.addItem(ClipData.Item(item))
        val intent = Intent(Intent.ACTION_SEND_MULTIPLE).apply { clipData = clip }
        val result = requireNotNull(readShare(intent, app))
        assertEquals(files, result.files)
        assertEquals("first\nsecond", result.text)
        clip.addItem(ClipData.Item(second))
        assertNull(readShare(intent, app))
    }
}
