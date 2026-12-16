plugins {
    alias(libs.plugins.android.library)
}

// JNI facade + packaged native code (SPEC §6.1). The .so files in src/main/jniLibs are
// generated, not committed: native/build-app-natives.sh builds libburrow_host.so (Rust),
// libproot.so and libproot-loader.so (third_party/proot + patches/proot).
android {
    namespace = "dev.burrow.jni"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    defaultConfig {
        minSdk = 37
        ndk { abiFilters += "arm64-v8a" }
        consumerProguardFiles("consumer-rules.pro")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    testImplementation(libs.junit)
}
