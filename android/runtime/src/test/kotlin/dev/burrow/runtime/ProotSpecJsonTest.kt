package dev.burrow.runtime

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

/** JSON contract with Rust's `ProotSpec` (rust/burrow-runtime parses the same fixture). */
class ProotSpecJsonTest {
    private fun fixture(): JsonElement {
        // Unit tests run with the module directory as working directory.
        val f = generateSequence(File("").absoluteFile) { it.parentFile }
            .map { File(it, "rust/burrow-runtime/testdata/proot-spec.json") }
            .first { it.exists() }
        return Json.parseToJsonElement(f.readText())
    }

    @Test
    fun matchesTheRustFixture() {
        val spec = ProotSpec(
            proot = "/data/app/lib/arm64/libproot.so",
            loader = "/data/app/lib/arm64/libproot-loader.so",
            prootTmp = "/data/user/0/dev.burrow.desktop/cache/proot-tmp",
            rootfs = "/data/user/0/dev.burrow.desktop/files/images/test-1/rootfs",
            home = "/data/user/0/dev.burrow.desktop/files/home",
            runDir = "/data/user/0/dev.burrow.desktop/files/run",
            tmpDir = "/data/user/0/dev.burrow.desktop/files/tmp",
            identity = Identity.User(1000, 1000),
            execStrategy = ExecStrategy.MEMFD,
            sigsysLog = true,
            env = mapOf("LANG" to "de_DE.UTF-8"),
            command = listOf("/bin/bash", "-lc", "uname -a"),
        )
        assertEquals(fixture(), Json.parseToJsonElement(spec.toJson()))
    }

    @Test
    fun fakeRootIsAPlainString() {
        val spec = ProotSpec(proot = "/p", loader = "/l", prootTmp = "/t", rootfs = "/r", command = listOf("/bin/true"))
        val json = spec.toJson()
        assert("\"identity\":\"FakeRoot\"" in json) { json }
        assert("\"execStrategy\":\"Direct\"" in json) { json }
    }
}
