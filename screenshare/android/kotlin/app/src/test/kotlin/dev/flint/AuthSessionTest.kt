package dev.flint

import java.util.concurrent.TimeUnit
import kotlinx.coroutines.runBlocking
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class AuthSessionTest {
    private class Sessions(var raw: String = "") : SessionPersistence {
        override fun read() = raw
        override fun write(value: String) { raw = value }
        override fun clear() { raw = "" }
    }

    private val sessions = Sessions()
    private val server = MockWebServer()
    private val http = OkHttpClient.Builder().callTimeout(5, TimeUnit.SECONDS).build()
    private fun client() = OrbitApi(sessions, server.url("/api/v1/"), http)
    private fun scenario(check: suspend (OrbitApi) -> Unit) = runBlocking {
        server.use { check(client()) }
    }
    private fun request() = requireNotNull(server.takeRequest(1, TimeUnit.SECONDS))
    private fun reply(body: String, status: Int = 200, cookie: String? = null) {
        server.enqueue(MockResponse().setResponseCode(status).setBody(body).apply {
            if (cookie != null) addHeader("Set-Cookie", cookie)
        })
    }

    private fun grant(cookie: String? = "orbitchat_refresh=fresh; Path=/api/v1/auth; HttpOnly",
                      expires: String = "2099-01-01T00:00:00Z") {
        reply("""{"access_token":"short","expires_in":900,"session":{"expires_at":"$expires"}}""", cookie = cookie)
        reply("""{"id":"me","username":"sam"}""")
    }

    @Test fun registrationUsesTrimmedDisplayNameButKeepsThePasswordIntactAndClearsPriorSession() =
        scenario { api ->
            sessions.raw = "previous"
            grant()
            val person = api.signIn(" sam ", " test only ", false, true)
            assertEquals("me", person.id)
            val registration = request()
            assertEquals("POST", registration.method)
            assertEquals("/api/v1/auth/register", registration.path)
            val payload = JSONObject(registration.body.readUtf8())
            assertEquals("sam", payload.getString("username"))
            assertEquals("sam", payload.getString("display_name"))
            assertEquals(" test only ", payload.getString("password"))
            assertNull(registration.getHeader("Authorization"))
            assertEquals("Bearer short", request().getHeader("Authorization"))
            assertEquals("", sessions.raw)
            assertNull(client().restore())
            assertEquals(2, server.requestCount)
        }

    private fun saved(header: String, expires: String = "") =
        JSONObject().put("refresh", header).put("expires", expires).toString()

    @Test fun expiredOrUnparseableSessionsAreClearedBeforeContactingServer() = scenario { api ->
        for (expiry in listOf("1970-01-01T00:00:00Z", "not-an-instant")) {
            sessions.raw = saved("orbitchat_refresh=expired; Path=/", expiry)
            assertNull(api.restore())
            assertEquals("", sessions.raw)
        }
        assertEquals(0, server.requestCount)
    }

    @Test fun refreshRejectsWrongNamesPathsDomainsAndSecureCookiesOnCleartext() = scenario { api ->
        for (header in listOf("unknown=value; Path=/", "orbitchat_refresh=x; Path=/other",
            "orbitchat_refresh=x; Path=/; Domain=localhost",
            "orbitchat_refresh=x; Path=/; Secure", "invalid")) {
            sessions.raw = saved(header)
            assertNull(header, api.restore())
        }
        assertEquals(0, server.requestCount)
    }

    @Test fun expiredRefreshCookieDoesNotSendCredentialsAndClearsUnusableSession() = scenario { api ->
        sessions.raw = saved("orbitchat_refresh=x; Path=/; Max-Age=0")
        assertNull(api.restore())
        assertEquals("", sessions.raw)
        assertEquals(0, server.requestCount)
    }

    @Test fun rejectedRefreshClearsSessionWithoutCallingLogoutOrRetrying() = scenario { api ->
        sessions.raw = saved("orbitchat_refresh=previous; Path=/")
        reply("{}", 401)
        assertNull(api.restore())
        assertEquals("", sessions.raw)
        assertEquals(1, server.requestCount)
        val refresh = request()
        assertEquals("/api/v1/auth/refresh", refresh.path)
        assertEquals("orbitchat_refresh=previous", refresh.getHeader("Cookie"))
        assertNull(refresh.getHeader("Authorization"))
    }

    @Test fun transientRefreshErrorKeepsTheOriginalCookieForTheNextAttempt() = scenario { api ->
        val original = saved("orbitchat_refresh=previous; Path=/")
        sessions.raw = original
        reply("Unavailable", 503)
        try {
            api.restore()
            fail("temporary failures must be distinguishable from expired login")
        } catch (failure: HttpFailure) {
            assertEquals(503, failure.status)
            assertEquals("Server request failed (503)", failure.message)
        }
        assertEquals(original, sessions.raw)
        grant()
        assertEquals("me", api.restore()?.id)
        repeat(2) { assertEquals("orbitchat_refresh=previous", request().getHeader("Cookie")) }
        assertEquals("Bearer short", request().getHeader("Authorization"))
        val rotated = JSONObject(sessions.raw)
        assertTrue(rotated.getJSONObject("cookies").getString("orbitchat_refresh").startsWith("orbitchat_refresh=fresh;"))
        assertFalse(rotated.has("access_token"))
    }

    @Test fun rememberNeverPersistsAnExpiredOrMalformedSessionGrant() = scenario { api ->
        for (expiry in listOf("", "not-a-date", "1970-01-01T00:00:00Z")) {
            grant(expires = expiry)
            assertEquals("me", api.signIn("sam", "fixture", true, false).id)
            assertEquals("", sessions.raw)
        }
        assertEquals(6, server.requestCount)
    }

    @Test fun logoutRevokesOnceAndNeverResendsSessionAfterServerFailure() = scenario { api ->
        grant()
        api.signIn("sam", "fixture", true, false)
        assertTrue(sessions.raw.isNotBlank())
        request()
        request()
        reply("{}", 503)
        api.signOut()
        assertEquals("", sessions.raw)
        val logout = request()
        assertEquals("POST", logout.method)
        assertEquals("/api/v1/auth/logout", logout.path)
        assertEquals("Bearer short", logout.getHeader("Authorization"))
        assertEquals("orbitchat_refresh=fresh", logout.getHeader("Cookie"))
        api.signOut()
        assertNull(api.restore())
        assertEquals(3, server.requestCount)
    }

    @Test fun oldGenerationCannotIssueRequestsAfterAccountReplacement() = scenario { api ->
        grant()
        api.signIn("sam", "fixture", true, false)
        val generation = api.authenticationGeneration()
        grant()
        api.signIn("sam", "fixture", false, false)
        try {
            api.call("GET", "users/me", expectedGeneration = generation)
            fail("stale request must be cancelled before the network call")
        } catch (_: kotlinx.coroutines.CancellationException) {
            assertEquals(4, server.requestCount)
            assertEquals("", sessions.raw)
        }
    }

    @Test fun loginErrorTrimsAndBoundsServerDetailsWithoutSavingCookies() = scenario { api ->
        val error = JSONObject().put("error", JSONObject().put("message", "  " + "x".repeat(300)))
        reply(error.toString(), 403, "orbitchat_refresh=ignored; Path=/")
        try {
            api.signIn("sam", "fixture", true, false)
            fail("rejected sign-in must not return a user")
        } catch (failure: HttpFailure) {
            assertEquals(403, failure.status)
            assertEquals("x".repeat(240), failure.message)
        }
        assertEquals("", sessions.raw)
        assertEquals(1, server.requestCount)
    }

    @Test fun pushSubscriptionAndRemovalCarryTheCorrectBodyAndAccessToken() = scenario { api ->
        grant()
        api.signIn("sam", "fixture", false, false)
        request()
        request()
        reply("", 204)
        reply("", 204)
        api.registerPushToken("test-device")
        api.unregisterPushToken("test-device")
        for (method in listOf("POST", "DELETE")) {
            val call = request()
            assertEquals(method, call.method)
            assertEquals("/api/v1/users/me/push-subscriptions", call.path)
            assertEquals("Bearer short", call.getHeader("Authorization"))
            val body = JSONObject(call.body.readUtf8())
            assertEquals("test-device", body.getString("token"))
            assertEquals("android", body.getString("platform"))
        }
    }
}
