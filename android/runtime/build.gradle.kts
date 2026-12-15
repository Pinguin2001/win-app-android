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
    }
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
    testImplementation(libs.junit)
    testImplementation(libs.coroutines.test)
}
