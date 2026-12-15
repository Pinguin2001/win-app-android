plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.serialization)
}

// Session service, runtimes, image manager and capability probe (SPEC §6.1). Business logic is
// kept in plain classes so it is unit-tested on the JVM (testDebugUnitTest).
android {
    namespace = "dev.burrow.runtime"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    defaultConfig {
        minSdk = 35
        // Image releases (SPEC §6.5). Override with -Pburrow.imageBaseUrl=... ; the minisign
        // public key comes from rootfs/minisign.pub (only the public key is ever committed).
        val baseUrl = providers.gradleProperty("burrow.imageBaseUrl")
            .orElse("https://github.com/Pinguin2001/win-app-android/releases/download/images/").get()
        val pubFile = rootProject.file("../rootfs/minisign.pub")
        val publicKey = if (pubFile.exists()) pubFile.readLines().first { it.startsWith("RW") }.trim() else ""
        buildConfigField("String", "IMAGE_BASE_URL", "\"$baseUrl\"")
        buildConfigField("String", "IMAGE_PUBLIC_KEY", "\"$publicKey\"")
    }
    buildFeatures { buildConfig = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    testOptions { unitTests.isReturnDefaultValues = true }
}

dependencies {
    api(project(":native"))
    api(libs.coroutines.android)
    api(libs.serialization.json)
    implementation(libs.core.ktx)
    implementation(libs.lifecycle.service)
    api(libs.work.runtime)
    testImplementation(libs.junit)
    testImplementation(libs.coroutines.test)
}
