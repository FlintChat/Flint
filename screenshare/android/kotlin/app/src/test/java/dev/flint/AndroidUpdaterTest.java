package dev.flint;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import androidx.core.content.FileProvider;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.content.pm.SigningInfo;
import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.List;
import javax.net.ssl.HttpsURLConnection;
import org.json.JSONObject;
import org.junit.Before;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.mockito.MockedConstruction;
import org.mockito.MockedStatic;

import static org.junit.Assert.*;
import static org.mockito.Mockito.*;

public class AndroidUpdaterTest {
    private static final String BASE = "https://ghostdrive.zapto.org/native/android/";
    private static final String FEED = BASE + "mobile-update-manifest.json";
    private static final String APK = BASE + "releases/1.2.3/Flint-1.2.3-arm64.apk";
    // Independent SHA-256 vectors for the APK ("abc") and signing identity ("hello").
    private static final String DIGEST = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    private static final String SIGNER = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    @Rule public TemporaryFolder files = new TemporaryFolder();
    private final Activity activity = mock(Activity.class);
    private final PackageManager manager = mock(PackageManager.class);
    private final PackageInfo installed = mock(PackageInfo.class);
    private final ArrayDeque<HttpsURLConnection> replies = new ArrayDeque<>();
    private final List<String> requests = new ArrayList<>();
    private final AndroidUpdater updater = new AndroidUpdater(activity, 35, new String[]{"arm64-v8a"}, url -> {
        requests.add(url.toString());
        return replies.remove();
    });

    @Before public void setup() throws Exception {
        when(activity.getPackageName()).thenReturn("dev.flint");
        when(activity.getPackageManager()).thenReturn(manager);
        when(activity.getFilesDir()).thenReturn(files.getRoot());
        when(manager.getPackageInfo("dev.flint", PackageManager.GET_SIGNING_CERTIFICATES)).thenReturn(installed);
        when(manager.canRequestPackageInstalls()).thenReturn(true);
        installed.packageName = "dev.flint";
        installed.versionName = "1.2.2";
        when(installed.getLongVersionCode()).thenReturn(122L);
        installed.signingInfo = mock(SigningInfo.class);
        Signature signature = mock(Signature.class);
        when(signature.toByteArray()).thenReturn("hello".getBytes(StandardCharsets.UTF_8));
        when(installed.signingInfo.getApkContentsSigners()).thenReturn(new Signature[]{signature});
    }

    private JSONObject manifest() throws Exception {
        return new JSONObject().put("schema", 1).put("package", "dev.flint").put("abi", "arm64-v8a")
            .put("version", "1.2.3").put("version_code", 123).put("url", APK)
            .put("bytes", 3).put("min_sdk", 28).put("sha256", DIGEST).put("apk_signer_sha256", SIGNER);
    }

    private HttpsURLConnection reply(Object body) throws IOException {
        HttpsURLConnection connection = mock(HttpsURLConnection.class);
        when(connection.getResponseCode()).thenReturn(200);
        when(connection.getInputStream()).thenReturn(
            new ByteArrayInputStream(body.toString().getBytes(StandardCharsets.UTF_8)));
        replies.add(connection);
        return connection;
    }

    @Test public void unsupportedAbiNeverContactsTheFeed() throws Exception {
        AndroidUpdater unsupported = new AndroidUpdater(activity, 35, new String[]{"x86_64"},
            url -> { throw new AssertionError("Unexpected update request"); });
        AndroidUpdater.Result result = unsupported.updateNow();
        assertFalse(result.available);
        assertNull(result.action);
        assertTrue(result.status.contains("ARM64"));
    }

    @Test public void newerVersionIsOfferedAndJniResultDoesNotExposeManifest() throws Exception {
        HttpsURLConnection feed = reply(manifest());
        JSONObject result = new JSONObject(updater.check());
        assertTrue(result.getBoolean("available"));
        assertTrue(result.getString("status").contains("1.2.3"));
        assertEquals(2, result.length());
        assertEquals(List.of(FEED), requests);
        verify(feed).setInstanceFollowRedirects(false);
        verify(feed).setConnectTimeout(15000);
        verify(feed).setReadTimeout(30000);
        verify(feed).disconnect();
    }

    @Test public void rejectsForeignInstallBeforeFetchingMetadata() throws Exception {
        when(activity.getPackageName()).thenReturn("dev.flint.kotlin");
        assertFalse(updater.checkForUpdate().available);
        assertTrue(requests.isEmpty());
    }

    @Test public void noInstallWithoutFreshCheck() throws Exception {
        JSONObject result = new JSONObject(updater.install());
        assertFalse(result.getBoolean("available"));
        assertEquals("Check for updates first.", result.getString("status"));
        assertTrue(requests.isEmpty());
        verify(activity, never()).runOnUiThread(any());
    }

    @Test public void equalAndOlderReleasesNeverStartAnInstall() throws Exception {
        for (int code : new int[]{122, 121}) {
            reply(manifest().put("version_code", code));
            AndroidUpdater.Result result = updater.updateNow();
            assertFalse(result.available);
            assertNull(result.action);
            assertTrue(result.status.contains("1.2.2"));
        }
        assertEquals(List.of(FEED, FEED), requests);
        verify(manager, never()).canRequestPackageInstalls();
    }

    @Test public void rejectsUnsafeMetadataBeforeLookingUpInstalledPackage() throws Exception {
        Object[][] invalid = {
            {"schema", 2}, {"package", "dev.other"}, {"abi", "x86_64"},
            {"min_sdk", 27}, {"min_sdk", 36}, {"version_code", 0}, {"version_code", 2100000001L},
            {"bytes", 0}, {"bytes", 134217729L}, {"sha256", "0".repeat(63)},
            {"sha256", "G".repeat(64)}, {"url", APK + "?other=1"}, {"url", APK.replace("https:", "http:")},
            {"url", APK.replace("1.2.3", "1.2.4")}, {"version", "01.2.3"}, {"version", "../1.2.3"}
        };
        for (Object[] field : invalid) {
            HttpsURLConnection feed = reply(manifest().put((String) field[0], field[1]));
            assertThrows(field[0].toString(), IOException.class, updater::checkForUpdate);
            verify(feed).disconnect();
        }
        verify(manager, never()).getPackageInfo(anyString(), anyInt());
    }

    @Test public void manifestLimitIsInclusiveAndNewFailureClearsPriorOffer() throws Exception {
        String body = manifest().put("version_code", 2100000000L).put("bytes", 134217728L)
            .put("min_sdk", 35).toString();
        String full = body + " ".repeat(16384 - body.length());
        reply(full);
        assertTrue(updater.checkForUpdate().available);
        HttpsURLConnection oversized = reply(full + " ");
        assertEquals("Manifest too large", assertThrows(IOException.class, updater::checkForUpdate).getMessage());
        verify(oversized).disconnect();
        assertFalse(updater.prepareInstall().available);
        assertEquals(List.of(FEED, FEED), requests);
    }

    @Test public void redirectAndServiceErrorsReleaseTransportWithoutReadingBody() throws Exception {
        for (int status : new int[]{301, 307, 404, 500}) {
            HttpsURLConnection feed = reply(manifest());
            when(feed.getResponseCode()).thenReturn(status);
            assertThrows(IOException.class, updater::checkForUpdate);
            verify(feed, never()).getInputStream();
            verify(feed).disconnect();
        }
    }

    @Test public void rejectsUnknownOrAmbiguousSigningIdentity() throws Exception {
        reply(manifest().put("apk_signer_sha256", DIGEST));
        assertThrows(IOException.class, updater::checkForUpdate);
        when(installed.signingInfo.hasMultipleSigners()).thenReturn(true);
        reply(manifest());
        assertThrows(IOException.class, updater::checkForUpdate);
        when(installed.signingInfo.getApkContentsSigners()).thenReturn(new Signature[0]);
        reply(manifest());
        assertThrows(IOException.class, updater::checkForUpdate);
        installed.signingInfo = null;
        reply(manifest());
        assertThrows(IOException.class, updater::checkForUpdate);
        assertFalse(updater.prepareInstall().available);
    }

    @Test public void revalidationRejectsChangedVersionPathSizeOrHashBeforeDownload() throws Exception {
        for (JSONObject changed : List.of(manifest().put("version_code", 124), manifest().put("bytes", 4),
                manifest().put("sha256", SIGNER), manifest().put("version", "1.2.4")
                    .put("url", APK.replace("1.2.3", "1.2.4")))) {
            reply(manifest());
            reply(changed);
            AndroidUpdater.Result result = updater.updateNow();
            assertFalse(result.available);
            assertNull(result.action);
            assertTrue(result.status.contains("update changed"));
            assertFalse(updater.prepareInstall().available);
        }
        assertFalse(new File(files.getRoot(), "updates").exists());
    }

    @Test public void invalidDownloadsPreservePriorVerifiedApkAndRemoveTemporaryFiles() throws Exception {
        File directory = files.newFolder("updates");
        File existing = new File(directory, "update.apk");
        byte[] prior = "previous".getBytes(StandardCharsets.UTF_8);
        Files.write(existing.toPath(), prior);
        for (String payload : List.of("ab", "abd", "abcd")) {
            reply(manifest());
            reply(manifest());
            HttpsURLConnection download = reply(payload);
            IOException error = assertThrows(IOException.class, updater::updateNow);
            assertEquals(payload.length() > 3 ? "APK exceeds declared size" : "APK integrity mismatch",
                error.getMessage());
            verify(download).disconnect();
            assertArrayEquals(new String[]{"update.apk"}, directory.list());
            assertArrayEquals(prior, Files.readAllBytes(existing.toPath()));
        }
        verify(manager, never()).getPackageArchiveInfo(anyString(), anyInt());
    }

    @Test public void matchingBytesStillRequireAnIdentifiablePackageWithTheInstalledSigner() throws Exception {
        PackageInfo candidate = mock(PackageInfo.class);
        candidate.packageName = installed.packageName;
        candidate.versionName = "1.2.3";
        candidate.applicationInfo = mock(ApplicationInfo.class);
        candidate.applicationInfo.minSdkVersion = 28;
        when(candidate.getLongVersionCode()).thenReturn(123L);
        when(manager.getPackageArchiveInfo(anyString(), eq(PackageManager.GET_SIGNING_CERTIFICATES)))
            .thenReturn(null, candidate);
        for (String error : List.of("APK identity mismatch", "APK signer mismatch")) {
            requests.clear();
            reply(manifest());
            reply(manifest());
            reply("abc");
            assertEquals(error, assertThrows(IOException.class, updater::updateNow).getMessage());
            assertEquals(List.of(FEED, FEED, APK), requests);
            assertArrayEquals(new String[0], new File(files.getRoot(), "updates").list());
        }
    }

    @Test public void versionInstalledDuringCheckStopsBeforeDownload() throws Exception {
        reply(manifest());
        reply(manifest());
        when(installed.getLongVersionCode()).thenReturn(122L, 123L);
        AndroidUpdater.Result result = updater.updateNow();
        assertFalse(result.available);
        assertNull(result.action);
        assertEquals(List.of(FEED, FEED), requests);
        assertFalse(updater.prepareInstall().available);
    }

    @Test public void blockedUpdatesDirectoryPreventsDownloadingBytes() throws Exception {
        File conflict = files.newFile("updates");
        reply(manifest());
        reply(manifest());
        IOException error = assertThrows(IOException.class, updater::updateNow);
        assertEquals("Update directory unavailable", error.getMessage());
        assertTrue(conflict.isFile());
        assertEquals(List.of(FEED, FEED), requests);
    }

    @Test public void onlyVerifiedApkIsExposedWithReadPermissionForUserConfirmation() throws Exception {
        reply(manifest());
        reply(manifest());
        reply("abc");
        PackageInfo candidate = mock(PackageInfo.class);
        candidate.packageName = installed.packageName;
        candidate.versionName = "1.2.3";
        candidate.applicationInfo = mock(ApplicationInfo.class);
        candidate.applicationInfo.minSdkVersion = 28;
        candidate.signingInfo = installed.signingInfo;
        when(candidate.getLongVersionCode()).thenReturn(123L);
        when(manager.getPackageArchiveInfo(anyString(), eq(PackageManager.GET_SIGNING_CERTIFICATES)))
            .thenReturn(candidate);
        File apk = new File(files.getRoot(), "updates/update.apk");
        Uri content = mock(Uri.class);
        try (MockedStatic<FileProvider> provider = mockStatic(FileProvider.class);
             MockedConstruction<Intent> intents = mockConstruction(Intent.class, withSettings().defaultAnswer(RETURNS_SELF))) {
            provider.when(() -> FileProvider.getUriForFile(activity, "dev.flint.updates", apk)).thenReturn(content);
            AndroidUpdater.Result result = updater.updateNow();
            assertFalse(result.available);
            assertEquals(1, intents.constructed().size());
            assertSame(intents.constructed().get(0), result.action);
            verify(result.action).setDataAndType(content, "application/vnd.android.package-archive");
            verify(result.action).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            verify(activity, never()).startActivity(any());
            assertArrayEquals("abc".getBytes(StandardCharsets.UTF_8), Files.readAllBytes(apk.toPath()));
        }
    }
}
