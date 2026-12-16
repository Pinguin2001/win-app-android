plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "dev.burrow.spikes"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "dev.burrow.spikes"
        minSdk = 37
        targetSdk = 37
        versionCode = 1
        versionName = "0.0.1-m0"
        ndk { abiFilters += "arm64-v8a" }
    }

    // proot and the loader are executables shipped as lib*.so: they must be extracted
    // to nativeLibraryDir, the only app location execve() is allowed from (SPEC §6.3).
    packaging { jniLibs { useLegacyPackaging = true } }

    buildFeatures { compose = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildTypes {
        debug { isMinifyEnabled = false }
    }
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.foundation)
    implementation(libs.compose.material3)
    implementation(libs.activity.compose)
    implementation(libs.core.ktx)
}
