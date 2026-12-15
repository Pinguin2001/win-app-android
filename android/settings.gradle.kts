pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}
rootProject.name = "burrow"
// SPEC §6.1: UI (:app), service/runtimes/images/probe (:runtime), JNI facade + .so files (:native).
include(":app", ":runtime", ":native")
// M0 spike harness (device runs: docs/spikes/DEVICE-RUN.md).
include(":spikes")
