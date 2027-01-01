package dev.flint

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.ClipData
import android.content.ContentResolver
import android.content.SharedPreferences
import android.database.Cursor
import android.net.Uri
import android.provider.OpenableColumns
import android.util.LruCache
import androidx.lifecycle.viewModelScope
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.*
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.mockito.Mockito.*

@OptIn(ExperimentalCoroutinesApi::class)
class FlintModelTransferTest {
    @get:Rule val folder = TemporaryFolder()
    private val chat = Conversation("a", Person("other", "other", "Other", "", ""))
    private val initial = FlintState(user = Person("me", "me", "Me", "", ""), active = chat,
        conversations = listOf(chat), page = Page.Chats, restoring = false)
    private val resolver = mock(ContentResolver::class.java)
    private val abcHash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    private val audio = Attachment("01234567-89ab-cdef-0123-456789abcdef", "song.ogg", "audio/ogg", 3, abcHash)
    private val video = audio.copy(name = "clip.mp4", type = "video/mp4")
    private val cache by lazy { folder.newFolder() }
    private val imports get() = File(cache, "imports").listFiles().orEmpty().toList()
    private val downloads = mutableListOf<File>()
    private var download: (File) -> Unit = { it.writeText("abc") }
    private val api = mock(OrbitApi::class.java) { call ->
        if (call.method.name == "download") {
            val file = call.getArgument<File>(1)
            downloads.add(file)
            download(file)
            file.toPath()
        } else RETURNS_DEFAULTS.answer(call)
    }

    private fun scenario(state: FlintState = initial, test: suspend TestScope.(FlintModel) -> Unit) = runTest {
        val app = mock(Application::class.java)
        val manager = mock(NotificationManager::class.java)
        `when`(manager.activeNotifications).thenReturn(emptyArray())
        `when`(app.cacheDir).thenReturn(cache)
        `when`(app.contentResolver).thenReturn(resolver)
        `when`(app.packageName).thenReturn("dev.flint")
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
                        model.viewModelScope.coroutineContext[Job]!!.cancelAndJoin()
                    }
                }
            }
        } finally { Dispatchers.resetMain() }
    }

    private fun content(authority: String = "files", scheme: String = "content"): Uri {
        val uri = mock(Uri::class.java)
        `when`(uri.authority).thenReturn(authority)
        `when`(uri.scheme).thenReturn(scheme)
        `when`(resolver.getType(uri)).thenReturn("text/plain")
        `when`(resolver.openInputStream(uri)).thenAnswer { "abc".byteInputStream() }
        return uri
    }

    @Test fun stagingSanitizesTheNameAndTracksTheExactBytesUntilRemoval() = scenario { model ->
        val uri = content()
        val cursor = mock(Cursor::class.java)
        `when`(cursor.moveToFirst()).thenReturn(true)
        `when`(cursor.getString(0)).thenReturn("../folder\\report.txt")
        `when`(resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)).thenReturn(cursor)
        val original = model.state.value.draft
        model.stage(listOf(uri))
        assertTrue(model.state.value.importingHere)
        val draft = model.state.first { !it.importingHere }.draft
        val staged = draft.files.single()
        assertEquals("report.txt", staged.name)
        assertEquals("text/plain", staged.type)
        assertEquals(abcHash, staged.sha)
        assertEquals("abc", staged.file.readText())
        assertEquals(File(cache, "imports"), staged.file.parentFile)
        assertNotEquals(original.nonce, draft.nonce)
        verify(cursor).close()
        model.remove(staged)
        assertFalse(staged.file.exists())
        assertTrue(model.state.value.draft.files.isEmpty())
        assertNotEquals(draft.nonce, model.state.value.draft.nonce)
    }

    private fun clipboard(vararg uris: Uri): ClipData {
        val clip = mock(ClipData::class.java)
        `when`(clip.itemCount).thenReturn(uris.size)
        uris.forEachIndexed { index, uri ->
            val item = mock(ClipData.Item::class.java)
            `when`(item.uri).thenReturn(uri)
            `when`(clip.getItemAt(index)).thenReturn(item)
        }
        return clip
    }

    @Test fun clipboardRejectsLocalFilesMissingAuthoritiesAndCrossUserUpdateProviders() = scenario { model ->
        for (invalid in listOf(content(scheme = "file"), content(" "), content("10@dev.FLINT.updates"))) {
            model.pasteImages(clipboard(content(), invalid))
            assertEquals("Copy an image first, then paste it here.", model.state.value.notice)
            assertFalse(model.state.value.importingHere)
            assertTrue(model.state.value.draft.files.isEmpty())
            model.clearNotice()
        }
        verify(resolver, never()).openInputStream(any())
    }

    @Test fun clipboardDeduplicatesUrisBeforeApplyingTheLimitAndRejectsNonImages() = scenario { model ->
        val uri = content()
        model.pasteImages(clipboard(*Array(11) { uri }))
        val result = model.state.first { !it.importingHere }
        assertEquals("The clipboard does not contain an image.", result.notice)
        assertTrue(imports.isEmpty())
        model.pasteImages(clipboard(*Array(11) { content() }))
        assertEquals("You can attach up to 10 files.", model.state.value.notice)
        verify(resolver, never()).openInputStream(any())
    }

    @Test fun unreadableSecondImportRollsBackAllPendingCopiesAndKeepsExistingDraft() = scenario { model ->
        val unreadable = content()
        `when`(resolver.openInputStream(unreadable)).thenReturn(null)
        model.type("in progress")
        val draft = model.state.value.draft
        model.stage(listOf(content(), unreadable))
        model.send()
        val result = model.state.first { !it.importingHere }
        assertEquals("Could not read the file", result.notice)
        assertEquals(draft, result.draft)
        assertTrue(imports.isEmpty())
        verifyNoInteractions(api)
    }

    @Test fun pickerOnlyConsumesRemainingSlotsAndIgnoresConcurrentStaging() = scenario { model ->
        val files = List(11) { content() }
        model.stage(files.take(9))
        val first = model.state.first { !it.importingHere }.draft.files
        assertEquals(9, first.size)
        model.stage(files.drop(9))
        model.stage(listOf(files.last()))
        val staged = model.state.first { !it.importingHere }.draft.files
        assertEquals(first, staged.take(9))
        assertEquals(10, staged.size)
        assertEquals(10, imports.size)
        verify(resolver, never()).openInputStream(files.last())
    }

    @Test fun sharePreservesExistingTextAndFilesAndDoesNotDispatchWithoutConfirmation() = scenario { model ->
        model.type("draft\n")
        model.stage(listOf(content()))
        val before = model.state.first { !it.importingHere }.draft
        val uri = content()
        model.receiveShare(IncomingShare("caption", listOf(uri), "text/plain"))
        model.shareWith(chat.person)
        model.shareWith(chat.person)
        val result = model.state.first { it.shareRecipient == null }
        assertNull(result.share)
        assertEquals("draft\ncaption", result.draft.text)
        assertEquals(2, result.draft.files.size)
        assertEquals(before.files.single(), result.draft.files.first())
        assertEquals("Attachment", result.draft.files.last().name)
        assertEquals("abc", result.draft.files.last().file.readText())
        verify(resolver).openInputStream(uri)
        verifyNoInteractions(api)
    }

    @Test fun failedShareRetainsTheOriginalForRetryAndCleansUpPartialFiles() = scenario { model ->
        val uri = content()
        `when`(resolver.openInputStream(uri)).thenAnswer { throw IOException("revoked") }
            .thenReturn("recovered".byteInputStream())
        val share = IncomingShare("message", listOf(content(), uri), "text/plain")
        model.receiveShare(share)
        model.shareWith(chat.person)
        val failed = model.state.first { it.shareRecipient == null }
        assertSame(share, failed.share)
        assertTrue(failed.shareError.contains("Check the files"))
        assertTrue(failed.draft.files.isEmpty())
        assertTrue(imports.isEmpty())
        model.shareWith(chat.person)
        val success = model.state.first { it.shareRecipient == null }
        assertNull(success.share)
        assertEquals("", success.shareError)
        assertEquals(listOf("abc", "recovered"), success.draft.files.map { it.file.readText() })
    }

    @Test fun voiceDraftBlocksBothIncomingFilesAndPickerWithoutTouchingRecording() {
        val recording = folder.newFile().also { it.writeText("abc") }
        val voice = StagedFile(recording, "voice.ogg", "audio/ogg", abcHash, recordedVoice = true)
        val draft = Draft(files = listOf(voice))
        scenario(initial.copy(draft = draft)) { model ->
            val uri = content()
            model.stage(listOf(uri))
            model.receiveShare(IncomingShare("caption", listOf(uri), "text/plain"))
            model.shareWith(chat.person)
            runCurrent()
            assertEquals("Finish your edit or voice message in this chat first.", model.state.value.shareError)
            model.cancelShare()
            assertNull(model.state.value.share)
            assertEquals("", model.state.value.shareError)
            assertEquals(draft, model.state.value.draft)
            assertEquals("abc", recording.readText())
            verify(resolver, never()).openInputStream(uri)
        }
    }

    @Test fun cancellationDuringShareImportReleasesTheCopyAndKeepsTheReplacementShare() {
        val entered = kotlinx.coroutines.CompletableDeferred<Unit>()
        val release = java.util.concurrent.CountDownLatch(1)
        scenario { model ->
            val uri = content()
            `when`(resolver.openInputStream(uri)).thenAnswer {
                entered.complete(Unit)
                check(release.await(10, java.util.concurrent.TimeUnit.SECONDS))
                "abc".byteInputStream()
            }
            model.receiveShare(IncomingShare("old", listOf(uri), "text/plain"))
            val original = model.state.value.draft
            val scope = model.viewModelScope.coroutineContext[Job]!!
            val running = scope.children.toSet()
            model.shareWith(chat.person)
            val replacement = IncomingShare("next", emptyList(), "text/plain")
            val importJob = try {
                entered.await()
                val job = scope.children.single { it !in running }
                assertEquals(chat.person.id, model.state.value.shareRecipient)
                model.receiveShare(replacement)
                job
            } finally { release.countDown() }
            importJob.join()
            assertTrue(importJob.isCancelled)
            assertSame(replacement, model.state.value.share)
            assertNull(model.state.value.shareRecipient)
            assertEquals(original, model.state.value.draft)
            assertTrue(imports.isEmpty())
        }
        assertTrue(imports.isEmpty())
    }

    @Test fun failedSecondUploadRetriesOnlyMissingPartAndLocksRemovalDuringDispatch() = scenario { model ->
        model.stage(listOf(content(), content()))
        val draft = model.state.first { !it.importingHere }.draft
        val (first, second) = draft.files
        `when`(api.upload("a", first)).thenReturn("upload-one")
        `when`(api.upload("a", second)).thenAnswer { throw IOException("offline") }.thenReturn("upload-two")
        val ids = listOf("upload-one", "upload-two")
        `when`(api.send("a", "", "", ids, draft.nonce)).thenReturn(
            ChatMessage("confirmed", "me", "", "2026-01-01T10:00:00Z", false, "", "", emptyList(), emptyList(), false))
        model.send()
        model.remove(first)
        model.send()
        runCurrent()
        assertEquals(draft, model.state.value.draft)
        assertEquals("offline", model.state.value.notice)
        assertFalse(model.state.value.sendingHere)
        assertEquals(2, imports.size)
        verify(api, never()).send("a", "", "", ids, draft.nonce)
        model.send()
        runCurrent()
        verify(api).upload("a", first)
        verify(api, times(2)).upload("a", second)
        verify(api).send("a", "", "", ids, draft.nonce)
        assertTrue(imports.isEmpty())
        assertTrue(model.state.value.draft.files.isEmpty())
        assertEquals("confirmed", model.state.value.messages.single().id)
    }

    @Test fun audioCacheIsAccountScopedAndReplacesTruncatedFilesWithoutTouchingOtherAccounts() = scenario { model ->
        val other = File(cache, "media/other/${audio.id}-$abcHash")
        requireNotNull(other.parentFile).mkdirs()
        other.writeText("xyz")
        val file = model.audioFile(audio.copy(sha = abcHash.uppercase()))
        assertEquals(File(cache, "media/me/${audio.id}-$abcHash"), file)
        assertEquals("abc", file.readText())
        assertEquals(file, model.audioFile(audio))
        assertEquals(listOf(file), downloads)
        file.writeText("a")
        assertEquals("abc", model.audioFile(audio).readText())
        assertEquals(listOf(file, file), downloads)
        assertEquals("xyz", other.readText())
    }

    @Test fun invalidAudioIdentifiersAndChecksumsCannotCreatePathsOrDownload() = scenario { model ->
        for (invalid in listOf(video, audio.copy(id = "../other"), audio.copy(sha = "a".repeat(63)),
                audio.copy(sha = "g".repeat(64)))) {
            assertTrue(runCatching { model.audioFile(invalid) }.exceptionOrNull() is IllegalArgumentException)
        }
        assertFalse(File(cache, "media/me").exists())
        assertTrue(downloads.isEmpty())
    }

    @Test fun signedOutViewerRejectsPlaybackAndCannotExportAttachments() = scenario(initial.copy(user = null)) { model ->
        assertEquals("Sign in to play the video.", runCatching { model.videoFile(video) }.exceptionOrNull()?.message)
        assertEquals("Sign in to play this recording.", runCatching { model.audioFile(audio) }.exceptionOrNull()?.message)
        assertTrue(runCatching { model.videoSource(video) }.exceptionOrNull() is IllegalArgumentException)
        val uri = content()
        model.saveAttachment(video, uri).join()
        verify(resolver, never()).openOutputStream(uri, "wt")
        assertTrue(downloads.isEmpty())
    }

    @Test fun viewerCopiesAudioAndClosingItKeepsTheChecksumCache() = scenario { model ->
        model.open(audio)
        val copy = model.state.first { it.media != null || it.notice.isNotEmpty() }.media!!.file!!
        val cached = downloads.single()
        assertNotEquals(cached, copy)
        assertEquals("abc", copy.readText())
        model.closeMedia()
        assertFalse(copy.exists())
        assertEquals("abc", cached.readText())
        assertEquals(cached, model.audioFile(audio))
        assertEquals(1, downloads.size)
    }

    @Test fun videoDownloadCompletingAfterViewerClosesCannotRestoreOldMedia() = scenario { model ->
        model.open(video)
        download = { file ->
            file.writeText("abc")
            model.closeMedia()
        }
        assertTrue(runCatching { model.videoFile(video) }.exceptionOrNull() is CancellationException)
        assertNull(model.state.value.media)
        assertFalse(downloads.single().exists())
    }

    @Test fun videoReplacesTruncatedCopyOnlyAfterSuccessfulDownloadAndReusesTheReplacement() {
        val old = folder.newFile().also { it.writeText("a") }
        scenario(initial.copy(media = MediaFile(video, old))) { model ->
            download = { throw IOException("network unavailable") }
            assertEquals("network unavailable", runCatching { model.videoFile(video) }.exceptionOrNull()?.message)
            assertFalse(downloads.single().exists())
            assertEquals(old, model.state.value.media?.file)
            assertTrue(old.exists())
            download = { it.writeText("abc") }
            val replacement = model.videoFile(video)
            assertEquals("abc", replacement.readText())
            assertFalse(old.exists())
            assertEquals(replacement, model.videoFile(video))
            assertEquals(2, downloads.size)
            model.closeMedia()
            assertFalse(replacement.exists())
        }
    }

    @Test fun failedAttachmentExportDeletesTemporaryDataAndReportsTheWriteError() = scenario { model ->
        val uri = content()
        `when`(resolver.openOutputStream(uri, "wt")).thenReturn(null)
        model.saveAttachment(video, uri).join()
        assertEquals("Could not save this file", model.state.value.notice)
        assertFalse(downloads.single().exists())
        val result = ByteArrayOutputStream()
        `when`(resolver.openOutputStream(uri, "wt")).thenReturn(result)
        model.saveAttachment(video, uri).join()
        assertEquals("abc", result.toString("UTF-8"))
        assertEquals("Attachment saved.", model.state.value.notice)
        assertEquals(2, downloads.size)
        assertTrue(downloads.none { it.exists() })
    }

    @Test fun exportOfAlreadyOpenVideoUsesItsLocalCopyAndReleasesItOnClose() {
        val local = folder.newFile().also { it.writeText("abc") }
        scenario(initial.copy(media = MediaFile(video, local))) { model ->
            val uri = content()
            val output = ByteArrayOutputStream()
            `when`(resolver.openOutputStream(uri, "wt")).thenReturn(output)
            model.saveMedia(uri)
            assertEquals("Attachment saved.", model.state.first { it.notice.isNotBlank() }.notice)
            assertEquals("abc", output.toString("UTF-8"))
            assertTrue(local.exists())
            model.closeMedia()
            assertFalse(local.exists())
            assertTrue(downloads.isEmpty())
        }
    }

    @Test fun changingAccountsWhilePreparingProfilePhotoDeletesTheCopyBeforeUpload() = scenario { model ->
        val uri = content()
        `when`(api.authenticationGeneration()).thenReturn(41L, 42L)
        model.updatePhoto(uri, banner = true).join()
        verify(resolver).openInputStream(uri)
        verify(api, times(2)).authenticationGeneration()
        verifyNoMoreInteractions(api)
        assertEquals(initial.user, model.state.value.user)
        assertEquals("", model.state.value.notice)
        assertTrue(imports.isEmpty())
    }

    @Test fun closingTheViewerDuringExportDefersDeletionUntilTheWriteCloses() {
        val local = folder.newFile().also { it.writeText("abc") }
        val opened = kotlinx.coroutines.CompletableDeferred<Unit>()
        val release = java.util.concurrent.CountDownLatch(1)
        scenario(initial.copy(media = MediaFile(video, local))) { model ->
            val uri = content()
            val output = ByteArrayOutputStream()
            `when`(resolver.openOutputStream(uri, "wt")).thenAnswer {
                opened.complete(Unit)
                check(release.await(10, java.util.concurrent.TimeUnit.SECONDS))
                output
            }
            model.saveMedia(uri)
            try {
                opened.await()
                model.closeMedia()
                assertNull(model.state.value.media)
                assertTrue(local.exists())
            } finally { release.countDown() }
            assertEquals("Attachment saved.", model.state.first { it.notice.isNotBlank() }.notice)
            assertEquals("abc", output.toString("UTF-8"))
            assertFalse(local.exists())
        }
    }

    @Test fun filesStagedBeforeAnEditCannotReplaceTheEditWhenImportFinishes() = scenario { model ->
        val message = ChatMessage("id", "me", "edit", "2026-01-01T10:00:00Z", false, "", "",
            emptyList(), emptyList(), false)
        val uri = content()
        model.stage(listOf(uri))
        model.edit(message)
        val draft = model.state.first { !it.importingHere }.draft
        verify(resolver).openInputStream(uri)
        assertEquals("id", draft.editing)
        assertEquals("edit", draft.text)
        assertTrue(draft.files.isEmpty())
        assertTrue(imports.isEmpty())
    }
}
