import org.gradle.testing.jacoco.tasks.JacocoReport

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
    id("jacoco")
}

if (file("google-services.json").exists()) {
    apply(plugin = "com.google.gms.google-services")
}
// Opt-in only: `-PflintLocalStack=true` points a debug build at the emulator-visible
// local compose stack (10.0.2.2). Release keeps the production origins.
val localStack = providers.gradleProperty("flintLocalStack").orNull == "true"
val localApi = providers.gradleProperty("flintLocalApi").orNull ?: "http://10.0.2.2:8000/api/v1/"
val localMedia = providers.gradleProperty("flintLocalMedia").orNull ?: "ws://10.0.2.2:7880"
val localStorage = providers.gradleProperty("flintLocalStorage").orNull ?: "http://10.0.2.2:9000"
android {
    namespace = "dev.flint"
    compileSdk = 35
    testOptions.unitTests.isIncludeAndroidResources = true
    buildToolsVersion = "35.0.0"
    defaultConfig {
        applicationId = "dev.flint"
        minSdk = 28
        targetSdk = 35
        versionCode = providers.gradleProperty("flintVersionCode").get().toInt()
        versionName = providers.gradleProperty("flintVersionName").get()
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        manifestPlaceholders["usesCleartextTraffic"] = "false"
    }
    buildTypes {
        debug {
            applicationIdSuffix = ".kotlin"
            if (localStack) {
                buildConfigField("String", "API_BASE_URL", "\"$localApi\"")
                buildConfigField("String", "MEDIA_ORIGIN", "\"$localMedia\"")
                buildConfigField("String", "STORAGE_ORIGIN", "\"$localStorage\"")
                manifestPlaceholders["usesCleartextTraffic"] = "true"
            } else {
                buildConfigField("String", "API_BASE_URL", "\"https://ghostdrive.zapto.org/api/v1/\"")
                buildConfigField("String", "MEDIA_ORIGIN", "\"wss://ghostdrive.zapto.org:9447\"")
                buildConfigField("String", "STORAGE_ORIGIN", "\"https://ghostdrive.zapto.org:9443\"")
            }
        }
        release {
            buildConfigField("String", "API_BASE_URL", "\"https://ghostdrive.zapto.org/api/v1/\"")
            buildConfigField("String", "MEDIA_ORIGIN", "\"wss://ghostdrive.zapto.org:9447\"")
            buildConfigField("String", "STORAGE_ORIGIN", "\"https://ghostdrive.zapto.org:9443\"")
        }
    }
    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "armeabi-v7a", "x86_64")
        }
    }
    buildFeatures { compose = true; buildConfig = true }
    lint { disable += "NullSafeMutableLiveData" }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
kotlin { jvmToolchain(17) }
dependencies {
    implementation(platform("androidx.compose:compose-bom:2025.08.01"))
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.fragment:fragment:1.5.4")
    implementation("androidx.core:core:1.13.1")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-core")
    implementation("androidx.lifecycle:lifecycle-viewmodel-ktx:2.9.2")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.2")
    implementation("io.livekit:livekit-android:2.29.0")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("com.google.firebase:firebase-messaging:25.1.3")
    androidTestImplementation(platform("androidx.compose:compose-bom:2025.08.01"))
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.7.0")
    androidTestImplementation("com.squareup.okhttp3:mockwebserver:4.12.0")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
    testImplementation(platform("androidx.compose:compose-bom:2025.08.01"))
    testImplementation("androidx.compose.ui:ui-test-junit4")
    testImplementation("org.robolectric:robolectric:4.18")
    testImplementation("org.mockito:mockito-core:5.18.0")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.9.0")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")
    testImplementation("com.squareup.okhttp3:mockwebserver:4.12.0")
}

// Keep JVM coverage generation in the existing Android test job. The reports
// cover both Java and Kotlin sources and are consumed by the repository-root
// SonarScanner through sonar.coverage.jacoco.xmlReportPaths.
fun registerJacocoUnitTestReport(variant: String) {
    val capitalized = variant.replaceFirstChar { it.uppercase() }
    tasks.register<JacocoReport>("jacoco${capitalized}UnitTestReport") {
        group = "verification"
        description = "Generate JaCoCo XML coverage for the $variant JVM unit tests"
        dependsOn("test${capitalized}UnitTest")

        reports {
            xml.required.set(true)
            html.required.set(false)
            csv.required.set(false)
        }

        val excluded = listOf(
            "**/R.class",
            "**/R\\$*.class",
            "**/BuildConfig.*",
            "**/Manifest*.*",
            "**/*_Factory.class",
            "**/*_MembersInjector.class",
            "**/*_HiltModules*.*",
        )
        classDirectories.setFrom(
            fileTree(layout.buildDirectory.dir("tmp/kotlin-classes/$variant")) {
                exclude(excluded)
            },
            fileTree(layout.buildDirectory.dir("intermediates/javac/$variant/compile${capitalized}JavaWithJavac/classes")) {
                exclude(excluded)
            },
        )
        sourceDirectories.setFrom(files("src/main/java", "src/main/kotlin"))
        executionData.setFrom(
            fileTree(layout.buildDirectory) {
                include(
                    "jacoco/test${capitalized}UnitTest.exec",
                    "outputs/unit_test_code_coverage/${variant}UnitTest/test${capitalized}UnitTest.exec",
                    "outputs/unit_test_code_coverage/${variant}UnitTest/test${capitalized}UnitTest.ec",
                )
            },
        )
    }
}

registerJacocoUnitTestReport("debug")
registerJacocoUnitTestReport("release")

// Robolectric loads Compose classes without a file URL. Collect their probes
// while leaving the JVM's dynamically generated reflection accessors alone.
tasks.withType<Test>().configureEach {
    extensions.configure<org.gradle.testing.jacoco.plugins.JacocoTaskExtension> {
        isIncludeNoLocationClasses = true
        excludes = listOf("jdk.internal.*")
    }
}
