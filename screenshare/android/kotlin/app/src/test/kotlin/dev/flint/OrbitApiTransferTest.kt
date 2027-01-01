package dev.flint

import java.io.File
import java.io.IOException
import java.net.Proxy
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.test.runTest
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class OrbitApiTransferTest {
    @get:Rule val folder = TemporaryFolder()
    private val server = MockWebServer()
    private val target = BuildConfig.STORAGE_ORIGIN.toHttpUrl().newBuilder().addPathSegment("object").build()
    private val checksum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    private val clip = Attachment("video", "clip.mp4", "video/mp4", 3, checksum)
    private val source by lazy {
        StagedFile(folder.newFile().also { it.writeText("abc") }, "report.txt", "text/plain", checksum)
    }

    private fun scenario(check: suspend (OrbitApi) -> Unit) = runTest {
        server.use {
            val root = server.url("/api/v1/")
            val client = OkHttpClient.Builder().proxy(Proxy.NO_PROXY).callTimeout(5, TimeUnit.SECONDS)
                .followRedirects(false).followSslRedirects(false)
                .addInterceptor { chain ->
                    // Keep the production origin check. Route only the exact fixture URL to loopback
                    // before OkHttp resolves a host, and reject any unexpected network destination.
                    val request = chain.request()
                    val local = when {
                        request.url == target -> request.newBuilder().url(server.url("/object")).build()
                        request.url.host == root.host && request.url.port == root.port -> request
                        else -> error("Unexpected network destination")
                    }
                    chain.proceed(local)
                }.build()
            val sessions = object : SessionPersistence {
                override fun read() = ""
                override fun write(value: String) = error("No persistent session expected")
                override fun clear() = Unit
            }
            val api = OrbitApi(sessions, root, client)
            server.enqueue(MockResponse().setBody("""{"access_token":"initial","expires_in":900}""")
                .addHeader("Set-Cookie", "orbitchat_refresh=fixture; Path=/api/v1/auth; HttpOnly"))
            reply("""{"id":"me","username":"sam"}""")
            api.signIn("sam", "example", false, false)
            request("POST", "/api/v1/auth/login")
            request("GET", "/api/v1/users/me")
            check(api)
        }
    }

    private fun request(method: String, path: String): RecordedRequest {
        val req = requireNotNull(server.takeRequest(2, TimeUnit.SECONDS))
        assertEquals(method, req.method)
        assertEquals(path, req.path)
        return req
    }

    private fun reply(body: String = "{}", code: Int = 200) {
        server.enqueue(MockResponse().setResponseCode(code).setBody(body))
    }

    private fun prepare(url: String = target.toString()) {
        reply(JSONObject().put("id", "item").put("upload_url", url)
            .put("upload_fields", JSONObject().put("key", "scope/item").put("policy", "example")).toString())
    }

    @Test fun uploadsTheActualFileWithoutSessionHeadersThenPollsUntilVerified() = scenario { api ->
        prepare()
        reply("", 204)
        reply()
        reply("""{"state":"scanning"}""")
        reply("""{"state":"ready"}""")
        assertEquals("item", api.upload("chat", source))
        val prepared = request("POST", "/api/v1/uploads/prepare")
        assertEquals("Bearer initial", prepared.getHeader("Authorization"))
        val body = JSONObject(prepared.body.readUtf8())
        assertEquals("chat", body.getString("conversation_id"))
        assertEquals("attachment", body.getString("purpose"))
        assertEquals("report.txt", body.getString("filename"))
        assertEquals("text/plain", body.getString("content_type"))
        assertEquals(3L, body.getLong("size"))
        assertEquals(checksum, body.getString("checksum_sha256"))
        val upload = request("POST", "/object")
        assertNull(upload.getHeader("Authorization"))
        assertNull(upload.getHeader("Cookie"))
        val multipart = upload.body.readUtf8()
        assertTrue(multipart.contains("name=\"key\""))
        assertTrue(multipart.contains("\r\n\r\nscope/item\r\n"))
        assertTrue(multipart.contains("name=\"policy\""))
        assertTrue(multipart.contains("name=\"file\"; filename=\"report.txt\""))
        assertTrue(multipart.contains("\r\n\r\nabc\r\n"))
        request("POST", "/api/v1/uploads/item/complete")
        repeat(2) { request("GET", "/api/v1/uploads/item") }
        assertEquals(7, server.requestCount)
    }

    private fun expectUploadAttempt() {
        request("POST", "/api/v1/uploads/prepare")
        request("POST", "/object")
        request("POST", "/api/v1/uploads/item/complete")
    }

    @Test fun untrustedDestinationIsNeverContactedAndItsReservationIsReleased() = scenario { api ->
        prepare("https://untrusted.invalid/object")
        reply()
        val failure = runCatching { api.upload("chat", source) }.exceptionOrNull()
        assertTrue(failure is IOException)
        assertEquals("Untrusted upload target", failure?.message)
        request("POST", "/api/v1/uploads/prepare")
        request("DELETE", "/api/v1/uploads/item")
        assertEquals(4, server.requestCount)
        assertEquals("abc", source.file.readText())
    }

    @Test fun failedStorageTransferPreservesPrimaryErrorAndLocalCopyIfCleanupAlsoFails() = scenario { api ->
        prepare()
        reply("", 503)
        reply("", 500)
        val failure = runCatching { api.upload("chat", source) }.exceptionOrNull()
        assertEquals("Storage upload failed (503)", failure?.message)
        request("POST", "/api/v1/uploads/prepare")
        request("POST", "/object")
        request("DELETE", "/api/v1/uploads/item")
        assertEquals("abc", source.file.readText())
        assertEquals(5, server.requestCount)
    }

    @Test fun completionFailureDiscardsTheReservationWithoutPolling() = scenario { api ->
        prepare()
        reply()
        reply("""{"error":{"message":"Verification failed"}}""", 422)
        reply()
        val failure = runCatching { api.upload("chat", source) }.exceptionOrNull()
        assertEquals(422, (failure as HttpFailure).status)
        assertEquals("Verification failed", failure.message)
        expectUploadAttempt()
        request("DELETE", "/api/v1/uploads/item")
        assertEquals(6, server.requestCount)
    }

    @Test fun eachTerminalRejectionStopsPollingAndRemovesItsReservation() = scenario { api ->
        for (state in listOf("rejected", "expired", "deleted")) {
            prepare()
            reply()
            reply()
            reply("""{"state":"$state"}""")
            reply()
            val error = runCatching { api.upload("chat", source) }.exceptionOrNull()
            assertEquals(state, "The attachment could not be verified", error?.message)
            expectUploadAttempt()
            request("GET", "/api/v1/uploads/item")
            request("DELETE", "/api/v1/uploads/item")
        }
        assertEquals(17, server.requestCount)
    }

    @Test fun verificationBudgetIsBoundedEvenWhenTheServerNeverReportsReady() = scenario { api ->
        prepare()
        reply()
        reply()
        repeat(30) { reply("""{"state":"pending"}""") }
        reply()
        val error = runCatching { api.upload("chat", source) }.exceptionOrNull()
        assertEquals("Attachment verification is still pending", error?.message)
        expectUploadAttempt()
        repeat(30) { request("GET", "/api/v1/uploads/item") }
        request("DELETE", "/api/v1/uploads/item")
        assertEquals(36, server.requestCount)
    }

    @Test fun avatarUploadDoesNotSendConversationAndExpiredAccessRetriesOnlyVerification() = scenario { api ->
        prepare()
        reply()
        reply()
        reply("", 401)
        reply("""{"access_token":"renewed","expires_in":900}""")
        reply("""{"state":"ready"}""")
        assertEquals("item", api.upload("", source, "avatar", api.authenticationGeneration()))
        val body = JSONObject(request("POST", "/api/v1/uploads/prepare").body.readUtf8())
        assertEquals("avatar", body.getString("purpose"))
        assertFalse(body.has("conversation_id"))
        request("POST", "/object")
        request("POST", "/api/v1/uploads/item/complete")
        assertEquals("Bearer initial", request("GET", "/api/v1/uploads/item").getHeader("Authorization"))
        assertEquals("orbitchat_refresh=fixture", request("POST", "/api/v1/auth/refresh").getHeader("Cookie"))
        assertEquals("Bearer renewed", request("GET", "/api/v1/uploads/item").getHeader("Authorization"))
        assertEquals(8, server.requestCount)
    }

    @Test fun invalidatedSessionCannotStartProfileUpload() = scenario { api ->
        val old = api.authenticationGeneration()
        api.signOut(revoke = false)
        val error = runCatching { api.upload("", source, "avatar", old) }.exceptionOrNull()
        assertTrue(error is CancellationException)
        assertEquals(2, server.requestCount)
    }

    @Test fun downloadSizeFailuresLeaveTheOriginalUntouchedAndNoPartialFiles() = scenario { api ->
        val destination = folder.newFile().also { it.writeText("old") }
        for (body in listOf("ab", "abcd")) {
            reply(body)
            val error = runCatching { api.download(clip, destination) }.exceptionOrNull()
            assertTrue(error is IOException)
            assertEquals("old", destination.readText())
            assertEquals(listOf(destination), folder.root.listFiles()!!.toList())
        }
        reply("abc")
        api.download(clip.copy(sha = checksum.uppercase()), destination)
        assertEquals("abc", destination.readText())
        assertEquals(listOf(destination), folder.root.listFiles()!!.toList())
    }

    @Test fun verifiedFileCannotReplaceANonemptyDirectoryAndTemporaryFileIsRemoved() = scenario { api ->
        val destination = folder.newFolder()
        val existing = File(destination, "keep").apply { writeText("old") }
        reply("abc")
        val error = runCatching { api.download(clip, destination) }.exceptionOrNull()
        assertEquals("Cannot save attachment", error?.message)
        assertEquals("old", existing.readText())
        assertEquals(listOf(destination), folder.root.listFiles()!!.toList())
    }

    private fun range(body: String, start: Int = 0, end: Int = 2, total: Int = 3) {
        server.enqueue(MockResponse().setResponseCode(206)
            .setHeader("Content-Range", "bytes $start-$end/$total").setBody(body))
    }

    @Test fun failedVideoRangeDoesNotPoisonTheBlockCacheAndCloseForbidsFurtherReads() = scenario { api ->
        val source = api.videoSource(clip)
        val output = ByteArray(5) { '!'.code.toByte() }
        source.use {
            range("abc", total = 4)
            assertEquals("Video byte range was unavailable",
                runCatching { source.readAt(0, output, 0, 3) }.exceptionOrNull()?.message)
            range("abcd")
            assertEquals("Unexpected video range length",
                runCatching { source.readAt(0, output, 0, 3) }.exceptionOrNull()?.message)
            assertArrayEquals("!!!!!".toByteArray(), output)
            range("abc")
            assertEquals(2, source.readAt(1, output, 2, 3))
            assertArrayEquals("!!bc!".toByteArray(), output)
            assertEquals(1, source.readAt(0, output, 1, 1))
            assertArrayEquals("!abc!".toByteArray(), output)
            repeat(3) {
                val req = request("GET", "/api/v1/uploads/video/content")
                assertEquals("identity", req.getHeader("Accept-Encoding"))
                assertEquals("bytes=0-2", req.getHeader("Range"))
                assertEquals("\"sha256:$checksum\"", req.getHeader("If-Range"))
            }
        }
        assertEquals("Video source is closed",
            runCatching { source.readAt(0, output, 0, 1) }.exceptionOrNull()?.message)
        assertEquals(5, server.requestCount)
    }

    @Test fun rangeReadAcrossBlockBoundaryUsesOnlyTheRemainingBytesAndNoInvalidValidator() = scenario { api ->
        val block = 256 * 1024
        api.videoSource(clip.copy(bytes = block + 3L, sha = "unavailable")).use { source ->
            range("x".repeat(block), end = block - 1, total = block + 3)
            range("end", start = block, end = block + 2, total = block + 3)
            val output = ByteArray(6) { '!'.code.toByte() }
            assertEquals(5, source.readAt(block - 2L, output, 0, output.size))
            assertArrayEquals("xxend!".toByteArray(), output)
            val first = request("GET", "/api/v1/uploads/video/content")
            val second = request("GET", "/api/v1/uploads/video/content")
            assertEquals("bytes=0-262143", first.getHeader("Range"))
            assertEquals("bytes=262144-262146", second.getHeader("Range"))
            assertNull(first.getHeader("If-Range"))
            assertNull(second.getHeader("If-Range"))
            assertEquals(-1, source.readAt(block + 3L, output, 0, 1))
            assertEquals(4, server.requestCount)
        }
    }

    @Test fun closingTheSourceInterruptsAnInFlightRangeWithoutPublishingPartialBytes() = scenario { api ->
        val source = api.videoSource(clip)
        val output = ByteArray(3)
        server.enqueue(MockResponse().setSocketPolicy(okhttp3.mockwebserver.SocketPolicy.NO_RESPONSE))
        val read = kotlinx.coroutines.coroutineScope {
            val result = async(Dispatchers.IO) { runCatching { source.readAt(0, output, 0, 3) } }
            try {
                request("GET", "/api/v1/uploads/video/content")
            } finally { source.close() }
            result.await()
        }
        val error = read.exceptionOrNull()
        assertTrue(error is IOException)
        assertFalse(error is java.io.InterruptedIOException)
        assertArrayEquals(ByteArray(3), output)
        assertEquals(3, server.requestCount)
    }

    @Test fun rejectedMediaGrantRetriesWithOnlySupportedDistinctCodecs() = scenario { api ->
        reply("", 401)
        reply("""{"access_token":"replacement","expires_in":900}""")
        reply("""{"participant_token":"example"}""")
        val response = api.mediaToken("chat", JSONArray(listOf("h264", "vp9", "other", "h264", "av1")))
        assertEquals("example", response.getString("participant_token"))
        val first = request("POST", "/api/v1/media/token")
        request("POST", "/api/v1/auth/refresh")
        val second = request("POST", "/api/v1/media/token")
        assertEquals("Bearer initial", first.getHeader("Authorization"))
        assertEquals("Bearer replacement", second.getHeader("Authorization"))
        val sent = first.body.readUtf8()
        assertEquals(sent, second.body.readUtf8())
        val body = JSONObject(sent)
        assertEquals("direct_call", body.getString("resource_type"))
        assertEquals("chat", body.getString("resource_id"))
        val codecs = body.getJSONArray("video_receive_codecs")
        assertEquals(listOf("h264", "vp9", "av1"), (0 until codecs.length()).map(codecs::getString))
    }

    @Test fun callListAndAnswerAreScopedToTheConversationAndPreserveExpiry() = scenario { api ->
        val invite = JSONObject("""{"call_id":"c","conversation_id":"chat","caller_id":"sam",
            "state":"ringing","expires_at":"2030-01-01T10:00:00Z"}""")
        reply(JSONObject().put("items", JSONArray().put(invite)).toString())
        reply(invite.put("state", "accepted").toString())
        val ringing = CallInvite("c", "chat", "sam", "ringing", "2030-01-01T10:00:00Z")
        assertEquals(listOf(ringing), api.callList())
        assertEquals(ringing.copy(state = "accepted"), api.callAction("chat", "c", "accept"))
        request("GET", "/api/v1/media/direct-calls")
        val body = JSONObject(request("POST", "/api/v1/media/direct-calls/chat").body.readUtf8())
        assertEquals("c", body.getString("call_id"))
        assertEquals("accept", body.getString("action"))
    }

    @Test fun conversationPageOmitsSelfOnlyThreadsAndSelectsThePeer() = scenario { api ->
        reply("""{"items":[
            {"id":"empty","participants":[]},
            {"id":"self","participants":[{"id":"me"}]},
            {"id":"pair","participants":[{"id":"me"},{"id":"other","username":"sam","display_name":"Sam"}]}
        ]}""")
        val own = Person("me", "alex", "Alex", "", "")
        val other = Person("other", "sam", "Sam", "", "")
        assertEquals(listOf(Conversation("pair", other)), api.conversations(own))
        request("GET", "/api/v1/direct-conversations")
    }

    @Test fun historyKeepsOpaquePageCursorAndOrdersReactionsAndAttachmentRows() = scenario { api ->
        reply("""{"items":[
            {"id":"new","created_at":"2026-01-02T00:00:00Z",
             "reactions":[{"emoji":"","user_id":"unknown"},{"emoji":"!","user_id":"sam"}]},
            {"id":"old","created_at":"2026-01-01T00:00:00Z",
             "attachments":[{"upload_id":"u","filename":"report.txt","content_type":"text/plain","size":3}]}
        ],"next_cursor":"opaque+/="}""")
        reply("""{"items":[]}""")
        val page = api.messages("chat")
        assertEquals(listOf("old", "new"), page.messages.map { it.id })
        assertEquals(listOf(MessageReaction("!", "sam")), page.messages.last().reactions)
        assertEquals(Attachment("u", "report.txt", "text/plain", 3, ""), page.messages.first().attachments.single())
        assertEquals("opaque+/=", page.cursor)
        assertEquals(MessagePage(emptyList(), ""), api.messages("chat", page.cursor))
        request("GET", "/api/v1/direct-conversations/chat/messages?limit=50")
        val next = requireNotNull(server.takeRequest(2, TimeUnit.SECONDS)).requestUrl!!
        assertEquals("opaque+/=", next.queryParameter("cursor"))
        assertEquals("50", next.queryParameter("limit"))
    }
}
